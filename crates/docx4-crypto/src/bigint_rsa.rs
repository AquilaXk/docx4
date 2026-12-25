// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust arbitrary-precision unsigned integer arithmetic, ASN.1 DER public key reader,
//! and RFC 8017 RSA / PKCS#1 v1.5 signature verification.

use crate::sha::HashAlgorithm;
use crate::{ct_eq, CryptoError};
use std::cmp::Ordering;

/// Maximum supported modulus size in 32-bit limbs (8192 bits).
pub const MAX_BIGUINT_LIMBS: usize = 256;

/// Little-endian base-`2^32` unsigned big integer for RSA modular exponentiation.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    /// Returns the integer zero.
    pub fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    /// Returns the integer one.
    pub fn one() -> Self {
        Self { limbs: vec![1] }
    }

    /// Constructs a `BigUint` from a `u64`.
    pub fn from_u64(v: u64) -> Self {
        if v == 0 {
            return Self::zero();
        }
        let lo = v as u32;
        let hi = (v >> 32) as u32;
        if hi == 0 {
            Self { limbs: vec![lo] }
        } else {
            Self {
                limbs: vec![lo, hi],
            }
        }
    }

    /// Parses an unsigned big-endian byte slice with Fail-Closed limb bound.
    pub fn from_be_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        let mut start = 0usize;
        while start < bytes.len() && bytes[start] == 0 {
            start += 1;
        }
        let sig = &bytes[start..];
        if sig.is_empty() {
            return Ok(Self::zero());
        }
        let num_limbs = sig.len().div_ceil(4);
        if num_limbs > MAX_BIGUINT_LIMBS {
            return Err(CryptoError::MalformedDescriptor(
                "BigUint exceeds 8192-bit safety limit",
            ));
        }
        let mut limbs = vec![0u32; num_limbs];
        for (idx, &b) in sig.iter().rev().enumerate() {
            limbs[idx / 4] |= (b as u32) << ((idx % 4) * 8);
        }
        let mut out = Self { limbs };
        out.trim();
        Ok(out)
    }

    /// Serializes to an exact big-endian byte vector of `len` bytes, failing if value overflows.
    pub fn to_be_bytes_padded(&self, len: usize) -> Result<Vec<u8>, CryptoError> {
        let needed = self.bit_len().div_ceil(8);
        if needed > len {
            return Err(CryptoError::CipherError(
                "BigUint does not fit in requested output byte length",
            ));
        }
        let mut out = vec![0u8; len];
        for (i, &limb) in self.limbs.iter().enumerate() {
            let bytes = limb.to_le_bytes();
            for (j, &b) in bytes.iter().enumerate() {
                let pos_from_end = i * 4 + j;
                if pos_from_end < len {
                    out[len - 1 - pos_from_end] = b;
                }
            }
        }
        Ok(out)
    }

    /// Returns true if the integer is zero.
    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    /// Returns true if the integer is odd.
    pub(crate) fn is_odd(&self) -> bool {
        self.limbs.first().is_some_and(|&w| (w & 1) == 1)
    }

    /// Returns the bit length (`0` for zero).
    pub fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    /// Tests whether bit `idx` (0 = LSB) is set.
    pub fn bit(&self, idx: usize) -> bool {
        let limb_idx = idx / 32;
        let bit_idx = idx % 32;
        self.limbs
            .get(limb_idx)
            .is_some_and(|&w| ((w >> bit_idx) & 1) == 1)
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    /// Compares two unsigned big integers.
    pub fn cmp_val(&self, other: &Self) -> Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for (&a, &b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
            if a != b {
                return a.cmp(&b);
            }
        }
        Ordering::Equal
    }

    /// Adds two unsigned big integers.
    pub fn add(&self, other: &Self) -> Self {
        let max_len = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(max_len + 1);
        let mut carry = 0u64;
        for i in 0..max_len {
            let a = *self.limbs.get(i).unwrap_or(&0) as u64;
            let b = *other.limbs.get(i).unwrap_or(&0) as u64;
            let sum = a + b + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    /// Subtracts `other` from `self`, returning `None` if `self < other`.
    pub fn checked_sub(&self, other: &Self) -> Option<Self> {
        if self.cmp_val(other) == Ordering::Less {
            return None;
        }
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for (i, &limb) in self.limbs.iter().enumerate() {
            let a = limb as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(diff as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        Some(res)
    }

    /// Multiplies two unsigned big integers via schoolbook limb multiplication.
    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            let a64 = a as u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let prod = a64 * (b as u64) + (out[i + j] as u64) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            out[i + other.limbs.len()] = carry as u32;
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    /// Computes `(self / divisor, self % divisor)` using binary long division.
    pub fn div_rem(&self, divisor: &Self) -> Result<(Self, Self), CryptoError> {
        if divisor.is_zero() {
            return Err(CryptoError::CipherError("BigUint division by zero"));
        }
        if self.cmp_val(divisor) == Ordering::Less {
            return Ok((Self::zero(), self.clone()));
        }
        let bits = self.bit_len();
        let mut q = vec![0u32; self.limbs.len()];
        let mut rem = Self::zero();
        for bit_idx in (0..bits).rev() {
            rem.shl1_in_place();
            if self.bit(bit_idx) {
                rem.set_lsb();
            }
            if rem.cmp_val(divisor) != Ordering::Less {
                rem.sub_assign_unchecked(divisor);
                q[bit_idx / 32] |= 1u32 << (bit_idx % 32);
            }
        }
        let mut quot = Self { limbs: q };
        quot.trim();
        Ok((quot, rem))
    }

    /// Computes `(self ^ exp) mod modulus` via left-to-right binary exponentiation.
    pub fn mod_pow(&self, exp: &Self, modulus: &Self) -> Result<Self, CryptoError> {
        if modulus.is_zero() {
            return Err(CryptoError::CipherError("BigUint modulus cannot be zero"));
        }
        if modulus == &Self::one() {
            return Ok(Self::zero());
        }
        let (_, base) = self.div_rem(modulus)?;
        let mut acc = Self::one();
        let exp_bits = exp.bit_len();
        for bit_idx in (0..exp_bits).rev() {
            let sq = acc.mul(&acc);
            let (_, r) = sq.div_rem(modulus)?;
            acc = r;
            if exp.bit(bit_idx) {
                let prod = acc.mul(&base);
                let (_, r2) = prod.div_rem(modulus)?;
                acc = r2;
            }
        }
        Ok(acc)
    }

    fn shl1_in_place(&mut self) {
        let mut carry = 0u32;
        for limb in &mut self.limbs {
            let next_carry = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next_carry;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    fn set_lsb(&mut self) {
        if self.limbs.is_empty() {
            self.limbs.push(1);
        } else {
            self.limbs[0] |= 1;
        }
    }

    fn sub_assign_unchecked(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for (i, limb) in self.limbs.iter_mut().enumerate() {
            let a = *limb as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            *limb = diff as u32;
        }
        self.trim();
    }
}

/// Minimal strict ASN.1 DER cursor for RSA public keys and X.509 certificates.
#[derive(Clone, Copy)]
pub struct DerReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    /// Creates a new DER cursor over `bytes`.
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// Returns true if all bytes have been consumed.
    pub fn is_empty(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    /// Reads the next TLV element returning `(tag, value_slice)`.
    pub(crate) fn read_tlv(&mut self) -> Result<(u8, &'a [u8]), CryptoError> {
        if self.pos >= self.bytes.len() {
            return Err(CryptoError::TruncatedStream("DER TLV header"));
        }
        let tag = self.bytes[self.pos];
        self.pos += 1;
        let len = self.read_length()?;
        let end = self
            .pos
            .checked_add(len)
            .ok_or(CryptoError::MalformedDescriptor("DER length overflow"))?;
        if end > self.bytes.len() {
            return Err(CryptoError::TruncatedStream("DER TLV value"));
        }
        let val = &self.bytes[self.pos..end];
        self.pos = end;
        Ok((tag, val))
    }

    /// Reads a DER `SEQUENCE` (tag `0x30`) and returns a sub-reader over its contents.
    pub(crate) fn read_sequence(&mut self) -> Result<Self, CryptoError> {
        let (tag, val) = self.read_tlv()?;
        if tag != 0x30 {
            return Err(CryptoError::MalformedDescriptor("expected DER SEQUENCE"));
        }
        Ok(Self::new(val))
    }

    /// Reads a positive DER `INTEGER` (tag `0x02`) and strips a valid single leading zero sign byte.
    pub(crate) fn read_positive_integer(&mut self) -> Result<&'a [u8], CryptoError> {
        let (tag, val) = self.read_tlv()?;
        if tag != 0x02 || val.is_empty() {
            return Err(CryptoError::MalformedDescriptor("expected DER INTEGER"));
        }
        if (val[0] & 0x80) != 0 {
            return Err(CryptoError::MalformedDescriptor(
                "negative DER INTEGER where unsigned expected",
            ));
        }
        if val.len() > 1 && val[0] == 0x00 {
            if (val[1] & 0x80) == 0 {
                return Err(CryptoError::MalformedDescriptor(
                    "non-minimal DER INTEGER leading zero",
                ));
            }
            return Ok(&val[1..]);
        }
        Ok(val)
    }

    /// Reads a DER `BIT STRING` (tag `0x03`), requiring zero unused trailing bits.
    pub(crate) fn read_bit_string_aligned(&mut self) -> Result<&'a [u8], CryptoError> {
        let (tag, val) = self.read_tlv()?;
        if tag != 0x03 || val.is_empty() || val[0] != 0 {
            return Err(CryptoError::MalformedDescriptor(
                "expected byte-aligned DER BIT STRING",
            ));
        }
        Ok(&val[1..])
    }

    fn read_length(&mut self) -> Result<usize, CryptoError> {
        if self.pos >= self.bytes.len() {
            return Err(CryptoError::TruncatedStream("DER length byte"));
        }
        let first = self.bytes[self.pos];
        self.pos += 1;
        if (first & 0x80) == 0 {
            return Ok(first as usize);
        }
        let count = (first & 0x7F) as usize;
        if count == 0 || count > 4 || self.pos + count > self.bytes.len() {
            return Err(CryptoError::MalformedDescriptor(
                "invalid DER length encoding",
            ));
        }
        let mut len = 0usize;
        for &b in &self.bytes[self.pos..self.pos + count] {
            len = (len << 8) | (b as usize);
        }
        self.pos += count;
        if len < 128 {
            return Err(CryptoError::MalformedDescriptor(
                "non-canonical DER long-form length",
            ));
        }
        Ok(len)
    }
}

/// RSA public key `(n, e)` for RFC 8017 PKCS#1 v1.5 signature verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RsaPublicKey {
    pub modulus: BigUint,
    pub exponent: BigUint,
    pub modulus_bytes: usize,
}

impl RsaPublicKey {
    /// Constructs an RSA public key from big-endian modulus `n` and public exponent `e`.
    pub fn from_components(n_be: &[u8], e_be: &[u8]) -> Result<Self, CryptoError> {
        let modulus = BigUint::from_be_bytes(n_be)?;
        let exponent = BigUint::from_be_bytes(e_be)?;
        let bits = modulus.bit_len();
        if bits < 512 || !modulus.is_odd() {
            return Err(CryptoError::MalformedDescriptor(
                "RSA modulus must be odd and at least 512 bits",
            ));
        }
        if exponent.cmp_val(&BigUint::from_u64(3)) == Ordering::Less || !exponent.is_odd() {
            return Err(CryptoError::MalformedDescriptor(
                "RSA public exponent must be odd and >= 3",
            ));
        }
        let modulus_bytes = bits.div_ceil(8);
        Ok(Self {
            modulus,
            exponent,
            modulus_bytes,
        })
    }

    /// Parses a PKCS#1 `RSAPublicKey ::= SEQUENCE { modulus INTEGER, publicExponent INTEGER }`.
    pub fn from_pkcs1_der(der: &[u8]) -> Result<Self, CryptoError> {
        let mut root = DerReader::new(der);
        let mut seq = root.read_sequence()?;
        if !root.is_empty() {
            return Err(CryptoError::MalformedDescriptor(
                "trailing DER bytes after RSAPublicKey",
            ));
        }
        let n = seq.read_positive_integer()?;
        let e = seq.read_positive_integer()?;
        if !seq.is_empty() {
            return Err(CryptoError::MalformedDescriptor(
                "unexpected extra RSAPublicKey fields",
            ));
        }
        Self::from_components(n, e)
    }

    /// Parses an X.509 `SubjectPublicKeyInfo` DER structure containing an RSA key.
    pub fn from_spki_der(der: &[u8]) -> Result<Self, CryptoError> {
        let mut root = DerReader::new(der);
        let mut seq = root.read_sequence()?;
        let mut alg_id = seq.read_sequence()?;
        let (oid_tag, oid) = alg_id.read_tlv()?;
        const RSA_ENCRYPTION_OID: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
        if oid_tag != 0x06 || oid != RSA_ENCRYPTION_OID {
            return Err(CryptoError::MalformedDescriptor(
                "SPKI algorithm is not rsaEncryption",
            ));
        }
        let key_bits = seq.read_bit_string_aligned()?;
        Self::from_pkcs1_der(key_bits)
    }

    /// Extracts an RSA public key from a DER-encoded X.509 v1/v3 certificate.
    pub fn from_x509_cert_der(cert_der: &[u8]) -> Result<Self, CryptoError> {
        let mut root = DerReader::new(cert_der);
        let mut cert = root.read_sequence()?;
        let mut tbs = cert.read_sequence()?;
        let (first_tag, _) = tbs.read_tlv()?;
        if first_tag == 0xA0 {
            let _serial = tbs.read_tlv()?;
        }
        let _sig_alg = tbs.read_tlv()?;
        let _issuer = tbs.read_tlv()?;
        let _validity = tbs.read_tlv()?;
        let _subject = tbs.read_tlv()?;
        let spki_start = tbs.pos;
        let _spki = tbs.read_tlv()?;
        let spki_slice = &tbs.bytes[spki_start..tbs.pos];
        Self::from_spki_der(spki_slice)
    }

    /// Verifies an RFC 8017 RSASSA-PKCS1-v1_5 signature over `message`.
    pub fn verify_pkcs1v15(
        &self,
        alg: HashAlgorithm,
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), CryptoError> {
        let digest = alg.digest(message);
        self.verify_pkcs1v15_prehashed(alg, &digest, signature)
    }

    /// Verifies an RSASSA-PKCS1-v1_5 signature over an already-computed `digest`.
    pub(crate) fn verify_pkcs1v15_prehashed(
        &self,
        alg: HashAlgorithm,
        digest: &[u8],
        signature: &[u8],
    ) -> Result<(), CryptoError> {
        if signature.len() != self.modulus_bytes {
            return Err(CryptoError::IntegrityCheckFailed);
        }
        if digest.len() != alg.digest_len() {
            return Err(CryptoError::CipherError(
                "digest length mismatch for HashAlgorithm",
            ));
        }
        let sig_int = BigUint::from_be_bytes(signature)?;
        if sig_int.cmp_val(&self.modulus) != Ordering::Less {
            return Err(CryptoError::IntegrityCheckFailed);
        }
        let em_int = sig_int.mod_pow(&self.exponent, &self.modulus)?;
        let em = em_int.to_be_bytes_padded(self.modulus_bytes)?;
        let expected = build_emsa_pkcs1v15(alg, digest, self.modulus_bytes)?;
        if ct_eq(&em, &expected) {
            Ok(())
        } else {
            Err(CryptoError::IntegrityCheckFailed)
        }
    }
}

/// Builds the exact RFC 8017 EMSA-PKCS1-v1_5 encoded message block (`0x00 || 0x01 || PS || 0x00 || T`).
pub fn build_emsa_pkcs1v15(
    alg: HashAlgorithm,
    digest: &[u8],
    em_len: usize,
) -> Result<Vec<u8>, CryptoError> {
    let prefix = digest_info_prefix(alg);
    let t_len = prefix.len() + digest.len();
    if em_len < t_len + 11 {
        return Err(CryptoError::CipherError(
            "RSA modulus too small for EMSA-PKCS1-v1_5",
        ));
    }
    let ps_len = em_len - t_len - 3;
    let mut em = Vec::with_capacity(em_len);
    em.push(0x00);
    em.push(0x01);
    em.resize(2 + ps_len, 0xFF);
    em.push(0x00);
    em.extend_from_slice(prefix);
    em.extend_from_slice(digest);
    Ok(em)
}

fn digest_info_prefix(alg: HashAlgorithm) -> &'static [u8] {
    match alg {
        HashAlgorithm::Sha1 => &[
            0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04,
            0x14,
        ],
        HashAlgorithm::Sha256 => &[
            0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x01, 0x05, 0x00, 0x04, 0x20,
        ],
        HashAlgorithm::Sha384 => &[
            0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x02, 0x05, 0x00, 0x04, 0x30,
        ],
        HashAlgorithm::Sha512 => &[
            0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x03, 0x05, 0x00, 0x04, 0x40,
        ],
    }
}
