// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust `[MS-DOC]` / `[MS-OFFCRYPTO]` legacy [MS-DOC] XOR obfuscation, [MS-DOC] 97-2003 40-bit MD5-RC4,
//! and [MS-DOC] 2002-2003 RC4 CryptoAPI (SHA-1) encryption header parser, verifier, and stream decryptor.

use crate::fib::WordFib;

/// Detected CFBF binary encryption scheme from FIB flags and table stream header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocEncryptionScheme {
    None,
    XorObfuscation {
        key_verifier: u16,
    },
    BinaryRc4 {
        salt: [u8; 16],
        encrypted_verifier: [u8; 16],
        encrypted_verifier_hash: [u8; 16],
        header_size: usize,
    },
    CryptoApiRc4 {
        key_bits: u32,
        alg_id: u32,
        alg_id_hash: u32,
        salt: [u8; 16],
        encrypted_verifier: [u8; 16],
        verifier_hash_size: u32,
        encrypted_verifier_hash: Vec<u8>,
        header_size: usize,
    },
    Unsupported {
        v_major: u16,
        v_minor: u16,
    },
}

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/// Computes the 128-bit RFC 1321 MD5 digest of `msg`.
pub fn md5_digest(msg: &[u8]) -> [u8; 16] {
    let bit_len = (msg.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(msg.len() + 72);
    padded.extend_from_slice(msg);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());

    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in padded.as_chunks::<64>().0 {
        md5_compress(&mut state, chunk);
    }
    let mut out = [0u8; 16];
    for (idx, word) in state.iter().enumerate() {
        out[idx * 4..(idx + 1) * 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn md5_compress(state: &mut [u32; 4], chunk: &[u8]) {
    let mut m = [0u32; 16];
    for i in 0..16 {
        m[i] = u32::from_le_bytes([
            chunk[i * 4],
            chunk[i * 4 + 1],
            chunk[i * 4 + 2],
            chunk[i * 4 + 3],
        ]);
    }
    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
    for i in 0..64 {
        let (f, g) = if i < 16 {
            ((b & c) | ((!b) & d), i)
        } else if i < 32 {
            ((d & b) | ((!d) & c), (5 * i + 1) % 16)
        } else if i < 48 {
            (b ^ c ^ d, (3 * i + 5) % 16)
        } else {
            (c ^ (b | (!d)), (7 * i) % 16)
        };
        let temp = d;
        d = c;
        c = b;
        let sum = a.wrapping_add(f).wrapping_add(MD5_K[i]).wrapping_add(m[g]);
        b = b.wrapping_add(sum.rotate_left(MD5_S[i]));
        a = temp;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

/// Computes the 160-bit FIPS 180-4 SHA-1 digest of `msg` for `[MS-OFFCRYPTO]` RC4 CryptoAPI.
pub fn sha1_digest(msg: &[u8]) -> [u8; 20] {
    let bit_len = (msg.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(msg.len() + 72);
    padded.extend_from_slice(msg);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut h = [
        0x67452301u32,
        0xEFCDAB89,
        0x98BADCFE,
        0x10325476,
        0xC3D2E1F0,
    ];
    for chunk in padded.as_chunks::<64>().0 {
        sha1_compress(&mut h, chunk);
    }
    let mut out = [0u8; 20];
    for (idx, word) in h.iter().enumerate() {
        out[idx * 4..(idx + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn sha1_compress(h: &mut [u32; 5], chunk: &[u8]) {
    let mut w = [0u32; 80];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            chunk[i * 4],
            chunk[i * 4 + 1],
            chunk[i * 4 + 2],
            chunk[i * 4 + 3],
        ]);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
    for (i, &wi) in w.iter().enumerate() {
        let (f, k) = match i {
            0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
            20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
            _ => (b ^ c ^ d, 0xCA62C1D6u32),
        };
        let temp = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(wi);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = temp;
    }
    h[0] = h[0].wrapping_add(a);
    h[1] = h[1].wrapping_add(b);
    h[2] = h[2].wrapping_add(c);
    h[3] = h[3].wrapping_add(d);
    h[4] = h[4].wrapping_add(e);
}

/// Stateful RC4 stream cipher implementation.
pub struct Rc4Cipher {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4Cipher {
    /// Initializes an RC4 key schedule from `key`.
    pub fn new(key: &[u8]) -> Self {
        let mut s = [0u8; 256];
        for (idx, slot) in s.iter_mut().enumerate() {
            *slot = idx as u8;
        }
        let mut j = 0u8;
        if !key.is_empty() {
            for i in 0..256 {
                j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
                s.swap(i, j as usize);
            }
        }
        Self { s, i: 0, j: 0 }
    }

    /// XORs `buf` in place with the next `buf.len()` bytes of RC4 keystream.
    pub fn apply_keystream(&mut self, buf: &mut [u8]) {
        for b in buf.iter_mut() {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            let idx = self.s[self.i as usize].wrapping_add(self.s[self.j as usize]);
            *b ^= self.s[idx as usize];
        }
    }
}

/// Inspects FIB flags and table stream encryption header to classify the document's encryption scheme.
pub(crate) fn detect_doc_encryption(fib: &WordFib, table_stream: &[u8]) -> DocEncryptionScheme {
    if !fib.base.is_encrypted {
        return DocEncryptionScheme::None;
    }
    if fib.base.is_xor_obfuscated {
        return DocEncryptionScheme::XorObfuscation {
            key_verifier: (fib.base.l_key & 0xFFFF) as u16,
        };
    }
    if table_stream.len() < 4 {
        return DocEncryptionScheme::Unsupported {
            v_major: 0,
            v_minor: 0,
        };
    }
    let v_major = u16::from_le_bytes([table_stream[0], table_stream[1]]);
    let v_minor = u16::from_le_bytes([table_stream[2], table_stream[3]]);
    if v_major == 1 && v_minor == 1 {
        return parse_binary_rc4_header(fib, table_stream);
    }
    if matches!(v_major, 2..=4) && v_minor == 2 {
        return parse_cryptoapi_rc4_header(fib, table_stream, v_major, v_minor);
    }
    DocEncryptionScheme::Unsupported { v_major, v_minor }
}

fn parse_binary_rc4_header(fib: &WordFib, table_stream: &[u8]) -> DocEncryptionScheme {
    if table_stream.len() < 52 {
        return DocEncryptionScheme::Unsupported {
            v_major: 1,
            v_minor: 1,
        };
    }
    let mut salt = [0u8; 16];
    let mut encrypted_verifier = [0u8; 16];
    let mut encrypted_verifier_hash = [0u8; 16];
    salt.copy_from_slice(&table_stream[4..20]);
    encrypted_verifier.copy_from_slice(&table_stream[20..36]);
    encrypted_verifier_hash.copy_from_slice(&table_stream[36..52]);
    let header_size = (fib.base.l_key as usize)
        .clamp(52, 512)
        .min(table_stream.len());
    DocEncryptionScheme::BinaryRc4 {
        salt,
        encrypted_verifier,
        encrypted_verifier_hash,
        header_size,
    }
}

fn parse_cryptoapi_rc4_header(
    fib: &WordFib,
    ts: &[u8],
    v_major: u16,
    v_minor: u16,
) -> DocEncryptionScheme {
    if ts.len() < 12 {
        return DocEncryptionScheme::Unsupported { v_major, v_minor };
    }
    let header_len = u32::from_le_bytes([ts[8], ts[9], ts[10], ts[11]]) as usize;
    if header_len < 32 || 12 + header_len + 40 > ts.len() {
        return DocEncryptionScheme::Unsupported { v_major, v_minor };
    }
    let hdr = &ts[12..12 + header_len];
    let alg_id = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
    let alg_id_hash = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
    let raw_key_bits = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
    let key_bits = if raw_key_bits == 0 { 40 } else { raw_key_bits };

    let v_off = 12 + header_len;
    let salt_size =
        u32::from_le_bytes([ts[v_off], ts[v_off + 1], ts[v_off + 2], ts[v_off + 3]]) as usize;
    if salt_size != 16 || v_off + 4 + 16 + 16 + 4 > ts.len() {
        return DocEncryptionScheme::Unsupported { v_major, v_minor };
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&ts[v_off + 4..v_off + 20]);
    let mut encrypted_verifier = [0u8; 16];
    encrypted_verifier.copy_from_slice(&ts[v_off + 20..v_off + 36]);
    let verifier_hash_size = u32::from_le_bytes([
        ts[v_off + 36],
        ts[v_off + 37],
        ts[v_off + 38],
        ts[v_off + 39],
    ]);
    let hash_len = (verifier_hash_size as usize).clamp(16, 32);
    let hash_start = v_off + 40;
    if hash_start + hash_len > ts.len() {
        return DocEncryptionScheme::Unsupported { v_major, v_minor };
    }
    let encrypted_verifier_hash = ts[hash_start..hash_start + hash_len].to_vec();
    let header_size = (fib.base.l_key as usize)
        .max(hash_start + hash_len)
        .min(ts.len());

    DocEncryptionScheme::CryptoApiRc4 {
        key_bits,
        alg_id,
        alg_id_hash,
        salt,
        encrypted_verifier,
        verifier_hash_size,
        encrypted_verifier_hash,
        header_size,
    }
}

/// Derives the 16-byte XOR obfuscation key array and 16-bit password verifier for [MS-DOC] XOR encryption.
pub fn derive_word_xor_obfuscation_array(password: &str) -> ([u8; 16], u16) {
    const PAD_ARRAY: [u8; 15] = [
        0xBB, 0xFF, 0xFF, 0xBA, 0xFF, 0xFF, 0xB9, 0x80, 0x00, 0xBE, 0x0F, 0x00, 0xBF, 0x0F, 0x00,
    ];
    const INITIAL_CODE: [u16; 15] = [
        0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F,
        0x84F9, 0x280C, 0xA96A, 0x4EC3,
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

    let pw_bytes: Vec<u8> = password
        .chars()
        .take(15)
        .map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' })
        .collect();
    if pw_bytes.is_empty() {
        return ([0u8; 16], 0);
    }

    let len = pw_bytes.len();
    let mut high_word = INITIAL_CODE[len - 1];
    for (idx, &ch) in pw_bytes.iter().enumerate() {
        let matrix_row = 15 - len + idx;
        for (bit, &mask) in ENCRYPTION_MATRIX[matrix_row].iter().enumerate().take(7) {
            if (ch & (1 << bit)) != 0 {
                high_word ^= mask;
            }
        }
    }

    let mut low_word = 0u16;
    for &ch in pw_bytes.iter().rev() {
        low_word = ((low_word >> 14) & 0x0001) | ((low_word << 1) & 0x7FFF);
        low_word ^= ch as u16;
    }
    low_word = ((low_word >> 14) & 0x0001) | ((low_word << 1) & 0x7FFF);
    low_word ^= len as u16;
    low_word ^= 0xCE4B;

    let mut padded = [0u8; 16];
    padded[..len].copy_from_slice(&pw_bytes);
    padded[len..16].copy_from_slice(&PAD_ARRAY[..16 - len]);

    let key_bytes = [
        (low_word & 0xFF) as u8,
        (low_word >> 8) as u8,
        (high_word & 0xFF) as u8,
        (high_word >> 8) as u8,
    ];
    let mut xor_arr = [0u8; 16];
    for i in 0..16 {
        xor_arr[i] = (padded[i] ^ key_bytes[i & 3]).rotate_left(2);
    }
    (xor_arr, low_word)
}

/// Applies [MS-DOC] XOR obfuscation in place to `buf` starting at `stream_offset`.
pub fn apply_word_xor_stream(buf: &mut [u8], stream_offset: usize, xor_key: &[u8; 16]) {
    for (i, b) in buf.iter_mut().enumerate() {
        if *b != 0 {
            let k = xor_key[(stream_offset + i) & 15];
            if *b != k {
                *b ^= k;
            }
        }
    }
}

/// Derives the 40-bit MD5 base key for [MS-DOC] 97-2003 Binary RC4 encryption.
pub fn derive_office97_rc4_base_key(password: &str, doc_salt_16: &[u8; 16]) -> [u8; 5] {
    let mut pw_u16 = Vec::with_capacity(32);
    for ch in password.encode_utf16().take(16) {
        pw_u16.extend_from_slice(&ch.to_le_bytes());
    }
    let h0 = md5_digest(&pw_u16);
    let mut salted = Vec::with_capacity(16 * (5 + 16));
    for _ in 0..16 {
        salted.extend_from_slice(&h0[0..5]);
        salted.extend_from_slice(doc_salt_16);
    }
    let h1 = md5_digest(&salted);
    let mut out = [0u8; 5];
    out.copy_from_slice(&h1[0..5]);
    out
}

/// Verifies a password against the `[MS-DOC]` Binary RC4 encrypted verifier & MD5 hash.
pub fn verify_office97_rc4_password(
    base_key_5: &[u8; 5],
    encrypted_verifier: &[u8; 16],
    encrypted_verifier_hash: &[u8; 16],
) -> bool {
    let mut key_in = [0u8; 9];
    key_in[0..5].copy_from_slice(base_key_5);
    let blk0_key = md5_digest(&key_in);
    let mut rc4 = Rc4Cipher::new(&blk0_key);
    let mut dec_ver = *encrypted_verifier;
    let mut dec_hash = *encrypted_verifier_hash;
    rc4.apply_keystream(&mut dec_ver);
    rc4.apply_keystream(&mut dec_hash);
    let expected = md5_digest(&dec_ver);
    expected == dec_hash
}

/// Generates encrypted verifier and verifier hash for [MS-DOC] 97-2003 Binary RC4 headers.
pub fn build_office97_rc4_verifier(
    base_key_5: &[u8; 5],
    plain_verifier: &[u8; 16],
) -> ([u8; 16], [u8; 16]) {
    let mut key_in = [0u8; 9];
    key_in[0..5].copy_from_slice(base_key_5);
    let blk0_key = md5_digest(&key_in);
    let mut rc4 = Rc4Cipher::new(&blk0_key);
    let mut enc_ver = *plain_verifier;
    let mut enc_hash = md5_digest(plain_verifier);
    rc4.apply_keystream(&mut enc_ver);
    rc4.apply_keystream(&mut enc_hash);
    (enc_ver, enc_hash)
}

/// Encrypts or decrypts `buf` starting at `start_offset` with [MS-DOC] 97-2003 512-byte-block Binary RC4.
pub fn apply_office97_rc4_stream(buf: &mut [u8], start_offset: usize, base_key_5: &[u8; 5]) {
    let mut pos = 0usize;
    while pos < buf.len() {
        let abs = start_offset + pos;
        let blk_num = (abs / 512) as u32;
        let blk_off = abs % 512;
        let take = (512 - blk_off).min(buf.len() - pos);

        let mut key_in = [0u8; 9];
        key_in[0..5].copy_from_slice(base_key_5);
        key_in[5..9].copy_from_slice(&blk_num.to_le_bytes());
        let blk_key = md5_digest(&key_in);
        let mut rc4 = Rc4Cipher::new(&blk_key);
        if blk_off > 0 {
            let mut discard = vec![0u8; blk_off];
            rc4.apply_keystream(&mut discard);
        }
        rc4.apply_keystream(&mut buf[pos..pos + take]);
        pos += take;
    }
}

/// Derives the 20-byte SHA-1 password hash `H_0` for `[MS-OFFCRYPTO]` RC4 CryptoAPI encryption.
pub fn derive_cryptoapi_rc4_base_hash(password: &str, salt: &[u8; 16]) -> [u8; 20] {
    let mut pw_buf = Vec::with_capacity(16 + password.len() * 2);
    pw_buf.extend_from_slice(salt);
    for ch in password.encode_utf16() {
        pw_buf.extend_from_slice(&ch.to_le_bytes());
    }
    sha1_digest(&pw_buf)
}

/// Derives the per-block RC4 key for `[MS-OFFCRYPTO]` RC4 CryptoAPI from `base_hash`, `block_num`, and `key_bits`.
pub fn derive_cryptoapi_rc4_block_key(
    base_hash: &[u8; 20],
    block_num: u32,
    key_bits: u32,
) -> Vec<u8> {
    let mut blk_in = [0u8; 24];
    blk_in[0..20].copy_from_slice(base_hash);
    blk_in[20..24].copy_from_slice(&block_num.to_le_bytes());
    let h = sha1_digest(&blk_in);
    let key_len = ((key_bits / 8) as usize).clamp(5, 16);
    if key_bits == 40 {
        let mut k16 = vec![0u8; 16];
        k16[0..5].copy_from_slice(&h[0..5]);
        k16
    } else {
        h[..key_len].to_vec()
    }
}

/// Verifies a password against a `[MS-OFFCRYPTO]` RC4 CryptoAPI verifier & SHA-1 hash.
pub fn verify_cryptoapi_rc4_password(
    base_hash: &[u8; 20],
    key_bits: u32,
    encrypted_verifier: &[u8; 16],
    encrypted_verifier_hash: &[u8],
) -> bool {
    if encrypted_verifier_hash.len() < 20 {
        return false;
    }
    let key0 = derive_cryptoapi_rc4_block_key(base_hash, 0, key_bits);
    let mut rc4 = Rc4Cipher::new(&key0);
    let mut dec_ver = *encrypted_verifier;
    let mut dec_hash = encrypted_verifier_hash[..20].to_vec();
    rc4.apply_keystream(&mut dec_ver);
    rc4.apply_keystream(&mut dec_hash);
    let expected = sha1_digest(&dec_ver);
    expected.as_slice() == dec_hash.as_slice()
}

/// Decrypts or encrypts `buf` starting at `start_offset` with `[MS-OFFCRYPTO]` 512-byte-block RC4 CryptoAPI.
pub fn apply_cryptoapi_rc4_stream(
    buf: &mut [u8],
    start_offset: usize,
    base_hash: &[u8; 20],
    key_bits: u32,
) {
    let mut pos = 0usize;
    while pos < buf.len() {
        let abs = start_offset + pos;
        let blk_num = (abs / 512) as u32;
        let blk_off = abs % 512;
        let take = (512 - blk_off).min(buf.len() - pos);

        let blk_key = derive_cryptoapi_rc4_block_key(base_hash, blk_num, key_bits);
        let mut rc4 = Rc4Cipher::new(&blk_key);
        if blk_off > 0 {
            let mut discard = vec![0u8; blk_off];
            rc4.apply_keystream(&mut discard);
        }
        rc4.apply_keystream(&mut buf[pos..pos + take]);
        pos += take;
    }
}
