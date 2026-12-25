// SPDX-License-Identifier: MIT OR Apache-2.0
//! RFC 3394 / RFC 5649 AES Key Wrap, AES-CFB modes, streaming SHA/HMAC, RFC 5869 HKDF, and
//! constant-time secret handling primitives.

use crate::aes::AesCipher;
use crate::sha::HashAlgorithm;
use crate::{ct_eq, zeroize_bytes, CryptoError};

const KW_DEFAULT_IV: [u8; 8] = [0xA6; 8];
const KWP_AIV_PREFIX: [u8; 4] = [0xA6, 0x59, 0x59, 0xA6];

/// Auto-zeroizing byte buffer for key material and intermediate secrets.
#[derive(Clone)]
pub struct SecretBytes {
    inner: Vec<u8>,
}

impl SecretBytes {
    /// Creates a new zeroized secret buffer of `len` bytes.
    pub fn zeroed(len: usize) -> Self {
        Self {
            inner: vec![0u8; len],
        }
    }

    /// Wraps an existing byte vector so it is zeroized on drop.
    pub fn from_vec(inner: Vec<u8>) -> Self {
        Self { inner }
    }

    /// Copies a slice into a managed secret buffer.
    pub fn from_slice(src: &[u8]) -> Self {
        Self {
            inner: src.to_vec(),
        }
    }

    /// Returns the underlying secret slice.
    pub fn as_slice(&self) -> &[u8] {
        &self.inner
    }

    /// Returns a mutable view of the secret bytes.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.inner
    }

    /// Returns the byte length of the secret.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns true if the buffer contains zero bytes.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Performs a constant-time equality check against another slice.
    pub fn ct_equals(&self, other: &[u8]) -> bool {
        ct_eq(&self.inner, other)
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.inner);
    }
}

impl std::fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretBytes")
            .field("len", &self.inner.len())
            .finish()
    }
}

/// Constant-time byte selection: returns `a` when `choice != 0`, else `b`.
#[inline]
pub fn ct_select_u8(choice: u8, a: u8, b: u8) -> u8 {
    let mask = 0u8.wrapping_sub(u8::from(choice != 0));
    (a & mask) | (b & !mask)
}

/// Constant-time conditional copy into `dst` when `choice` is true.
pub fn ct_copy_if(choice: bool, dst: &mut [u8], src: &[u8]) -> Result<(), CryptoError> {
    if dst.len() != src.len() {
        return Err(CryptoError::CipherError("ct_copy_if slice length mismatch"));
    }
    let c = u8::from(choice);
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = ct_select_u8(c, s, *d);
    }
    Ok(())
}

/// Constant-time verification of an authentication tag against an expected tag.
pub fn ct_verify_tag(computed: &[u8], expected: &[u8]) -> Result<(), CryptoError> {
    if ct_eq(computed, expected) {
        Ok(())
    } else {
        Err(CryptoError::IntegrityCheckFailed)
    }
}

/// Wraps a key using RFC 3394 AES Key Wrap (`plaintext.len()` must be >= 16 and a multiple of 8).
pub fn aes_key_wrap(kek: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    aes_key_wrap_with_iv(kek, &KW_DEFAULT_IV, plaintext)
}

/// Wraps a key using RFC 3394 AES Key Wrap with an explicit 64-bit initial value.
pub(crate) fn aes_key_wrap_with_iv(
    kek: &[u8],
    iv: &[u8; 8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if plaintext.len() < 16 || !plaintext.len().is_multiple_of(8) {
        return Err(CryptoError::CipherError(
            "RFC 3394 plaintext must be at least 16 bytes and a multiple of 8",
        ));
    }
    let cipher = AesCipher::new(kek).map_err(CryptoError::CipherError)?;
    let n = plaintext.len() / 8;
    let mut a = *iv;
    let mut r = split_blocks_8(plaintext);
    for j in 0..6u64 {
        for (i, ri) in r.iter_mut().enumerate() {
            let t = ((n as u64) * j + (i as u64) + 1).to_be_bytes();
            let mut blk = [0u8; 16];
            blk[0..8].copy_from_slice(&a);
            blk[8..16].copy_from_slice(ri);
            let b = cipher.encrypt_block(&blk);
            for k in 0..8 {
                a[k] = b[k] ^ t[k];
            }
            ri.copy_from_slice(&b[8..16]);
        }
    }
    Ok(join_kw_output(&a, &r))
}

/// Unwraps a key using RFC 3394 AES Key Wrap with default IV integrity verification.
pub fn aes_key_unwrap(kek: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let (a, plain) = aes_key_unwrap_raw(kek, ciphertext)?;
    ct_verify_tag(&a, &KW_DEFAULT_IV)?;
    Ok(plain)
}

/// Unwraps RFC 3394 ciphertext returning `(recovered_iv, plaintext)` for custom IV validation.
pub(crate) fn aes_key_unwrap_raw(
    kek: &[u8],
    ciphertext: &[u8],
) -> Result<([u8; 8], Vec<u8>), CryptoError> {
    if ciphertext.len() < 24 || !ciphertext.len().is_multiple_of(8) {
        return Err(CryptoError::CipherError(
            "RFC 3394 ciphertext must be at least 24 bytes and a multiple of 8",
        ));
    }
    let cipher = AesCipher::new(kek).map_err(CryptoError::CipherError)?;
    let n = (ciphertext.len() / 8) - 1;
    let mut a = [0u8; 8];
    a.copy_from_slice(&ciphertext[0..8]);
    let mut r = split_blocks_8(&ciphertext[8..]);
    for j in (0..6u64).rev() {
        for (i, ri) in r[..n].iter_mut().enumerate().rev() {
            let t = ((n as u64) * j + (i as u64) + 1).to_be_bytes();
            let mut blk = [0u8; 16];
            for k in 0..8 {
                blk[k] = a[k] ^ t[k];
            }
            blk[8..16].copy_from_slice(ri);
            let b = cipher.decrypt_block(&blk);
            a.copy_from_slice(&b[0..8]);
            ri.copy_from_slice(&b[8..16]);
        }
    }
    let mut plain = Vec::with_capacity(n * 8);
    for blk in &r {
        plain.extend_from_slice(blk);
    }
    Ok((a, plain))
}

/// Wraps arbitrary-length key material using RFC 5649 AES Key Wrap with Padding.
pub fn aes_key_wrap_pad(kek: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if plaintext.is_empty() || plaintext.len() > (u32::MAX as usize) {
        return Err(CryptoError::CipherError(
            "RFC 5649 plaintext must be non-empty and fit in u32 length",
        ));
    }
    let aiv = build_kwp_aiv(plaintext.len() as u32);
    let pad_len = (8 - (plaintext.len() % 8)) % 8;
    let mut padded = Vec::with_capacity(plaintext.len() + pad_len);
    padded.extend_from_slice(plaintext);
    padded.resize(plaintext.len() + pad_len, 0u8);
    if padded.len() == 8 {
        let cipher = AesCipher::new(kek).map_err(CryptoError::CipherError)?;
        let mut blk = [0u8; 16];
        blk[0..8].copy_from_slice(&aiv);
        blk[8..16].copy_from_slice(&padded);
        return Ok(cipher.encrypt_block(&blk).to_vec());
    }
    aes_key_wrap_with_iv(kek, &aiv, &padded)
}

/// Unwraps RFC 5649 padded ciphertext, verifying AIV prefix, MLI range, and zero padding bytes.
pub fn aes_key_unwrap_pad(kek: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if ciphertext.len() < 16 || !ciphertext.len().is_multiple_of(8) {
        return Err(CryptoError::CipherError(
            "RFC 5649 ciphertext must be at least 16 bytes and a multiple of 8",
        ));
    }
    let (aiv, mut plain) = if ciphertext.len() == 16 {
        let cipher = AesCipher::new(kek).map_err(CryptoError::CipherError)?;
        let mut blk = [0u8; 16];
        blk.copy_from_slice(ciphertext);
        let dec = cipher.decrypt_block(&blk);
        let mut a = [0u8; 8];
        a.copy_from_slice(&dec[0..8]);
        (a, dec[8..16].to_vec())
    } else {
        aes_key_unwrap_raw(kek, ciphertext)?
    };
    validate_kwp_aiv_and_strip(&aiv, &mut plain)?;
    Ok(plain)
}

fn build_kwp_aiv(mli: u32) -> [u8; 8] {
    let mut aiv = [0u8; 8];
    aiv[0..4].copy_from_slice(&KWP_AIV_PREFIX);
    aiv[4..8].copy_from_slice(&mli.to_be_bytes());
    aiv
}

fn validate_kwp_aiv_and_strip(aiv: &[u8; 8], plain: &mut Vec<u8>) -> Result<(), CryptoError> {
    ct_verify_tag(&aiv[0..4], &KWP_AIV_PREFIX)?;
    let mli = u32::from_be_bytes([aiv[4], aiv[5], aiv[6], aiv[7]]) as usize;
    let padded_len = plain.len();
    if mli == 0 || mli > padded_len || padded_len - mli >= 8 {
        return Err(CryptoError::IntegrityCheckFailed);
    }
    let pad_slice = &plain[mli..];
    let mut acc = 0u8;
    for &b in pad_slice {
        acc |= b;
    }
    if acc != 0 {
        return Err(CryptoError::IntegrityCheckFailed);
    }
    plain.truncate(mli);
    Ok(())
}

fn split_blocks_8(data: &[u8]) -> Vec<[u8; 8]> {
    data.as_chunks::<8>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])
        .collect()
}

fn join_kw_output(a: &[u8; 8], r: &[[u8; 8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + r.len() * 8);
    out.extend_from_slice(a);
    for blk in r {
        out.extend_from_slice(blk);
    }
    out
}

/// Encrypts `plaintext` with AES-CFB-128 (NIST SP 800-38A Section 6.3).
pub fn aes_cfb128_encrypt(
    key: &[u8],
    iv: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let mut feedback = *iv;
    let mut out = Vec::with_capacity(plaintext.len());
    for chunk in plaintext.chunks(16) {
        let ks = cipher.encrypt_block(&feedback);
        let mut next = [0u8; 16];
        for (i, &p) in chunk.iter().enumerate() {
            let c = p ^ ks[i];
            out.push(c);
            next[i] = c;
        }
        feedback = next;
    }
    Ok(out)
}

/// Decrypts `ciphertext` with AES-CFB-128 (NIST SP 800-38A Section 6.3).
pub fn aes_cfb128_decrypt(
    key: &[u8],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let mut feedback = *iv;
    let mut out = Vec::with_capacity(ciphertext.len());
    for chunk in ciphertext.chunks(16) {
        let ks = cipher.encrypt_block(&feedback);
        let mut next = [0u8; 16];
        for (i, &c) in chunk.iter().enumerate() {
            out.push(c ^ ks[i]);
            next[i] = c;
        }
        feedback = next;
    }
    Ok(out)
}

/// Encrypts `plaintext` with AES-CFB-8 (1-byte segment feedback).
pub fn aes_cfb8_encrypt(
    key: &[u8],
    iv: &[u8; 16],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let mut shift = *iv;
    let mut out = Vec::with_capacity(plaintext.len());
    for &p in plaintext {
        let ks = cipher.encrypt_block(&shift);
        let c = p ^ ks[0];
        out.push(c);
        shift.copy_within(1..16, 0);
        shift[15] = c;
    }
    Ok(out)
}

/// Decrypts `ciphertext` with AES-CFB-8 (1-byte segment feedback).
pub fn aes_cfb8_decrypt(
    key: &[u8],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = AesCipher::new(key).map_err(CryptoError::CipherError)?;
    let mut shift = *iv;
    let mut out = Vec::with_capacity(ciphertext.len());
    for &c in ciphertext {
        let ks = cipher.encrypt_block(&shift);
        out.push(c ^ ks[0]);
        shift.copy_within(1..16, 0);
        shift[15] = c;
    }
    Ok(out)
}

/// RFC 5869 HKDF-Extract: derives a pseudorandom key `PRK = HMAC-Hash(salt, IKM)`.
pub fn hkdf_extract(alg: HashAlgorithm, salt: &[u8], ikm: &[u8]) -> Vec<u8> {
    if salt.is_empty() {
        let zero_salt = vec![0u8; alg.digest_len()];
        alg.hmac(&zero_salt, ikm)
    } else {
        alg.hmac(salt, ikm)
    }
}

/// RFC 5869 HKDF-Expand with strict Fail-Closed `out_len <= 255 * HashLen` bound.
pub fn hkdf_expand(
    alg: HashAlgorithm,
    prk: &[u8],
    info: &[u8],
    out_len: usize,
) -> Result<Vec<u8>, CryptoError> {
    let hlen = alg.digest_len();
    if prk.len() < hlen {
        return Err(CryptoError::CipherError("HKDF PRK shorter than HashLen"));
    }
    let max_len = 255usize.saturating_mul(hlen);
    if out_len > max_len {
        return Err(CryptoError::CipherError(
            "HKDF output length exceeds 255 * HashLen",
        ));
    }
    if out_len == 0 {
        return Ok(Vec::new());
    }
    let blocks = out_len.div_ceil(hlen);
    let mut okm = Vec::with_capacity(blocks * hlen);
    let mut prev = Vec::new();
    for counter in 1..=(blocks as u8) {
        let mut msg = Vec::with_capacity(prev.len() + info.len() + 1);
        msg.extend_from_slice(&prev);
        msg.extend_from_slice(info);
        msg.push(counter);
        prev = alg.hmac(prk, &msg);
        okm.extend_from_slice(&prev);
    }
    okm.truncate(out_len);
    Ok(okm)
}

/// Incremental streaming SHA-256 hasher avoiding full-message allocation.
#[derive(Clone)]
pub struct Sha256Hasher {
    state: [u32; 8],
    buffer: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Default for Sha256Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hasher {
    /// Initializes a fresh FIPS 180-4 SHA-256 context.
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    /// Feeds arbitrary bytes into the SHA-256 state.
    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let blk = self.buffer;
                sha256_compress(&mut self.state, &blk);
                self.buf_len = 0;
            }
        }
        for chunk in data.as_chunks::<64>().0 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(chunk);
            sha256_compress(&mut self.state, &blk);
        }
        let rem = data.len() % 64;
        if rem > 0 {
            self.buffer[..rem].copy_from_slice(&data[data.len() - rem..]);
            self.buf_len = rem;
        }
    }

    /// Finalizes padding and returns the 32-byte digest.
    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buffer[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buffer[self.buf_len..64].fill(0);
            let blk = self.buffer;
            sha256_compress(&mut self.state, &blk);
            self.buf_len = 0;
        }
        self.buffer[self.buf_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.buffer;
        sha256_compress(&mut self.state, &blk);
        let mut out = [0u8; 32];
        for (i, &w) in self.state.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_compress(h: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[4 * i],
            block[4 * i + 1],
            block[4 * i + 2],
            block[4 * i + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        hh = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    let delta = [a, b, c, d, e, f, g, hh];
    for i in 0..8 {
        h[i] = h[i].wrapping_add(delta[i]);
    }
}

/// Incremental streaming SHA-512 hasher avoiding full-message allocation.
#[derive(Clone)]
pub struct Sha512Hasher {
    state: [u64; 8],
    buffer: [u8; 128],
    buf_len: usize,
    total_len: u128,
}

impl Default for Sha512Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha512Hasher {
    /// Initializes a fresh FIPS 180-4 SHA-512 context.
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667f3bcc908,
                0xbb67ae8584caa73b,
                0x3c6ef372fe94f82b,
                0xa54ff53a5f1d36f1,
                0x510e527fade682d1,
                0x9b05688c2b3e6c1f,
                0x1f83d9abfb41bd6b,
                0x5be0cd19137e2179,
            ],
            buffer: [0u8; 128],
            buf_len: 0,
            total_len: 0,
        }
    }

    /// Feeds arbitrary bytes into the SHA-512 state.
    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u128);
        if self.buf_len > 0 {
            let take = (128 - self.buf_len).min(data.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 128 {
                let blk = self.buffer;
                sha512_compress(&mut self.state, &blk);
                self.buf_len = 0;
            }
        }
        for chunk in data.as_chunks::<128>().0 {
            let mut blk = [0u8; 128];
            blk.copy_from_slice(chunk);
            sha512_compress(&mut self.state, &blk);
        }
        let rem = data.len() % 128;
        if rem > 0 {
            self.buffer[..rem].copy_from_slice(&data[data.len() - rem..]);
            self.buf_len = rem;
        }
    }

    /// Finalizes padding and returns the 64-byte digest.
    pub fn finalize(mut self) -> [u8; 64] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buffer[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 112 {
            self.buffer[self.buf_len..128].fill(0);
            let blk = self.buffer;
            sha512_compress(&mut self.state, &blk);
            self.buf_len = 0;
        }
        self.buffer[self.buf_len..112].fill(0);
        self.buffer[112..128].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.buffer;
        sha512_compress(&mut self.state, &blk);
        let mut out = [0u8; 64];
        for (i, &w) in self.state.iter().enumerate() {
            out[8 * i..8 * i + 8].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

fn sha512_compress(h: &mut [u64; 8], block: &[u8; 128]) {
    let mut w = [0u64; 80];
    for (word, chunk) in w[..16].iter_mut().zip(block.as_chunks::<8>().0) {
        *word = u64::from_be_bytes(*chunk);
    }
    for i in 16..80 {
        let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
        let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA512_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        hh = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    let delta = [a, b, c, d, e, f, g, hh];
    for i in 0..8 {
        h[i] = h[i].wrapping_add(delta[i]);
    }
}

/// Streaming HMAC-SHA256 / HMAC-SHA512 state with automatic key-pad zeroization on drop.
pub enum StreamingHmac {
    Sha256 {
        inner: Sha256Hasher,
        opad: [u8; 64],
    },
    Sha512 {
        inner: Sha512Hasher,
        opad: [u8; 128],
    },
}

impl StreamingHmac {
    /// Creates a streaming HMAC-SHA256 instance from `key`.
    pub fn new_sha256(key: &[u8]) -> Self {
        let mut k = [0u8; 64];
        if key.len() > 64 {
            let mut h = Sha256Hasher::new();
            h.update(key);
            k[..32].copy_from_slice(&h.finalize());
        } else {
            k[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [0u8; 64];
        let mut opad = [0u8; 64];
        for i in 0..64 {
            ipad[i] = k[i] ^ 0x36;
            opad[i] = k[i] ^ 0x5c;
        }
        zeroize_bytes(&mut k);
        let mut inner = Sha256Hasher::new();
        inner.update(&ipad);
        zeroize_bytes(&mut ipad);
        Self::Sha256 { inner, opad }
    }

    /// Creates a streaming HMAC-SHA512 instance from `key`.
    pub fn new_sha512(key: &[u8]) -> Self {
        let mut k = [0u8; 128];
        if key.len() > 128 {
            let mut h = Sha512Hasher::new();
            h.update(key);
            k[..64].copy_from_slice(&h.finalize());
        } else {
            k[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [0u8; 128];
        let mut opad = [0u8; 128];
        for i in 0..128 {
            ipad[i] = k[i] ^ 0x36;
            opad[i] = k[i] ^ 0x5c;
        }
        zeroize_bytes(&mut k);
        let mut inner = Sha512Hasher::new();
        inner.update(&ipad);
        zeroize_bytes(&mut ipad);
        Self::Sha512 { inner, opad }
    }

    /// Feeds message bytes incrementally into the HMAC state.
    pub fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha256 { inner, .. } => inner.update(data),
            Self::Sha512 { inner, .. } => inner.update(data),
        }
    }

    /// Finalizes the HMAC and returns the authentication tag.
    pub fn finalize(self) -> Vec<u8> {
        match self {
            Self::Sha256 { inner, mut opad } => {
                let inner_digest = inner.finalize();
                let mut outer = Sha256Hasher::new();
                outer.update(&opad);
                outer.update(&inner_digest);
                zeroize_bytes(&mut opad);
                outer.finalize().to_vec()
            }
            Self::Sha512 { inner, mut opad } => {
                let inner_digest = inner.finalize();
                let mut outer = Sha512Hasher::new();
                outer.update(&opad);
                outer.update(&inner_digest);
                zeroize_bytes(&mut opad);
                outer.finalize().to_vec()
            }
        }
    }
}
