// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_cfb::build_cfb_v3_container;

use crate::aes::AesCipher;
use crate::agile::encode_utf16le;
use crate::sha::sha1_digest;
use crate::{ct_eq, expand_caller_entropy, fill_os_csprng, zeroize_bytes, CryptoError};

const ALG_ID_AES_128: u32 = 0x0000_660E;
const ALG_ID_AES_192: u32 = 0x0000_660F;
const ALG_ID_AES_256: u32 = 0x0000_6610;
const ALG_ID_SHA1: u32 = 0x0000_8004;

pub fn derive_standard_aes_key(password: &str, salt: &[u8], key_bytes: usize) -> Vec<u8> {
    let mut pw_u16 = encode_utf16le(password);
    let mut init = Vec::with_capacity(salt.len() + pw_u16.len());
    init.extend_from_slice(salt);
    init.extend_from_slice(&pw_u16);
    zeroize_bytes(&mut pw_u16);
    let mut h = sha1_digest(&init);
    zeroize_bytes(&mut init);

    let mut buf = [0u8; 24];
    for i in 0..50_000u32 {
        buf[0..4].copy_from_slice(&i.to_le_bytes());
        buf[4..24].copy_from_slice(&h);
        h = sha1_digest(&buf);
    }
    zeroize_bytes(&mut buf);

    let mut block_in = [0u8; 24];
    block_in[0..20].copy_from_slice(&h);
    block_in[20..24].copy_from_slice(&0u32.to_le_bytes());
    zeroize_bytes(&mut h);
    let mut h_final = sha1_digest(&block_in);
    zeroize_bytes(&mut block_in);

    let mut b1 = [0x36u8; 64];
    let mut b2 = [0x5cu8; 64];
    for i in 0..20 {
        b1[i] ^= h_final[i];
        b2[i] ^= h_final[i];
    }
    zeroize_bytes(&mut h_final);
    let mut x1 = sha1_digest(&b1);
    let mut x2 = sha1_digest(&b2);
    zeroize_bytes(&mut b1);
    zeroize_bytes(&mut b2);
    let mut x = [0u8; 40];
    x[0..20].copy_from_slice(&x1);
    x[20..40].copy_from_slice(&x2);
    zeroize_bytes(&mut x1);
    zeroize_bytes(&mut x2);
    let out = x[..key_bytes].to_vec();
    zeroize_bytes(&mut x);
    out
}

pub fn decrypt_standard_streams(
    info_stream: &[u8],
    encrypted_pkg: &[u8],
    password: &str,
) -> Result<Vec<u8>, CryptoError> {
    if info_stream.len() < 40 {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptionInfo < 40 bytes",
        ));
    }
    let major = u16::from_le_bytes([info_stream[0], info_stream[1]]);
    let minor = u16::from_le_bytes([info_stream[2], info_stream[3]]);
    if minor != 2 || !matches!(major, 2..=4) {
        return Err(CryptoError::UnsupportedVersion(major, minor));
    }
    let hdr_size = u32::from_le_bytes([
        info_stream[8],
        info_stream[9],
        info_stream[10],
        info_stream[11],
    ]) as usize;
    if 12usize
        .checked_add(hdr_size)
        .map(|e| e > info_stream.len())
        .unwrap_or(true)
        || hdr_size < 32
    {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptionHeader truncated",
        ));
    }
    let hdr = &info_stream[12..12 + hdr_size];
    let alg_id = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let key_bits = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]) as usize;
    let key_bytes = match (alg_id, key_bits) {
        (ALG_ID_AES_128, 128) | (ALG_ID_AES_128, 0) => 16,
        (ALG_ID_AES_192, 192) | (ALG_ID_AES_192, 0) => 24,
        (ALG_ID_AES_256, 256) | (ALG_ID_AES_256, 0) => 32,
        _ => {
            return Err(CryptoError::MalformedDescriptor(
                "unsupported Standard cipher algorithm or keyBits mismatch",
            ))
        }
    };

    let verifier = &info_stream[12 + hdr_size..];
    if verifier.len() < 72 {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptionVerifier truncated",
        ));
    }
    let salt_sz = u32::from_le_bytes([verifier[0], verifier[1], verifier[2], verifier[3]]) as usize;
    if salt_sz != 16 {
        return Err(CryptoError::MalformedDescriptor(
            "Standard verifier saltSize != 16",
        ));
    }
    let salt = &verifier[4..20];
    let enc_verifier = &verifier[20..36];
    let vh_size =
        u32::from_le_bytes([verifier[36], verifier[37], verifier[38], verifier[39]]) as usize;
    if vh_size != 20 {
        return Err(CryptoError::MalformedDescriptor(
            "Standard verifierHashSize must equal 20 (SHA-1)",
        ));
    }
    let enc_v_hash = &verifier[40..72];

    let mut key = derive_standard_aes_key(password, salt, key_bytes);
    let cipher = AesCipher::new(&key).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut key);

    let mut ev_blk = [0u8; 16];
    ev_blk.copy_from_slice(enc_verifier);
    let mut plain_verifier = cipher.decrypt_block(&ev_blk);
    let mut actual_hash = sha1_digest(&plain_verifier);
    zeroize_bytes(&mut plain_verifier);

    let mut dec_v_hash = cipher
        .decrypt_ecb(enc_v_hash)
        .map_err(CryptoError::CipherError)?;
    let pw_ok = dec_v_hash.len() >= 20 && ct_eq(&actual_hash[..20], &dec_v_hash[..20]);
    zeroize_bytes(&mut actual_hash);
    zeroize_bytes(&mut dec_v_hash);
    if !pw_ok {
        return Err(CryptoError::InvalidPassword);
    }

    if encrypted_pkg.len() < 8 {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptedPackage < 8 bytes",
        ));
    }
    let orig_size_u64 = u64::from_le_bytes([
        encrypted_pkg[0],
        encrypted_pkg[1],
        encrypted_pkg[2],
        encrypted_pkg[3],
        encrypted_pkg[4],
        encrypted_pkg[5],
        encrypted_pkg[6],
        encrypted_pkg[7],
    ]);
    let orig_size = usize::try_from(orig_size_u64)
        .map_err(|_| CryptoError::MalformedDescriptor("Standard EncryptedPackage size overflow"))?;
    let ct = &encrypted_pkg[8..];
    if !ct.len().is_multiple_of(16) {
        return Err(CryptoError::MalformedDescriptor(
            "Standard EncryptedPackage not 16-byte aligned",
        ));
    }
    if orig_size > ct.len() {
        return Err(CryptoError::TruncatedStream(
            "Standard EncryptedPackage smaller than declared size",
        ));
    }
    let mut plain = cipher.decrypt_ecb(ct).map_err(CryptoError::CipherError)?;
    plain.truncate(orig_size);
    Ok(plain)
}

pub fn encrypt_standard_package_random(
    plain_zip: &[u8],
    password: &str,
) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; 16];
    let mut verifier = [0u8; 16];
    fill_os_csprng(&mut salt)?;
    fill_os_csprng(&mut verifier)?;
    let res = encrypt_standard_package(plain_zip, password, &salt, &verifier);
    zeroize_bytes(&mut salt);
    zeroize_bytes(&mut verifier);
    res
}

/// Encrypts `plain_zip` with Standard AES-128 using caller-supplied entropy
/// (`>= 32` non-zero bytes), without consulting OS or global RNG state.
pub fn encrypt_standard_package_with_entropy(
    plain_zip: &[u8],
    password: &str,
    entropy: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; 16];
    let mut verifier = [0u8; 16];
    expand_caller_entropy(entropy, b"docx4-std-salt", &mut salt)?;
    expand_caller_entropy(entropy, b"docx4-std-verifier", &mut verifier)?;
    let res = encrypt_standard_package(plain_zip, password, &salt, &verifier);
    zeroize_bytes(&mut salt);
    zeroize_bytes(&mut verifier);
    res
}

pub fn encrypt_standard_package(
    plain_zip: &[u8],
    password: &str,
    salt: &[u8; 16],
    verifier_plain: &[u8; 16],
) -> Result<Vec<u8>, CryptoError> {
    if salt.iter().all(|&b| b == 0) || verifier_plain.iter().all(|&b| b == 0) {
        return Err(CryptoError::MalformedDescriptor(
            "Standard encryption requires non-zero CSPRNG salt and verifier",
        ));
    }
    let mut key = derive_standard_aes_key(password, salt, 16);
    let cipher = AesCipher::new(&key).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut key);

    let enc_verifier = cipher.encrypt_block(verifier_plain);
    let mut v_hash = sha1_digest(verifier_plain);
    let mut v_hash_padded = [0u8; 32];
    v_hash_padded[..20].copy_from_slice(&v_hash);
    zeroize_bytes(&mut v_hash);
    let enc_v_hash = cipher
        .encrypt_ecb(&v_hash_padded)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut v_hash_padded);

    let csp_name = "Microsoft Enhanced RSA and AES Cryptographic Provider\0";
    let csp_u16 = encode_utf16le(csp_name);
    let mut hdr = Vec::with_capacity(32 + csp_u16.len());
    let flags: u32 = 0x0000_0024;
    hdr.extend_from_slice(&flags.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&ALG_ID_AES_128.to_le_bytes());
    hdr.extend_from_slice(&ALG_ID_SHA1.to_le_bytes());
    hdr.extend_from_slice(&128u32.to_le_bytes());
    hdr.extend_from_slice(&0x0000_0018u32.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&0u32.to_le_bytes());
    hdr.extend_from_slice(&csp_u16);

    let mut info = Vec::with_capacity(12 + hdr.len() + 72);
    info.extend_from_slice(&4u16.to_le_bytes());
    info.extend_from_slice(&2u16.to_le_bytes());
    info.extend_from_slice(&flags.to_le_bytes());
    info.extend_from_slice(&(hdr.len() as u32).to_le_bytes());
    info.extend_from_slice(&hdr);

    info.extend_from_slice(&16u32.to_le_bytes());
    info.extend_from_slice(salt);
    info.extend_from_slice(&enc_verifier);
    info.extend_from_slice(&20u32.to_le_bytes());
    info.extend_from_slice(&enc_v_hash);

    let mut padded_zip = plain_zip.to_vec();
    let rem = padded_zip.len() % 16;
    if rem != 0 {
        padded_zip.resize(padded_zip.len() + (16 - rem), 0);
    }
    let ct = cipher
        .encrypt_ecb(&padded_zip)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut padded_zip);
    let mut enc_pkg = Vec::with_capacity(8 + ct.len());
    enc_pkg.extend_from_slice(&(plain_zip.len() as u64).to_le_bytes());
    enc_pkg.extend_from_slice(&ct);

    Ok(build_cfb_v3_container(&[
        ("EncryptionInfo", &info),
        ("EncryptedPackage", &enc_pkg),
    ]))
}
