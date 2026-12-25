// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::aes::AesCipher;
use crate::sha::HashAlgorithm;
use crate::{ct_eq, CryptoError};

pub fn aes_ctr_xor(
    key: &[u8],
    nonce12: &[u8; 12],
    initial_counter: u32,
    input: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let mut out = Vec::with_capacity(input.len());
    let mut ctr = initial_counter;
    for chunk in input.chunks(16) {
        let mut blk = [0u8; 16];
        blk[..12].copy_from_slice(nonce12);
        blk[12..16].copy_from_slice(&ctr.to_be_bytes());
        let ks = cipher.encrypt_block(&blk);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        ctr = ctr.wrapping_add(1);
    }
    Ok(out)
}

fn ghash_mul(mut x: u128, mut y: u128) -> u128 {
    let mut z: u128 = 0;
    for _ in 0..128 {
        if (y & (1u128 << 127)) != 0 {
            z ^= x;
        }
        y <<= 1;
        let lsb = (x & 1) != 0;
        x >>= 1;
        if lsb {
            x ^= 0xE100_0000_0000_0000_0000_0000_0000_0000u128;
        }
    }
    z
}

fn ghash(h: u128, aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let mut acc: u128 = 0;
    for chunk in aad.chunks(16) {
        let mut blk = [0u8; 16];
        blk[..chunk.len()].copy_from_slice(chunk);
        acc = ghash_mul(acc ^ u128::from_be_bytes(blk), h);
    }
    for chunk in ciphertext.chunks(16) {
        let mut blk = [0u8; 16];
        blk[..chunk.len()].copy_from_slice(chunk);
        acc = ghash_mul(acc ^ u128::from_be_bytes(blk), h);
    }
    let mut len_blk = [0u8; 16];
    len_blk[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    len_blk[8..16].copy_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
    acc = ghash_mul(acc ^ u128::from_be_bytes(len_blk), h);
    acc.to_be_bytes()
}

pub fn aes_gcm_encrypt(
    key: &[u8],
    nonce12: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<(Vec<u8>, [u8; 16]), CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let h = u128::from_be_bytes(cipher.encrypt_block(&[0u8; 16]));
    let ct = aes_ctr_xor(key, nonce12, 2, plaintext)?;
    let s = ghash(h, aad, &ct);
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce12);
    j0[15] = 1;
    let ej0 = cipher.encrypt_block(&j0);
    let mut tag = [0u8; 16];
    for i in 0..16 {
        tag[i] = s[i] ^ ej0[i];
    }
    Ok((ct, tag))
}

pub fn aes_gcm_decrypt(
    key: &[u8],
    nonce12: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    expected_tag: &[u8; 16],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let h = u128::from_be_bytes(cipher.encrypt_block(&[0u8; 16]));
    let s = ghash(h, aad, ciphertext);
    let mut j0 = [0u8; 16];
    j0[..12].copy_from_slice(nonce12);
    j0[15] = 1;
    let ej0 = cipher.encrypt_block(&j0);
    let mut tag = [0u8; 16];
    for i in 0..16 {
        tag[i] = s[i] ^ ej0[i];
    }
    if !ct_eq(&tag, expected_tag) {
        return Err(CryptoError::IntegrityCheckFailed);
    }
    aes_ctr_xor(key, nonce12, 2, ciphertext)
}

pub fn hkdf_extract_and_expand(
    alg: HashAlgorithm,
    salt: &[u8],
    ikm: &[u8],
    info: &[u8],
    out_len: usize,
) -> Vec<u8> {
    let effective_salt = if salt.is_empty() {
        vec![0u8; alg.digest_len()]
    } else {
        salt.to_vec()
    };
    let prk = alg.hmac(&effective_salt, ikm);
    let hlen = alg.digest_len();
    let n = out_len.div_ceil(hlen);
    let mut okm = Vec::with_capacity(n * hlen);
    let mut prev = Vec::new();
    for idx in 1..=(n as u8) {
        let mut msg = Vec::with_capacity(prev.len() + info.len() + 1);
        msg.extend_from_slice(&prev);
        msg.extend_from_slice(info);
        msg.push(idx);
        prev = alg.hmac(&prk, &msg);
        okm.extend_from_slice(&prev);
    }
    okm.truncate(out_len);
    okm
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CryptoPostureGrade {
    ModernStrong,
    LegacyAcceptable,
    WeakDeprecated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageCryptoAudit {
    pub scheme: &'static str,
    pub key_bits: usize,
    pub spin_count: u32,
    pub hash_name: &'static str,
    pub has_hmac_integrity: bool,
    pub grade: CryptoPostureGrade,
}

pub fn inspect_encrypted_package_posture(
    ole_bytes: &[u8],
) -> Result<PackageCryptoAudit, CryptoError> {
    let (info, _) = crate::agile::read_cfb_encryption_streams(ole_bytes)?;
    if info.len() < 4 {
        return Err(CryptoError::TruncatedStream("EncryptionInfo < 4 bytes"));
    }
    let major = u16::from_le_bytes([info[0], info[1]]);
    let minor = u16::from_le_bytes([info[2], info[3]]);
    if major == 4 && minor == 4 {
        let desc = crate::agile::parse_agile_encryption_info(&info)?;
        let has_hmac = !desc.encrypted_hmac_key.is_empty() && !desc.encrypted_hmac_value.is_empty();
        let grade = if desc.key_data_key_bits >= 256
            && desc.spin_count >= 100_000
            && matches!(
                desc.pw_hash_alg,
                HashAlgorithm::Sha256 | HashAlgorithm::Sha384 | HashAlgorithm::Sha512
            )
            && has_hmac
        {
            CryptoPostureGrade::ModernStrong
        } else if desc.key_data_key_bits >= 128 && desc.spin_count >= 50_000 {
            CryptoPostureGrade::LegacyAcceptable
        } else {
            CryptoPostureGrade::WeakDeprecated
        };
        Ok(PackageCryptoAudit {
            scheme: "Agile-4.4-CBC",
            key_bits: desc.key_data_key_bits,
            spin_count: desc.spin_count,
            hash_name: desc.pw_hash_alg.ooxml_name(),
            has_hmac_integrity: has_hmac,
            grade,
        })
    } else if minor == 2 && matches!(major, 2..=4) {
        Ok(PackageCryptoAudit {
            scheme: "Standard-ECB",
            key_bits: 128,
            spin_count: 50_000,
            hash_name: "SHA1",
            has_hmac_integrity: false,
            grade: CryptoPostureGrade::WeakDeprecated,
        })
    } else {
        Err(CryptoError::UnsupportedVersion(major, minor))
    }
}
