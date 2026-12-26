// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_cfb::{build_cfb_v3_container, CfbContainer, CfbLimits};
use docx4_xml::{parse_xml_bytes, XmlLimits};

use crate::aes::AesCipher;
use crate::sha::HashAlgorithm;
use crate::{
    b64_decode, b64_encode, ct_eq, expand_caller_entropy, fill_os_csprng, zeroize_bytes,
    CryptoError, CryptoPolicy,
};

pub const BLK_VERIFIER_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
pub const BLK_VERIFIER_VALUE: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
pub const BLK_ENCRYPTED_KEY: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];
pub const BLK_HMAC_KEY: [u8; 8] = [0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6];
pub const BLK_HMAC_VALUE: [u8; 8] = [0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33];

/// Default upper bound on Agile `spinCount` when no stricter [`CryptoPolicy`] is supplied.
pub const DEFAULT_MAX_AGILE_SPIN_COUNT: u32 = 10_000_000;
const MAX_ADJUST_BYTES: usize = 128;

#[derive(Debug, Clone)]
pub struct AgileDescriptor {
    pub key_data_salt: Vec<u8>,
    pub key_data_block_size: usize,
    pub key_data_key_bits: usize,
    pub key_data_hash_alg: HashAlgorithm,
    pub encrypted_hmac_key: Vec<u8>,
    pub encrypted_hmac_value: Vec<u8>,
    pub spin_count: u32,
    pub pw_salt: Vec<u8>,
    pub pw_block_size: usize,
    pub pw_key_bits: usize,
    pub pw_hash_alg: HashAlgorithm,
    pub encrypted_verifier_hash_input: Vec<u8>,
    pub encrypted_verifier_hash_value: Vec<u8>,
    pub encrypted_key_value: Vec<u8>,
}

#[derive(Clone)]
pub struct AgileEncryptParams {
    pub spin_count: u32,
    pub key_bits: usize,
    pub hash_alg: HashAlgorithm,
    pub key_data_salt: [u8; 16],
    pub pw_salt: [u8; 16],
    pub secret_key: Vec<u8>,
    pub verifier_seed: [u8; 16],
    pub hmac_key_plain: Vec<u8>,
}

impl std::fmt::Debug for AgileEncryptParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgileEncryptParams")
            .field("spin_count", &self.spin_count)
            .field("key_bits", &self.key_bits)
            .field("hash_alg", &self.hash_alg)
            .finish()
    }
}

impl Drop for AgileEncryptParams {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.key_data_salt);
        zeroize_bytes(&mut self.pw_salt);
        zeroize_bytes(&mut self.secret_key);
        zeroize_bytes(&mut self.verifier_seed);
        zeroize_bytes(&mut self.hmac_key_plain);
    }
}

impl AgileEncryptParams {
    pub(crate) fn generate_random() -> Result<Self, CryptoError> {
        Self::generate_random_with_spins(100_000)
    }

    pub fn generate_random_with_spins(spin_count: u32) -> Result<Self, CryptoError> {
        Self::generate_random_with_policy(spin_count, &CryptoPolicy::default())
    }

    /// Generates Agile encryption parameters using OS/host CSPRNG entropy,
    /// enforcing `policy.max_agile_spin_count`.
    pub fn generate_random_with_policy(
        spin_count: u32,
        policy: &CryptoPolicy,
    ) -> Result<Self, CryptoError> {
        if spin_count == 0 || spin_count > policy.max_agile_spin_count {
            return Err(CryptoError::MalformedDescriptor(
                "Agile spinCount exceeds configured policy ceiling or is zero",
            ));
        }
        let mut key_data_salt = [0u8; 16];
        let mut pw_salt = [0u8; 16];
        let mut secret_key = vec![0u8; 32];
        let mut verifier_seed = [0u8; 16];
        let mut hmac_key_plain = vec![0u8; 64];
        fill_os_csprng(&mut key_data_salt)?;
        fill_os_csprng(&mut pw_salt)?;
        fill_os_csprng(&mut secret_key)?;
        fill_os_csprng(&mut verifier_seed)?;
        fill_os_csprng(&mut hmac_key_plain)?;
        Ok(Self {
            spin_count,
            key_bits: 256,
            hash_alg: HashAlgorithm::Sha512,
            key_data_salt,
            pw_salt,
            secret_key,
            verifier_seed,
            hmac_key_plain,
        })
    }

    /// Builds Agile encryption parameters directly from caller-supplied entropy
    /// (`>= 32` non-zero bytes), without touching any OS or global RNG state.
    pub fn from_entropy(spin_count: u32, entropy: &[u8]) -> Result<Self, CryptoError> {
        Self::from_entropy_with_policy(spin_count, entropy, &CryptoPolicy::default())
    }

    /// Builds Agile encryption parameters from caller-supplied entropy
    /// (`>= 32` non-zero bytes), enforcing `policy.max_agile_spin_count`.
    pub fn from_entropy_with_policy(
        spin_count: u32,
        entropy: &[u8],
        policy: &CryptoPolicy,
    ) -> Result<Self, CryptoError> {
        if spin_count == 0 || spin_count > policy.max_agile_spin_count {
            return Err(CryptoError::MalformedDescriptor(
                "Agile spinCount exceeds configured policy ceiling or is zero",
            ));
        }
        let mut key_data_salt = [0u8; 16];
        let mut pw_salt = [0u8; 16];
        let mut secret_key = vec![0u8; 32];
        let mut verifier_seed = [0u8; 16];
        let mut hmac_key_plain = vec![0u8; 64];
        expand_caller_entropy(entropy, b"docx4-agile-kd-salt", &mut key_data_salt)?;
        expand_caller_entropy(entropy, b"docx4-agile-pw-salt", &mut pw_salt)?;
        expand_caller_entropy(entropy, b"docx4-agile-secret-key", &mut secret_key)?;
        expand_caller_entropy(entropy, b"docx4-agile-verifier", &mut verifier_seed)?;
        expand_caller_entropy(entropy, b"docx4-agile-hmac-key", &mut hmac_key_plain)?;
        Ok(Self {
            spin_count,
            key_bits: 256,
            hash_alg: HashAlgorithm::Sha512,
            key_data_salt,
            pw_salt,
            secret_key,
            verifier_seed,
            hmac_key_plain,
        })
    }
}

pub(crate) fn encode_utf16le(pw: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(pw.len() * 2);
    for u in pw.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

pub(crate) fn adjust_size(bytes: &[u8], target_len: usize, pad_byte: u8) -> Vec<u8> {
    let safe_target = target_len.min(MAX_ADJUST_BYTES);
    if bytes.len() >= safe_target {
        bytes[..safe_target].to_vec()
    } else {
        let mut v = Vec::with_capacity(safe_target);
        v.extend_from_slice(bytes);
        v.resize(safe_target, pad_byte);
        v
    }
}

pub fn derive_agile_spun_hash(
    alg: HashAlgorithm,
    salt: &[u8],
    password: &str,
    spin_count: u32,
) -> Vec<u8> {
    let mut pw_u16 = encode_utf16le(password);
    let mut h = alg.digest_pair(salt, &pw_u16);
    zeroize_bytes(&mut pw_u16);
    let mut iter_in = Vec::with_capacity(4 + h.len());
    for i in 0..spin_count {
        iter_in.clear();
        iter_in.extend_from_slice(&i.to_le_bytes());
        iter_in.extend_from_slice(&h);
        let next = alg.digest(&iter_in);
        zeroize_bytes(&mut h);
        h = next;
    }
    zeroize_bytes(&mut iter_in);
    h
}

pub fn expand_agile_block_key(
    alg: HashAlgorithm,
    spun_hash: &[u8],
    block_key: &[u8],
    key_bytes: usize,
) -> Vec<u8> {
    let mut fin = alg.digest_pair(spun_hash, block_key);
    let out = adjust_size(&fin, key_bytes, 0x36);
    zeroize_bytes(&mut fin);
    out
}

pub fn derive_agile_key(
    alg: HashAlgorithm,
    salt: &[u8],
    password: &str,
    spin_count: u32,
    block_key: &[u8],
    key_bytes: usize,
) -> Vec<u8> {
    let mut spun = derive_agile_spun_hash(alg, salt, password, spin_count);
    let out = expand_agile_block_key(alg, &spun, block_key, key_bytes);
    zeroize_bytes(&mut spun);
    out
}

pub fn derive_agile_iv(
    alg: HashAlgorithm,
    salt: &[u8],
    block_key: Option<&[u8]>,
    _block_size: usize,
) -> [u8; 16] {
    let mut raw = match block_key {
        Some(bk) => alg.digest_pair(salt, bk),
        None => salt.to_vec(),
    };
    let mut adj = adjust_size(&raw, 16, 0x36);
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&adj[..16]);
    zeroize_bytes(&mut raw);
    zeroize_bytes(&mut adj);
    iv
}

fn validate_aes_cbc_attrs(
    el: &docx4_xml::XmlElement,
) -> Result<(usize, usize, HashAlgorithm, Vec<u8>), CryptoError> {
    match el.attr("cipherAlgorithm") {
        Some("AES") => {}
        _ => {
            return Err(CryptoError::MalformedDescriptor(
                "Agile cipherAlgorithm must be AES",
            ))
        }
    }
    match el.attr("cipherChaining") {
        Some("ChainingModeCBC") => {}
        _ => {
            return Err(CryptoError::MalformedDescriptor(
                "Agile cipherChaining must be ChainingModeCBC",
            ))
        }
    }
    let block_size: usize = el
        .attr("blockSize")
        .ok_or(CryptoError::MalformedDescriptor("missing Agile blockSize"))?
        .parse()
        .map_err(|_| CryptoError::MalformedDescriptor("invalid Agile blockSize"))?;
    if block_size != 16 {
        return Err(CryptoError::MalformedDescriptor(
            "Agile AES blockSize must equal 16",
        ));
    }
    let key_bits: usize = el
        .attr("keyBits")
        .ok_or(CryptoError::MalformedDescriptor("missing Agile keyBits"))?
        .parse()
        .map_err(|_| CryptoError::MalformedDescriptor("invalid Agile keyBits"))?;
    if !matches!(key_bits, 128 | 192 | 256) {
        return Err(CryptoError::MalformedDescriptor(
            "Agile AES keyBits must be 128, 192, or 256",
        ));
    }
    let hash_alg = el
        .attr("hashAlgorithm")
        .and_then(HashAlgorithm::from_ooxml_name)
        .ok_or(CryptoError::MalformedDescriptor(
            "missing or unsupported Agile hashAlgorithm",
        ))?;
    if let Some(hs_raw) = el.attr("hashSize") {
        let hs: usize = hs_raw
            .parse()
            .map_err(|_| CryptoError::MalformedDescriptor("invalid Agile hashSize"))?;
        if hs != hash_alg.digest_len() {
            return Err(CryptoError::MalformedDescriptor(
                "Agile hashSize does not match hashAlgorithm digest length",
            ));
        }
    }
    let salt_b64 = el
        .attr("saltValue")
        .ok_or(CryptoError::MalformedDescriptor("missing Agile saltValue"))?;
    let salt = b64_decode(salt_b64)?;
    if salt.len() < 8 || salt.len() > 64 {
        return Err(CryptoError::MalformedDescriptor(
            "Agile saltValue length outside 8..=64 bytes",
        ));
    }
    if let Some(ss_raw) = el.attr("saltSize") {
        let ss: usize = ss_raw
            .parse()
            .map_err(|_| CryptoError::MalformedDescriptor("invalid Agile saltSize"))?;
        if ss != salt.len() {
            return Err(CryptoError::MalformedDescriptor(
                "Agile saltSize does not match decoded saltValue length",
            ));
        }
    }
    Ok((block_size, key_bits, hash_alg, salt))
}

fn decode_aligned_cipher_blob(
    el: &docx4_xml::XmlElement,
    attr_name: &str,
    err_msg: &'static str,
) -> Result<Vec<u8>, CryptoError> {
    let raw = el
        .attr(attr_name)
        .ok_or(CryptoError::MalformedDescriptor(err_msg))?;
    let bytes = b64_decode(raw)?;
    if bytes.is_empty() || bytes.len() > 256 || bytes.len() % 16 != 0 {
        return Err(CryptoError::MalformedDescriptor(err_msg));
    }
    Ok(bytes)
}

pub fn parse_agile_encryption_info(info_stream: &[u8]) -> Result<AgileDescriptor, CryptoError> {
    parse_agile_encryption_info_with_policy(info_stream, &CryptoPolicy::default())
}

/// Parses an Agile 4.4 `EncryptionInfo` stream under a host [`CryptoPolicy`].
pub fn parse_agile_encryption_info_with_policy(
    info_stream: &[u8],
    policy: &CryptoPolicy,
) -> Result<AgileDescriptor, CryptoError> {
    if info_stream.len() < 8 {
        return Err(CryptoError::TruncatedStream("EncryptionInfo < 8 bytes"));
    }
    let major = u16::from_le_bytes([info_stream[0], info_stream[1]]);
    let minor = u16::from_le_bytes([info_stream[2], info_stream[3]]);
    if major != 4 || minor != 4 {
        return Err(CryptoError::UnsupportedVersion(major, minor));
    }
    let xml_bytes = &info_stream[8..];
    let end = xml_bytes
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(xml_bytes.len());
    let doc = parse_xml_bytes(&xml_bytes[..end], &XmlLimits::default())
        .map_err(|_| CryptoError::MalformedDescriptor("Agile XML parse failed"))?;

    let mut key_data_parsed = None;
    let mut data_integrity_parsed = None;
    let mut pw_encryptor_parsed = None;

    for ch in doc.root.child_elements() {
        match ch.local_name() {
            "keyData" => {
                key_data_parsed = Some(validate_aes_cbc_attrs(ch)?);
            }
            "dataIntegrity" => {
                let ehk = decode_aligned_cipher_blob(
                    ch,
                    "encryptedHmacKey",
                    "missing or invalid Agile encryptedHmacKey",
                )?;
                let ehv = decode_aligned_cipher_blob(
                    ch,
                    "encryptedHmacValue",
                    "missing or invalid Agile encryptedHmacValue",
                )?;
                data_integrity_parsed = Some((ehk, ehv));
            }
            "keyEncryptors" => {
                for ke in ch.child_elements() {
                    for ek in ke.child_elements() {
                        if ek.local_name() == "encryptedKey" {
                            let (pw_bs, pw_kb, pw_alg, pw_salt) = validate_aes_cbc_attrs(ek)?;
                            let spin: u32 = ek
                                .attr("spinCount")
                                .ok_or(CryptoError::MalformedDescriptor("missing Agile spinCount"))?
                                .parse()
                                .map_err(|_| {
                                    CryptoError::MalformedDescriptor("invalid Agile spinCount")
                                })?;
                            if spin == 0 || spin > policy.max_agile_spin_count {
                                return Err(CryptoError::MalformedDescriptor(
                                    "Agile spinCount exceeds configured policy ceiling or is zero",
                                ));
                            }
                            let ev_in = decode_aligned_cipher_blob(
                                ek,
                                "encryptedVerifierHashInput",
                                "missing or invalid verifierHashInput",
                            )?;
                            let ev_val = decode_aligned_cipher_blob(
                                ek,
                                "encryptedVerifierHashValue",
                                "missing or invalid verifierHashValue",
                            )?;
                            let ek_val = decode_aligned_cipher_blob(
                                ek,
                                "encryptedKeyValue",
                                "missing or invalid encryptedKeyValue",
                            )?;
                            pw_encryptor_parsed =
                                Some((spin, pw_bs, pw_kb, pw_alg, pw_salt, ev_in, ev_val, ek_val));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let (kd_bs, kd_kb, kd_alg, kd_salt) = key_data_parsed.ok_or(
        CryptoError::MalformedDescriptor("missing Agile keyData element"),
    )?;
    let (enc_hmac_k, enc_hmac_v) =
        data_integrity_parsed.ok_or(CryptoError::IntegrityCheckFailed)?;
    let (spin, pw_bs, pw_kb, pw_alg, pw_salt, enc_v_in, enc_v_val, enc_k_val) = pw_encryptor_parsed
        .ok_or(CryptoError::MalformedDescriptor(
            "missing Agile password encryptedKey element",
        ))?;

    Ok(AgileDescriptor {
        key_data_salt: kd_salt,
        key_data_block_size: kd_bs,
        key_data_key_bits: kd_kb,
        key_data_hash_alg: kd_alg,
        encrypted_hmac_key: enc_hmac_k,
        encrypted_hmac_value: enc_hmac_v,
        spin_count: spin,
        pw_salt,
        pw_block_size: pw_bs,
        pw_key_bits: pw_kb,
        pw_hash_alg: pw_alg,
        encrypted_verifier_hash_input: enc_v_in,
        encrypted_verifier_hash_value: enc_v_val,
        encrypted_key_value: enc_k_val,
    })
}

pub fn decrypt_agile_streams(
    info_stream: &[u8],
    encrypted_pkg: &[u8],
    password: &str,
) -> Result<Vec<u8>, CryptoError> {
    decrypt_agile_streams_with_policy(
        info_stream,
        encrypted_pkg,
        password,
        &CryptoPolicy::default(),
    )
}

/// Decrypts Agile 4.4 `EncryptionInfo` + `EncryptedPackage` streams under a
/// host [`CryptoPolicy`].
pub fn decrypt_agile_streams_with_policy(
    info_stream: &[u8],
    encrypted_pkg: &[u8],
    password: &str,
    policy: &CryptoPolicy,
) -> Result<Vec<u8>, CryptoError> {
    let desc = parse_agile_encryption_info_with_policy(info_stream, policy)?;
    if desc.encrypted_hmac_key.is_empty() || desc.encrypted_hmac_value.is_empty() {
        return Err(CryptoError::IntegrityCheckFailed);
    }
    if encrypted_pkg.len() < 8 {
        return Err(CryptoError::TruncatedStream("EncryptedPackage < 8 bytes"));
    }
    let total_size_u64 = u64::from_le_bytes([
        encrypted_pkg[0],
        encrypted_pkg[1],
        encrypted_pkg[2],
        encrypted_pkg[3],
        encrypted_pkg[4],
        encrypted_pkg[5],
        encrypted_pkg[6],
        encrypted_pkg[7],
    ]);
    let total_size = usize::try_from(total_size_u64)
        .map_err(|_| CryptoError::MalformedDescriptor("EncryptedPackage size overflow"))?;

    let pw_key_bytes = desc.pw_key_bits / 8;
    let pw_iv = derive_agile_iv(desc.pw_hash_alg, &desc.pw_salt, None, desc.pw_block_size);

    let mut spun_hash =
        derive_agile_spun_hash(desc.pw_hash_alg, &desc.pw_salt, password, desc.spin_count);

    let mut k_vin = expand_agile_block_key(
        desc.pw_hash_alg,
        &spun_hash,
        &BLK_VERIFIER_INPUT,
        pw_key_bytes,
    );
    let c_vin = AesCipher::new(&k_vin).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_vin);
    let mut verifier_in_plain = c_vin
        .decrypt_cbc_no_pad(&pw_iv, &desc.encrypted_verifier_hash_input)
        .map_err(CryptoError::CipherError)?;
    let mut actual_v_hash = desc
        .pw_hash_alg
        .digest(&verifier_in_plain[..desc.pw_salt.len().min(verifier_in_plain.len())]);
    zeroize_bytes(&mut verifier_in_plain);

    let mut k_vval = expand_agile_block_key(
        desc.pw_hash_alg,
        &spun_hash,
        &BLK_VERIFIER_VALUE,
        pw_key_bytes,
    );
    let c_vval = AesCipher::new(&k_vval).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_vval);
    let mut expected_v_hash_padded = c_vval
        .decrypt_cbc_no_pad(&pw_iv, &desc.encrypted_verifier_hash_value)
        .map_err(CryptoError::CipherError)?;

    let hlen = desc.pw_hash_alg.digest_len();
    let pw_ok = expected_v_hash_padded.len() >= hlen
        && ct_eq(&actual_v_hash[..hlen], &expected_v_hash_padded[..hlen]);
    zeroize_bytes(&mut actual_v_hash);
    zeroize_bytes(&mut expected_v_hash_padded);
    if !pw_ok {
        zeroize_bytes(&mut spun_hash);
        return Err(CryptoError::InvalidPassword);
    }

    let mut k_ek = expand_agile_block_key(
        desc.pw_hash_alg,
        &spun_hash,
        &BLK_ENCRYPTED_KEY,
        pw_key_bytes,
    );
    zeroize_bytes(&mut spun_hash);
    let c_ek = AesCipher::new(&k_ek).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_ek);

    let mut secret_key_full = c_ek
        .decrypt_cbc_no_pad(&pw_iv, &desc.encrypted_key_value)
        .map_err(CryptoError::CipherError)?;
    let kd_key_bytes = desc.key_data_key_bits / 8;
    if secret_key_full.len() < kd_key_bytes {
        zeroize_bytes(&mut secret_key_full);
        return Err(CryptoError::MalformedDescriptor(
            "decrypted secretKey shorter than keyData keyBits",
        ));
    }
    let pkg_cipher =
        AesCipher::new(&secret_key_full[..kd_key_bytes]).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut secret_key_full);

    let iv_hk = derive_agile_iv(
        desc.key_data_hash_alg,
        &desc.key_data_salt,
        Some(&BLK_HMAC_KEY),
        desc.key_data_block_size,
    );
    let mut hmac_key_dec = pkg_cipher
        .decrypt_cbc_no_pad(&iv_hk, &desc.encrypted_hmac_key)
        .map_err(CryptoError::CipherError)?;
    let hmac_k_len = desc.key_data_hash_alg.digest_len();
    if hmac_key_dec.len() < hmac_k_len {
        zeroize_bytes(&mut hmac_key_dec);
        return Err(CryptoError::IntegrityCheckFailed);
    }

    let iv_hv = derive_agile_iv(
        desc.key_data_hash_alg,
        &desc.key_data_salt,
        Some(&BLK_HMAC_VALUE),
        desc.key_data_block_size,
    );
    let mut hmac_val_dec = pkg_cipher
        .decrypt_cbc_no_pad(&iv_hv, &desc.encrypted_hmac_value)
        .map_err(CryptoError::CipherError)?;
    let mut computed_hmac = desc
        .key_data_hash_alg
        .hmac(&hmac_key_dec[..hmac_k_len], encrypted_pkg);
    zeroize_bytes(&mut hmac_key_dec);

    let hmac_ok =
        hmac_val_dec.len() >= hmac_k_len && ct_eq(&computed_hmac, &hmac_val_dec[..hmac_k_len]);
    zeroize_bytes(&mut computed_hmac);
    zeroize_bytes(&mut hmac_val_dec);
    if !hmac_ok {
        return Err(CryptoError::IntegrityCheckFailed);
    }

    let ciphertext = &encrypted_pkg[8..];
    if total_size > ciphertext.len() {
        return Err(CryptoError::TruncatedStream(
            "EncryptedPackage smaller than declared size",
        ));
    }
    let mut plain = Vec::with_capacity(ciphertext.len());
    for (seg_idx, seg) in ciphertext.chunks(4096).enumerate() {
        if seg.len() % 16 != 0 {
            return Err(CryptoError::MalformedDescriptor(
                "Agile segment not 16-byte aligned",
            ));
        }
        let seg_iv = derive_agile_iv(
            desc.key_data_hash_alg,
            &desc.key_data_salt,
            Some(&(seg_idx as u32).to_le_bytes()),
            desc.key_data_block_size,
        );
        let dec_seg = pkg_cipher
            .decrypt_cbc_no_pad(&seg_iv, seg)
            .map_err(CryptoError::CipherError)?;
        plain.extend_from_slice(&dec_seg);
    }
    plain.truncate(total_size);
    Ok(plain)
}

pub fn encrypt_agile_package(
    plain_zip: &[u8],
    password: &str,
    params: &AgileEncryptParams,
) -> Result<Vec<u8>, CryptoError> {
    encrypt_agile_package_with_policy(plain_zip, password, params, &CryptoPolicy::default())
}

/// Encrypts `plain_zip` into an Agile 4.4 OLE2 container under a host [`CryptoPolicy`].
pub fn encrypt_agile_package_with_policy(
    plain_zip: &[u8],
    password: &str,
    params: &AgileEncryptParams,
    policy: &CryptoPolicy,
) -> Result<Vec<u8>, CryptoError> {
    if !matches!(params.key_bits, 128 | 192 | 256) {
        return Err(CryptoError::MalformedDescriptor(
            "Agile key_bits must be 128, 192, or 256",
        ));
    }
    if params.spin_count == 0 || params.spin_count > policy.max_agile_spin_count {
        return Err(CryptoError::MalformedDescriptor(
            "Agile spin_count exceeds configured policy ceiling or is zero",
        ));
    }
    let key_bytes = params.key_bits / 8;
    if params.secret_key.len() < key_bytes
        || params.secret_key[..key_bytes].iter().all(|&b| b == 0)
        || params.pw_salt.iter().all(|&b| b == 0)
        || params.key_data_salt.iter().all(|&b| b == 0)
    {
        return Err(CryptoError::MalformedDescriptor(
            "Agile encryption parameters require non-zero CSPRNG key and salts",
        ));
    }

    let mut secret_key = params.secret_key[..key_bytes].to_vec();
    let pkg_cipher = AesCipher::new(&secret_key).map_err(CryptoError::CipherError)?;

    let mut encrypted_pkg = Vec::with_capacity(8 + plain_zip.len() + 16);
    encrypted_pkg.extend_from_slice(&(plain_zip.len() as u64).to_le_bytes());

    for (seg_idx, seg) in plain_zip.chunks(4096).enumerate() {
        let mut padded = seg.to_vec();
        let rem = padded.len() % 16;
        if rem != 0 {
            padded.resize(padded.len() + (16 - rem), 0);
        }
        let seg_iv = derive_agile_iv(
            params.hash_alg,
            &params.key_data_salt,
            Some(&(seg_idx as u32).to_le_bytes()),
            16,
        );
        let enc_seg = pkg_cipher
            .encrypt_cbc_no_pad(&seg_iv, &padded)
            .map_err(CryptoError::CipherError)?;
        zeroize_bytes(&mut padded);
        encrypted_pkg.extend_from_slice(&enc_seg);
    }

    let hlen = params.hash_alg.digest_len();
    let mut hmac_key = adjust_size(&params.hmac_key_plain, hlen, 0x5a);
    let mut hmac_key_padded = adjust_size(&hmac_key, hlen.div_ceil(16) * 16, 0);
    let iv_hk = derive_agile_iv(
        params.hash_alg,
        &params.key_data_salt,
        Some(&BLK_HMAC_KEY),
        16,
    );
    let enc_hmac_key = pkg_cipher
        .encrypt_cbc_no_pad(&iv_hk, &hmac_key_padded)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut hmac_key_padded);

    let mut hmac_val = params.hash_alg.hmac(&hmac_key, &encrypted_pkg);
    zeroize_bytes(&mut hmac_key);
    let mut hmac_val_padded = adjust_size(&hmac_val, hlen.div_ceil(16) * 16, 0);
    zeroize_bytes(&mut hmac_val);
    let iv_hv = derive_agile_iv(
        params.hash_alg,
        &params.key_data_salt,
        Some(&BLK_HMAC_VALUE),
        16,
    );
    let enc_hmac_val = pkg_cipher
        .encrypt_cbc_no_pad(&iv_hv, &hmac_val_padded)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut hmac_val_padded);

    let pw_iv = derive_agile_iv(params.hash_alg, &params.pw_salt, None, 16);
    let mut spun_hash = derive_agile_spun_hash(
        params.hash_alg,
        &params.pw_salt,
        password,
        params.spin_count,
    );

    let mut k_vin =
        expand_agile_block_key(params.hash_alg, &spun_hash, &BLK_VERIFIER_INPUT, key_bytes);
    let c_vin = AesCipher::new(&k_vin).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_vin);
    let enc_v_in = c_vin
        .encrypt_cbc_no_pad(&pw_iv, &params.verifier_seed)
        .map_err(CryptoError::CipherError)?;

    let mut v_hash = params.hash_alg.digest(&params.verifier_seed);
    let mut v_hash_padded = adjust_size(&v_hash, hlen.div_ceil(16) * 16, 0);
    zeroize_bytes(&mut v_hash);
    let mut k_vval =
        expand_agile_block_key(params.hash_alg, &spun_hash, &BLK_VERIFIER_VALUE, key_bytes);
    let c_vval = AesCipher::new(&k_vval).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_vval);
    let enc_v_val = c_vval
        .encrypt_cbc_no_pad(&pw_iv, &v_hash_padded)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut v_hash_padded);

    let mut k_ek =
        expand_agile_block_key(params.hash_alg, &spun_hash, &BLK_ENCRYPTED_KEY, key_bytes);
    zeroize_bytes(&mut spun_hash);
    let c_ek = AesCipher::new(&k_ek).map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut k_ek);
    let enc_key_val = c_ek
        .encrypt_cbc_no_pad(&pw_iv, &secret_key)
        .map_err(CryptoError::CipherError)?;
    zeroize_bytes(&mut secret_key);

    let hname = params.hash_alg.ooxml_name();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\"><keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"{kb}\" hashSize=\"{hs}\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"{ha}\" saltValue=\"{kds}\"/><dataIntegrity encryptedHmacKey=\"{ehk}\" encryptedHmacValue=\"{ehv}\"/><keyEncryptors><keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\"><p:encryptedKey spinCount=\"{sc}\" saltSize=\"16\" blockSize=\"16\" keyBits=\"{kb}\" hashSize=\"{hs}\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"{ha}\" saltValue=\"{pws}\" encryptedVerifierHashInput=\"{evi}\" encryptedVerifierHashValue=\"{evv}\" encryptedKeyValue=\"{ekv}\"/></keyEncryptor></keyEncryptors></encryption>",
        kb = params.key_bits,
        hs = hlen,
        ha = hname,
        kds = b64_encode(&params.key_data_salt),
        ehk = b64_encode(&enc_hmac_key),
        ehv = b64_encode(&enc_hmac_val),
        sc = params.spin_count,
        pws = b64_encode(&params.pw_salt),
        evi = b64_encode(&enc_v_in),
        evv = b64_encode(&enc_v_val),
        ekv = b64_encode(&enc_key_val),
    );

    let mut info_stream = Vec::with_capacity(8 + xml.len());
    info_stream.extend_from_slice(&4u16.to_le_bytes());
    info_stream.extend_from_slice(&4u16.to_le_bytes());
    info_stream.extend_from_slice(&0x0000_0040u32.to_le_bytes());
    info_stream.extend_from_slice(xml.as_bytes());

    Ok(build_cfb_v3_container(&[
        ("EncryptionInfo", &info_stream),
        ("EncryptedPackage", &encrypted_pkg),
    ]))
}

pub fn read_cfb_encryption_streams(ole_bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
    read_cfb_encryption_streams_with_limits(ole_bytes, CfbLimits::default())
}

/// Reads `EncryptionInfo` and `EncryptedPackage` from an OLE2 CFB container
/// under explicit [`CfbLimits`].
pub fn read_cfb_encryption_streams_with_limits(
    ole_bytes: &[u8],
    limits: CfbLimits,
) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
    let arch = CfbContainer::open(ole_bytes.to_vec(), limits)
        .map_err(|_| CryptoError::NotAnEncryptedOfficePackage)?;
    let info = arch
        .read_stream("EncryptionInfo")
        .map_err(|_| CryptoError::NotAnEncryptedOfficePackage)?;
    let pkg = arch
        .read_stream("EncryptedPackage")
        .map_err(|_| CryptoError::NotAnEncryptedOfficePackage)?;
    Ok((info, pkg))
}
