// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::aes::AesCipher;
use crate::agile::encode_utf16le;
use crate::sha::{pbkdf2_derive, sha256_digest, HashAlgorithm};
use crate::{b64_decode, b64_encode, ct_eq, CryptoError, CryptoPolicy};

const INITIAL_CODE_ARRAY: [u16; 15] = [
    0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9,
    0x280C, 0xA96A, 0x4EC3,
];

const ENCRYPTION_MATRIX: [[u16; 7]; 15] = [
    [0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09],
    [0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7, 0x9DCF, 0x2BBF],
    [0x4563, 0x8AC6, 0x05AD, 0x0B5A, 0x16B4, 0x2D68, 0x5AD0],
    [0x0375, 0x06EA, 0x0DD4, 0x1BA8, 0x3750, 0x6EA0, 0xDD40],
    [0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5],
    [0x6F45, 0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A],
    [0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC, 0x5FD9],
    [0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4, 0x7B68, 0xF6D0],
    [0xB861, 0x60E3, 0xC1C6, 0x93AD, 0x377B, 0x6EF6, 0xDDEC],
    [0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10],
    [0xAA51, 0x4483, 0x8906, 0x022D, 0x045A, 0x08B4, 0x1168],
    [0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C],
    [0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD],
    [0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373, 0x06E6, 0x0DCC],
    [0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4],
];

pub fn compute_legacy_word_xor_verifier(password: &str) -> u32 {
    let u16s: Vec<u16> = password.encode_utf16().take(15).collect();
    if u16s.is_empty() {
        return 0;
    }
    let mut low_word: u16 = 0;
    for (idx, &ch) in u16s.iter().rev().enumerate() {
        let low7 = if (ch & 0x00FF) != 0 {
            (ch & 0x00FF) as u8
        } else {
            (ch >> 8) as u8
        };
        low_word = ((low_word >> 14) & 0x0001) | ((low_word << 1) & 0x7FFF);
        low_word ^= low7 as u16;
        let _ = idx;
    }
    low_word = ((low_word >> 14) & 0x0001) | ((low_word << 1) & 0x7FFF);
    low_word ^= u16s.len() as u16;
    low_word ^= 0xCE4B;

    let mut high_word = INITIAL_CODE_ARRAY[u16s.len() - 1];
    let pad_offset = 15 - u16s.len();
    for (idx, &ch) in u16s.iter().enumerate() {
        let normalized = if (ch & 0x00FF) != 0 {
            ch & 0x00FF
        } else {
            ch >> 8
        };
        let row = &ENCRYPTION_MATRIX[pad_offset + idx];
        for (bit, &mask) in row.iter().enumerate().take(7) {
            if (normalized & (1 << bit)) != 0 {
                high_word ^= mask;
            }
        }
    }
    ((high_word as u32) << 16) | (low_word as u32)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentProtectionCredentials {
    pub alg: HashAlgorithm,
    pub spin_count: u32,
    pub salt_b64: String,
    pub hash_b64: String,
}

pub fn compute_document_protection_hash(
    password: &str,
    salt: &[u8],
    alg: HashAlgorithm,
    spin_count: u32,
) -> DocumentProtectionCredentials {
    let pw_u16 = encode_utf16le(password);
    let mut h = alg.digest_pair(salt, &pw_u16);
    let mut buf = Vec::with_capacity(h.len() + 4);
    for i in 0..spin_count {
        buf.clear();
        buf.extend_from_slice(&h);
        buf.extend_from_slice(&i.to_le_bytes());
        h = alg.digest(&buf);
    }
    DocumentProtectionCredentials {
        alg,
        spin_count,
        salt_b64: b64_encode(salt),
        hash_b64: b64_encode(&h),
    }
}

pub fn verify_document_protection_password(
    password: &str,
    salt_b64: &str,
    expected_hash_b64: &str,
    alg: HashAlgorithm,
    spin_count: u32,
) -> Result<bool, CryptoError> {
    verify_document_protection_password_with_policy(
        password,
        salt_b64,
        expected_hash_b64,
        alg,
        spin_count,
        &CryptoPolicy::default(),
    )
}

/// Verifies a `w:documentProtection` password hash under a host [`CryptoPolicy`].
pub fn verify_document_protection_password_with_policy(
    password: &str,
    salt_b64: &str,
    expected_hash_b64: &str,
    alg: HashAlgorithm,
    spin_count: u32,
    policy: &CryptoPolicy,
) -> Result<bool, CryptoError> {
    if spin_count > policy.max_doc_protection_spin_count {
        return Err(CryptoError::MalformedDescriptor(
            "protection spinCount exceeds configured policy ceiling",
        ));
    }
    let salt = b64_decode(salt_b64)?;
    let expected = b64_decode(expected_hash_b64)?;
    let creds = compute_document_protection_hash(password, &salt, alg, spin_count);
    let actual = b64_decode(&creds.hash_b64)?;
    Ok(ct_eq(&actual, &expected))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdfEncryptedEntryMeta {
    pub salt: [u8; 16],
    pub iv: [u8; 16],
    pub iterations: u32,
    pub plain_checksum_sha256_1k: [u8; 32],
    pub plain_size: usize,
}

pub fn odf_aes256_encrypt_entry(
    plain: &[u8],
    password: &str,
    salt: &[u8; 16],
    iv: &[u8; 16],
    iterations: u32,
) -> Result<(Vec<u8>, OdfEncryptedEntryMeta), CryptoError> {
    let start_key = sha256_digest(password.as_bytes());
    let derived_key = pbkdf2_derive(HashAlgorithm::Sha1, &start_key, salt, iterations, 32);
    let cipher = AesCipher::new(&derived_key).map_err(CryptoError::CipherError)?;
    let ciphertext = cipher.encrypt_cbc_pkcs7(iv, plain);
    let head = &plain[..plain.len().min(1024)];
    let csum = sha256_digest(head);
    Ok((
        ciphertext,
        OdfEncryptedEntryMeta {
            salt: *salt,
            iv: *iv,
            iterations,
            plain_checksum_sha256_1k: csum,
            plain_size: plain.len(),
        },
    ))
}

pub fn odf_aes256_decrypt_entry(
    ciphertext: &[u8],
    password: &str,
    meta: &OdfEncryptedEntryMeta,
) -> Result<Vec<u8>, CryptoError> {
    let start_key = sha256_digest(password.as_bytes());
    let derived_key = pbkdf2_derive(
        HashAlgorithm::Sha1,
        &start_key,
        &meta.salt,
        meta.iterations,
        32,
    );
    let cipher = AesCipher::new(&derived_key).map_err(CryptoError::CipherError)?;
    let plain = cipher
        .decrypt_cbc_pkcs7(&meta.iv, ciphertext)
        .map_err(|_| CryptoError::InvalidPassword)?;
    let head = &plain[..plain.len().min(1024)];
    let csum = sha256_digest(head);
    if !ct_eq(&csum, &meta.plain_checksum_sha256_1k) {
        return Err(CryptoError::InvalidPassword);
    }
    Ok(plain)
}
