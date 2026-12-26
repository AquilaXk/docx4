// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust spec-compliant `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 encryption, SHA/AES/RSA/HMAC,
//! key-wrap modes, document protection verifiers, and XML-DSig verification.
//!
//! # Examples
//!
//! ```
//! use docx4_crypto::sha256_digest;
//!
//! let digest = sha256_digest(b"docx4");
//! assert_eq!(digest.len(), 32);
//! ```

#![forbid(unsafe_code)]

use std::fmt;

mod aes;
mod agile;
mod bigint_rsa;
mod ctr_gcm;
mod doc_protect;
#[doc(hidden)]
pub mod keywrap_modes;
mod sha;
mod standard;
#[doc(hidden)]
pub mod xmldsig;

pub use aes::AesCipher;
pub use agile::{
    decrypt_agile_streams, decrypt_agile_streams_with_policy, derive_agile_iv, derive_agile_key,
    derive_agile_spun_hash, encrypt_agile_package, encrypt_agile_package_with_policy,
    expand_agile_block_key, parse_agile_encryption_info, parse_agile_encryption_info_with_policy,
    read_cfb_encryption_streams, read_cfb_encryption_streams_with_limits, AgileDescriptor,
    AgileEncryptParams, DEFAULT_MAX_AGILE_SPIN_COUNT,
};
pub use bigint_rsa::{build_emsa_pkcs1v15, BigUint, DerReader, RsaPublicKey};
pub use ctr_gcm::{
    aes_ctr_xor, aes_gcm_decrypt, aes_gcm_encrypt, hkdf_extract_and_expand,
    inspect_encrypted_package_posture, CryptoPostureGrade, PackageCryptoAudit,
};
pub use doc_protect::{
    compute_document_protection_hash, compute_legacy_word_xor_verifier, odf_aes256_decrypt_entry,
    odf_aes256_encrypt_entry, verify_document_protection_password,
    verify_document_protection_password_with_policy, DocumentProtectionCredentials,
    OdfEncryptedEntryMeta,
};
pub use keywrap_modes::{
    aes_cfb128_decrypt, aes_cfb128_encrypt, aes_cfb8_decrypt, aes_cfb8_encrypt, aes_key_unwrap,
    aes_key_unwrap_pad, aes_key_wrap, aes_key_wrap_pad, ct_copy_if, ct_select_u8, ct_verify_tag,
    hkdf_expand, hkdf_extract, SecretBytes, Sha256Hasher, Sha512Hasher, StreamingHmac,
};
pub use sha::{
    pbkdf2_derive, sha1_digest, sha256_digest, sha384_digest, sha512_digest, HashAlgorithm,
};
pub use standard::{
    decrypt_standard_streams, derive_standard_aes_key, encrypt_standard_package,
    encrypt_standard_package_random, encrypt_standard_package_with_entropy,
};
pub use xmldsig::{
    canonicalize_xml_fragment, parse_xml_signature, validate_encryption_info_strict,
    verify_xml_signature, EncryptionInfoSummary, ParsedXmlSignature, XmlDsigKeyMaterial,
    XmlDsigReference, XmlSignatureReport,
};

/// Host-configurable Fail-Closed policy for `[MS-OFFCRYPTO]` parsing,
/// decryption, encryption, and document-protection verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CryptoPolicy {
    /// Maximum Agile `spinCount` accepted when parsing, decrypting, or
    /// encrypting. Defaults to [`DEFAULT_MAX_AGILE_SPIN_COUNT`] (`10_000_000`);
    /// hosts may lower it (for example to `1_000_000`).
    pub max_agile_spin_count: u32,
    /// Maximum `spinCount` accepted when verifying `w:documentProtection`.
    pub max_doc_protection_spin_count: u32,
    /// CFB limits applied when opening encrypted OLE2 containers.
    pub cfb_limits: docx4_cfb::CfbLimits,
}

impl Default for CryptoPolicy {
    fn default() -> Self {
        Self {
            max_agile_spin_count: DEFAULT_MAX_AGILE_SPIN_COUNT,
            max_doc_protection_spin_count: DEFAULT_MAX_AGILE_SPIN_COUNT,
            cfb_limits: docx4_cfb::CfbLimits::default(),
        }
    }
}

impl CryptoPolicy {
    /// Returns the default policy (`max_agile_spin_count = 10_000_000`).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the upper bound on Agile `spinCount`.
    #[must_use]
    pub const fn with_max_agile_spin_count(mut self, max_spins: u32) -> Self {
        self.max_agile_spin_count = max_spins;
        self
    }

    /// Sets the upper bound on `w:documentProtection` `spinCount`.
    #[must_use]
    pub const fn with_max_doc_protection_spin_count(mut self, max_spins: u32) -> Self {
        self.max_doc_protection_spin_count = max_spins;
        self
    }

    /// Sets the CFB container limits used when reading encrypted OLE2 packages.
    #[must_use]
    pub const fn with_cfb_limits(mut self, limits: docx4_cfb::CfbLimits) -> Self {
        self.cfb_limits = limits;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CryptoError {
    NotAnEncryptedOfficePackage,
    UnsupportedVersion(u16, u16),
    TruncatedStream(&'static str),
    MalformedDescriptor(&'static str),
    CipherError(&'static str),
    Base64Error(&'static str),
    CsprngUnavailable(&'static str),
    InvalidPassword,
    IntegrityCheckFailed,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnEncryptedOfficePackage => write!(f, "not an OLE2 encrypted Office package"),
            Self::UnsupportedVersion(maj, min) => {
                write!(f, "unsupported EncryptionInfo version {}.{}", maj, min)
            }
            Self::TruncatedStream(msg) => write!(f, "truncated crypto stream: {}", msg),
            Self::MalformedDescriptor(msg) => write!(f, "malformed encryption descriptor: {}", msg),
            Self::CipherError(msg) => write!(f, "cipher error: {}", msg),
            Self::Base64Error(msg) => write!(f, "base64 error: {}", msg),
            Self::CsprngUnavailable(msg) => write!(f, "OS CSPRNG unavailable: {}", msg),
            Self::InvalidPassword => write!(f, "invalid password"),
            Self::IntegrityCheckFailed => write!(f, "HMAC dataIntegrity verification failed"),
        }
    }
}

impl std::error::Error for CryptoError {}

#[inline(never)]
pub fn zeroize_bytes(buf: &mut [u8]) {
    use std::sync::atomic::{compiler_fence, AtomicUsize, Ordering};
    static SINK: AtomicUsize = AtomicUsize::new(0);
    let mut acc = 0usize;
    for b in buf.iter_mut() {
        *b = 0u8;
        acc |= *b as usize;
    }
    compiler_fence(Ordering::SeqCst);
    SINK.fetch_add(acc, Ordering::Relaxed);
    compiler_fence(Ordering::SeqCst);
}

use std::sync::Mutex;

struct HostCsprngState {
    key: [u8; 32],
    counter: u64,
}

static HOST_CSPRNG: Mutex<Option<HostCsprngState>> = Mutex::new(None);

/// Seeds the host-injected SHA-256 CTR DRBG with external CSPRNG entropy (e.g., Web Crypto `getRandomValues`).
/// Rejects seeds shorter than 16 bytes or degenerate all-zero seeds (Fail-Closed).
pub fn seed_host_csprng(seed: &[u8]) -> Result<(), CryptoError> {
    if seed.len() < 16 || seed.iter().all(|&b| b == 0) {
        return Err(CryptoError::CsprngUnavailable(
            "host CSPRNG seed must be at least 16 non-zero bytes",
        ));
    }
    let mut guard = HOST_CSPRNG.lock().unwrap_or_else(|e| e.into_inner());
    let mut material = Vec::with_capacity(seed.len() + 32);
    if let Some(prev) = guard.as_ref() {
        material.extend_from_slice(&prev.key);
    }
    material.extend_from_slice(seed);
    let key = sha256_digest(&material);
    zeroize_bytes(&mut material);
    *guard = Some(HostCsprngState { key, counter: 1 });
    Ok(())
}

/// Generates cryptographically strong bytes from the host-injected SHA-256 CTR DRBG.
pub fn fill_host_csprng(buf: &mut [u8]) -> Result<(), CryptoError> {
    if buf.is_empty() {
        return Ok(());
    }
    let mut guard = HOST_CSPRNG.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.as_mut().ok_or(CryptoError::CsprngUnavailable(
        "host CSPRNG not seeded; call seed_host_csprng() with >= 16 bytes of entropy",
    ))?;
    let mut offset = 0usize;
    while offset < buf.len() {
        let mut block_in = [0u8; 40];
        block_in[..32].copy_from_slice(&state.key);
        block_in[32..40].copy_from_slice(&state.counter.to_le_bytes());
        state.counter = state.counter.wrapping_add(1);
        let digest = sha256_digest(&block_in);
        let take = (buf.len() - offset).min(digest.len());
        buf[offset..offset + take].copy_from_slice(&digest[..take]);
        offset += take;
    }
    // Forward-secret rekey after every request
    let mut rekey_in = [0u8; 40];
    rekey_in[..32].copy_from_slice(&state.key);
    rekey_in[32..40].copy_from_slice(&state.counter.to_le_bytes());
    state.key = sha256_digest(&rekey_in);
    state.counter = state.counter.wrapping_add(1);
    Ok(())
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
pub fn fill_os_csprng(buf: &mut [u8]) -> Result<(), CryptoError> {
    use std::io::Read;
    if buf.is_empty() {
        return Ok(());
    }
    let mut f = std::fs::File::open("/dev/urandom")
        .map_err(|_| CryptoError::CsprngUnavailable("failed to open /dev/urandom"))?;
    f.read_exact(buf)
        .map_err(|_| CryptoError::CsprngUnavailable("short read from /dev/urandom"))?;
    if buf.len() >= 16 && buf.iter().all(|&b| b == 0) {
        return Err(CryptoError::CsprngUnavailable(
            "degenerate all-zero entropy output",
        ));
    }
    Ok(())
}

/// Derives `out.len()` pseudorandom bytes from caller-supplied `entropy`
/// (`>= 32` non-zero bytes) using domain-separated SHA-256 counter expansion.
/// Fails closed if `entropy` is too short or all-zero.
pub(crate) fn expand_caller_entropy(
    entropy: &[u8],
    label: &[u8],
    out: &mut [u8],
) -> Result<(), CryptoError> {
    if entropy.len() < 32 || entropy.iter().all(|&b| b == 0) {
        return Err(CryptoError::CsprngUnavailable(
            "caller entropy must be at least 32 non-zero bytes",
        ));
    }
    let mut offset = 0usize;
    let mut ctr = 0u32;
    let mut material = Vec::with_capacity(label.len() + entropy.len() + 8);
    while offset < out.len() {
        material.clear();
        material.extend_from_slice(label);
        material.push(0);
        material.extend_from_slice(&ctr.to_le_bytes());
        material.extend_from_slice(entropy);
        let digest = sha256_digest(&material);
        let take = (out.len() - offset).min(digest.len());
        out[offset..offset + take].copy_from_slice(&digest[..take]);
        offset += take;
        ctr = ctr.wrapping_add(1);
    }
    zeroize_bytes(&mut material);
    Ok(())
}

/// Fills `buf` from the host-seeded CSPRNG on non-Unix and WebAssembly targets.
///
/// Non-Unix targets do not fall back to `RandomState`, timestamps, or PIDs:
/// hosts must supply cryptographic entropy via [`seed_host_csprng`] (or pass
/// explicit per-call entropy to [`AgileEncryptParams::from_entropy`] /
/// [`encrypt_standard_package_with_entropy`]), otherwise this fails closed.
#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub fn fill_os_csprng(buf: &mut [u8]) -> Result<(), CryptoError> {
    fill_host_csprng(buf)
}

pub fn is_encrypted_office_package(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return false;
    }
    read_cfb_encryption_streams(bytes).is_ok()
}

pub fn decrypt_office_package(ole_bytes: &[u8], password: &str) -> Result<Vec<u8>, CryptoError> {
    decrypt_office_package_with_policy(ole_bytes, password, &CryptoPolicy::default())
}

/// Decrypts an `[MS-OFFCRYPTO]` Agile 4.4 or Standard 2..4.2 OLE2 package under
/// a host-supplied [`CryptoPolicy`] (for example capping Agile `spinCount` at
/// `1_000_000` and CFB directories at `4_096`).
pub fn decrypt_office_package_with_policy(
    ole_bytes: &[u8],
    password: &str,
    policy: &CryptoPolicy,
) -> Result<Vec<u8>, CryptoError> {
    let (info, pkg) = read_cfb_encryption_streams_with_limits(ole_bytes, policy.cfb_limits)?;
    if info.len() < 4 {
        return Err(CryptoError::TruncatedStream("EncryptionInfo < 4 bytes"));
    }
    let major = u16::from_le_bytes([info[0], info[1]]);
    let minor = u16::from_le_bytes([info[2], info[3]]);
    if major == 4 && minor == 4 {
        decrypt_agile_streams_with_policy(&info, &pkg, password, policy)
    } else if minor == 2 && matches!(major, 2..=4) {
        decrypt_standard_streams(&info, &pkg, password)
    } else {
        Err(CryptoError::UnsupportedVersion(major, minor))
    }
}

pub fn encrypt_office_package_agile_default(
    plain_zip: &[u8],
    password: &str,
) -> Result<Vec<u8>, CryptoError> {
    let params = AgileEncryptParams::generate_random()?;
    encrypt_agile_package(plain_zip, password, &params)
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(B64_TABLE[(b0 >> 2) as usize] as char);
        out.push(B64_TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(b2 & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn b64_decode(raw: &str) -> Result<Vec<u8>, CryptoError> {
    let clean: Vec<u8> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err(CryptoError::Base64Error("base64 length not divisible by 4"));
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for ch in clean.as_chunks::<4>().0 {
        let v0 = b64_digit(ch[0]).ok_or(CryptoError::Base64Error("bad base64 char"))?;
        let v1 = b64_digit(ch[1]).ok_or(CryptoError::Base64Error("bad base64 char"))?;
        out.push((v0 << 2) | (v1 >> 4));
        if ch[2] != b'=' {
            let v2 = b64_digit(ch[2]).ok_or(CryptoError::Base64Error("bad base64 char"))?;
            out.push(((v1 & 0x0F) << 4) | (v2 >> 2));
            if ch[3] != b'=' {
                let v3 = b64_digit(ch[3]).ok_or(CryptoError::Base64Error("bad base64 char"))?;
                out.push(((v2 & 0x03) << 6) | v3);
            }
        }
    }
    Ok(out)
}

fn b64_digit(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn audit_ole_crypto_posture(
    ole_bytes: &[u8],
) -> Result<crate::ctr_gcm::PackageCryptoAudit, CryptoError> {
    crate::ctr_gcm::inspect_encrypted_package_posture(ole_bytes)
}

pub fn seal_session_token_gcm(
    key32: &[u8; 32],
    nonce12: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<(Vec<u8>, [u8; 16]), CryptoError> {
    crate::ctr_gcm::aes_gcm_encrypt(key32, nonce12, aad, plaintext)
}

#[cfg(test)]
mod csprng_tests {
    use super::*;

    #[test]
    fn host_csprng_fails_closed_when_unseeded_and_expands_caller_entropy() {
        // Explicit caller entropy rejects short or all-zero inputs.
        let mut out = [0u8; 32];
        assert!(matches!(
            expand_caller_entropy(&[1u8; 16], b"test", &mut out),
            Err(CryptoError::CsprngUnavailable(_))
        ));
        assert!(matches!(
            expand_caller_entropy(&[0u8; 32], b"test", &mut out),
            Err(CryptoError::CsprngUnavailable(_))
        ));
        let seed = [0x5Au8; 32];
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        expand_caller_entropy(&seed, b"domain-a", &mut a).unwrap();
        expand_caller_entropy(&seed, b"domain-b", &mut b).unwrap();
        assert_ne!(a, b);
    }
}
