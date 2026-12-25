// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_crypto::{
    aes_cfb128_decrypt, aes_cfb128_encrypt, aes_cfb8_decrypt, aes_cfb8_encrypt, aes_gcm_decrypt,
    aes_gcm_encrypt, aes_key_unwrap, aes_key_unwrap_pad, aes_key_wrap, aes_key_wrap_pad,
    b64_encode, build_emsa_pkcs1v15, canonicalize_xml_fragment, compute_document_protection_hash,
    compute_legacy_word_xor_verifier, ct_copy_if, ct_eq, ct_select_u8, ct_verify_tag,
    decrypt_office_package, encrypt_agile_package, encrypt_standard_package, hkdf_expand,
    hkdf_extract, hkdf_extract_and_expand, parse_xml_signature, pbkdf2_derive,
    read_cfb_encryption_streams, sha256_digest, sha512_digest, validate_encryption_info_strict,
    verify_document_protection_password, verify_xml_signature, AgileEncryptParams, BigUint,
    CryptoError, HashAlgorithm, RsaPublicKey, SecretBytes, Sha256Hasher, Sha512Hasher,
    StreamingHmac,
};
use std::collections::BTreeMap;

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    let clean: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    clean
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let s = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(s, 16).unwrap()
        })
        .collect()
}

fn rsa_test_keypair_512() -> (Vec<u8>, Vec<u8>, BigUint, BigUint) {
    let p_hex = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff43";
    let q_hex = "800000000000000000000000000000000000000000000000000000000000005f";
    let p = BigUint::from_be_bytes(&hex_to_bytes(p_hex)).unwrap();
    let q = BigUint::from_be_bytes(&hex_to_bytes(q_hex)).unwrap();
    let n = p.mul(&q);
    let one = BigUint::one();
    let phi = p
        .checked_sub(&one)
        .unwrap()
        .mul(&q.checked_sub(&one).unwrap());
    let e = BigUint::from_u64(65537);
    let d = mod_inv_extended(&e, &phi);
    let n_bytes = n.to_be_bytes_padded(n.bit_len().div_ceil(8)).unwrap();
    let e_bytes = e.to_be_bytes_padded(3).unwrap();
    (n_bytes, e_bytes, n, d)
}

fn mod_inv_extended(a: &BigUint, m: &BigUint) -> BigUint {
    let (mut old_r, mut r) = (m.clone(), a.clone());
    let (mut old_t, mut t) = (BigUint::zero(), BigUint::one());
    let mut old_neg = false;
    let mut t_neg = false;
    while !r.is_zero() {
        let (q, rem) = old_r.div_rem(&r).unwrap();
        let qt = q.mul(&t);
        let (next_t, next_neg) = signed_sub(&old_t, old_neg, &qt, t_neg);
        old_r = r;
        r = rem;
        old_t = t;
        old_neg = t_neg;
        t = next_t;
        t_neg = next_neg;
    }
    assert_eq!(old_r, BigUint::one(), "e and phi(n) must be coprime");
    if old_neg {
        m.checked_sub(&old_t).unwrap()
    } else {
        old_t
    }
}

fn signed_sub(a: &BigUint, a_neg: bool, b: &BigUint, b_neg: bool) -> (BigUint, bool) {
    if a_neg == b_neg {
        match a.cmp_val(b) {
            std::cmp::Ordering::Greater | std::cmp::Ordering::Equal => {
                (a.checked_sub(b).unwrap(), a_neg)
            }
            std::cmp::Ordering::Less => (b.checked_sub(a).unwrap(), !a_neg),
        }
    } else {
        (a.add(b), a_neg)
    }
}

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if body.len() < 128 {
        out.push(body.len() as u8);
    } else if body.len() <= 255 {
        out.push(0x81);
        out.push(body.len() as u8);
    } else {
        out.push(0x82);
        out.extend_from_slice(&(body.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(body);
    out
}

fn der_uint(be: &[u8]) -> Vec<u8> {
    let trimmed = match be.iter().position(|&b| b != 0) {
        Some(i) => &be[i..],
        None => &[0u8],
    };
    let mut body = Vec::new();
    if (trimmed[0] & 0x80) != 0 {
        body.push(0x00);
    }
    body.extend_from_slice(trimmed);
    der_tlv(0x02, &body)
}

#[test]
fn rfc3394_aes_128_192_256_key_wrap_vectors_and_tamper_rejection() {
    let kek128 = hex_to_bytes("000102030405060708090A0B0C0D0E0F");
    let pt128 = hex_to_bytes("00112233445566778899AABBCCDDEEFF");
    let exp128 = hex_to_bytes("1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5");
    let wrapped128 = aes_key_wrap(&kek128, &pt128).unwrap();
    assert_eq!(wrapped128, exp128);
    assert_eq!(aes_key_unwrap(&kek128, &wrapped128).unwrap(), pt128);

    let kek192 = hex_to_bytes("000102030405060708090A0B0C0D0E0F1011121314151617");
    let exp192 = hex_to_bytes("96778B25AE6CA435F92B5B97C050AED2468AB8A17AD84E5D");
    assert_eq!(aes_key_wrap(&kek192, &pt128).unwrap(), exp192);
    assert_eq!(aes_key_unwrap(&kek192, &exp192).unwrap(), pt128);

    let kek256 = hex_to_bytes("000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F");
    let pt256 = hex_to_bytes("00112233445566778899AABBCCDDEEFF000102030405060708090A0B0C0D0E0F");
    let exp256 = hex_to_bytes(
        "28C9F404C4B810F4CBCCB35CFB87F8263F5786E2D80ED326CBC7F0E71A99F43BFB988B9B7A02DD21",
    );
    assert_eq!(aes_key_wrap(&kek256, &pt256).unwrap(), exp256);
    assert_eq!(aes_key_unwrap(&kek256, &exp256).unwrap(), pt256);

    let mut tampered = exp256;
    tampered[0] ^= 0x01;
    assert_eq!(
        aes_key_unwrap(&kek256, &tampered),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert!(aes_key_wrap(&kek128, &[0u8; 8]).is_err());
    assert!(aes_key_wrap(&kek128, &[0u8; 15]).is_err());
}

#[test]
fn rfc5649_aes_key_wrap_with_padding_official_vectors() {
    let kek = hex_to_bytes("5840df6e29b02af1ab493b705bf16ea1ae8338f4dcc176a8");
    let pt20 = hex_to_bytes("c37b7e6492584340bed12207808941155068f738");
    let exp20 = hex_to_bytes("138bdeaa9b8fa7fc61f97742e72248ee5ae6ae5360d1ae6a5f54f373fa543b6a");
    let w20 = aes_key_wrap_pad(&kek, &pt20).unwrap();
    assert_eq!(w20, exp20);
    assert_eq!(aes_key_unwrap_pad(&kek, &w20).unwrap(), pt20);

    let pt7 = hex_to_bytes("466f7250617369");
    let exp7 = hex_to_bytes("afbeb0f07dfbf5419200f2ccb50bb24f");
    let w7 = aes_key_wrap_pad(&kek, &pt7).unwrap();
    assert_eq!(w7, exp7);
    assert_eq!(aes_key_unwrap_pad(&kek, &w7).unwrap(), pt7);

    let mut bad = exp7;
    bad[15] ^= 0x80;
    assert_eq!(
        aes_key_unwrap_pad(&kek, &bad),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert!(aes_key_wrap_pad(&kek, &[]).is_err());
}

#[test]
fn rfc5869_hkdf_sha256_test_cases_1_and_3_and_bounds() {
    let ikm = hex_to_bytes("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
    let salt = hex_to_bytes("000102030405060708090a0b0c");
    let info = hex_to_bytes("f0f1f2f3f4f5f6f7f8f9");
    let exp_prk = hex_to_bytes("077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5");
    let exp_okm = hex_to_bytes(
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865",
    );
    let prk = hkdf_extract(HashAlgorithm::Sha256, &salt, &ikm);
    assert_eq!(prk, exp_prk);
    assert_eq!(
        hkdf_expand(HashAlgorithm::Sha256, &prk, &info, 42).unwrap(),
        exp_okm
    );
    assert_eq!(
        hkdf_extract_and_expand(HashAlgorithm::Sha256, &salt, &ikm, &info, 42),
        exp_okm
    );

    let prk3 = hkdf_extract(HashAlgorithm::Sha256, &[], &ikm);
    let okm3 = hkdf_expand(HashAlgorithm::Sha256, &prk3, &[], 42).unwrap();
    assert_eq!(
        okm3,
        hex_to_bytes(
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
        )
    );

    assert!(hkdf_expand(HashAlgorithm::Sha256, &prk, &info, 255 * 32 + 1).is_err());
    assert!(hkdf_expand(HashAlgorithm::Sha256, &[0u8; 16], &info, 32).is_err());
}

#[test]
fn hkdf_sha512_derivation_and_zero_length_okm() {
    let prk = hkdf_extract(HashAlgorithm::Sha512, b"docx4-salt", b"docx4-ikm");
    assert_eq!(prk.len(), 64);
    let empty = hkdf_expand(HashAlgorithm::Sha512, &prk, b"info", 0).unwrap();
    assert!(empty.is_empty());
    let okm_a = hkdf_expand(HashAlgorithm::Sha512, &prk, b"ctx-a", 96).unwrap();
    let okm_b = hkdf_expand(HashAlgorithm::Sha512, &prk, b"ctx-b", 96).unwrap();
    assert_eq!(okm_a.len(), 96);
    assert_ne!(okm_a, okm_b);
    assert!(hkdf_expand(HashAlgorithm::Sha512, &prk, b"ctx", 255 * 64 + 1).is_err());
}

#[test]
fn rfc6070_pbkdf2_hmac_sha1_and_sha256_sha512_vectors() {
    let dk1 = pbkdf2_derive(HashAlgorithm::Sha1, b"password", b"salt", 1, 20);
    assert_eq!(
        dk1,
        hex_to_bytes("0c60c80f961f0e71f3a9b524af6012062fe037a6")
    );

    let dk2 = pbkdf2_derive(HashAlgorithm::Sha1, b"password", b"salt", 2, 20);
    assert_eq!(
        dk2,
        hex_to_bytes("ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957")
    );

    let dk256 = pbkdf2_derive(HashAlgorithm::Sha256, b"password", b"salt", 1, 32);
    assert_eq!(
        dk256,
        hex_to_bytes("120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b")
    );

    let dk256_2 = pbkdf2_derive(HashAlgorithm::Sha256, b"password", b"salt", 2, 32);
    assert_eq!(
        dk256_2,
        hex_to_bytes("ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43")
    );

    let dk512 = pbkdf2_derive(HashAlgorithm::Sha512, b"password", b"salt", 1, 64);
    assert_eq!(
        dk512,
        hex_to_bytes(
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce"
        )
    );
}

#[test]
fn nist_sp800_38d_aes_gcm_vectors_and_aad_tamper_rejection() {
    let key = [0u8; 16];
    let nonce = [0u8; 12];
    let (ct, tag) = aes_gcm_encrypt(&key, &nonce, &[], &[]).unwrap();
    assert!(ct.is_empty());
    assert_eq!(
        tag.as_slice(),
        hex_to_bytes("58e2fccefa7e3061367f1d57a4e7455a").as_slice()
    );
    assert!(aes_gcm_decrypt(&key, &nonce, &[], &ct, &tag)
        .unwrap()
        .is_empty());

    let key2 = hex_to_bytes("feffe9928665731c6d6a8f9467308308");
    let nonce2: [u8; 12] = hex_to_bytes("cafebabefacedbaddecaf888").try_into().unwrap();
    let aad2 = hex_to_bytes("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let pt2 = hex_to_bytes(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
    );
    let exp_ct2 = hex_to_bytes(
        "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091",
    );
    let exp_tag2 = hex_to_bytes("5bc94fbc3221a5db94fae95ae7121a47");
    let (ct2, tag2) = aes_gcm_encrypt(&key2, &nonce2, &aad2, &pt2).unwrap();
    assert_eq!(ct2, exp_ct2);
    assert_eq!(tag2.as_slice(), exp_tag2.as_slice());
    assert_eq!(
        aes_gcm_decrypt(&key2, &nonce2, &aad2, &ct2, &tag2).unwrap(),
        pt2
    );

    let mut bad_aad = aad2.clone();
    bad_aad[0] ^= 0x01;
    assert_eq!(
        aes_gcm_decrypt(&key2, &nonce2, &bad_aad, &ct2, &tag2),
        Err(CryptoError::IntegrityCheckFailed)
    );
}

#[test]
fn nist_sp800_38a_aes_cfb128_and_cfb8_vectors_and_roundtrip() {
    let key = hex_to_bytes("2b7e151628aed2a6abf7158809cf4f3c");
    let iv: [u8; 16] = hex_to_bytes("000102030405060708090a0b0c0d0e0f")
        .try_into()
        .unwrap();
    let pt = hex_to_bytes("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
    let exp_cfb128 =
        hex_to_bytes("3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b");
    let ct128 = aes_cfb128_encrypt(&key, &iv, &pt).unwrap();
    assert_eq!(ct128, exp_cfb128);
    assert_eq!(aes_cfb128_decrypt(&key, &iv, &ct128).unwrap(), pt);

    let msg = b"partial-block CFB-8 stream check 12345!";
    let ct8 = aes_cfb8_encrypt(&key, &iv, msg).unwrap();
    assert_ne!(ct8, msg);
    assert_eq!(aes_cfb8_decrypt(&key, &iv, &ct8).unwrap(), msg);
}

#[test]
fn streaming_sha256_sha512_and_hmac_match_oneshot_across_chunk_boundaries() {
    let payload: Vec<u8> = (0..600).map(|i| ((i * 37 + 13) & 0xFF) as u8).collect();
    let expected_256 = sha256_digest(&payload);
    let expected_512 = sha512_digest(&payload);
    let key_long = vec![0x5Au8; 140];
    let expected_hmac_256 = HashAlgorithm::Sha256.hmac(&key_long, &payload);
    let expected_hmac_512 = HashAlgorithm::Sha512.hmac(&key_long, &payload);

    for step in [1usize, 7, 31, 64, 127, 128, 137] {
        let mut h256 = Sha256Hasher::new();
        let mut h512 = Sha512Hasher::new();
        let mut m256 = StreamingHmac::new_sha256(&key_long);
        let mut m512 = StreamingHmac::new_sha512(&key_long);
        for chunk in payload.chunks(step) {
            h256.update(chunk);
            h512.update(chunk);
            m256.update(chunk);
            m512.update(chunk);
        }
        assert_eq!(h256.finalize(), expected_256);
        assert_eq!(h512.finalize(), expected_512);
        assert_eq!(m256.finalize(), expected_hmac_256);
        assert_eq!(m512.finalize(), expected_hmac_512);
    }
}

#[test]
fn constant_time_helpers_and_secret_bytes_behavior() {
    let mut secret = SecretBytes::from_slice(b"super-secret-key");
    assert_eq!(secret.len(), 16);
    assert!(!secret.is_empty());
    assert!(secret.ct_equals(b"super-secret-key"));
    assert!(!secret.ct_equals(b"super-secret-kez"));
    assert!(format!("{:?}", secret).contains("len: 16"));
    assert!(!format!("{:?}", secret).contains("super-secret"));

    let mut dst = [0x11u8; 4];
    ct_copy_if(false, &mut dst, &[0x22; 4]).unwrap();
    assert_eq!(dst, [0x11; 4]);
    ct_copy_if(true, &mut dst, &[0x22; 4]).unwrap();
    assert_eq!(dst, [0x22; 4]);
    assert!(ct_copy_if(true, &mut dst, &[0x22; 3]).is_err());

    assert_eq!(ct_select_u8(1, 0xAA, 0x55), 0xAA);
    assert_eq!(ct_select_u8(0, 0xAA, 0x55), 0x55);
    assert!(ct_verify_tag(b"abc", b"abc").is_ok());
    assert_eq!(
        ct_verify_tag(b"abc", b"abd"),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert!(ct_eq(secret.as_slice(), b"super-secret-key"));
    secret.as_mut_slice()[0] = 0;
    assert!(!secret.ct_equals(b"super-secret-key"));
}

#[test]
fn biguint_arithmetic_division_and_mod_pow_identities() {
    let a = BigUint::from_be_bytes(&hex_to_bytes("fedcba9876543210fedcba9876543210")).unwrap();
    let b = BigUint::from_be_bytes(&hex_to_bytes("0123456789abcdef0123456789abcdef")).unwrap();
    let sum = a.add(&b);
    assert_eq!(sum.checked_sub(&b).unwrap(), a);
    assert!(b.checked_sub(&a).is_none());

    let prod = a.mul(&b);
    let (q, r) = prod.div_rem(&b).unwrap();
    assert_eq!(q, a);
    assert!(r.is_zero());

    let p = BigUint::from_u64(1_000_000_007);
    let base = BigUint::from_u64(123_456_789);
    let exp = BigUint::from_u64(1_000_000_006);
    assert_eq!(base.mod_pow(&exp, &p).unwrap(), BigUint::one());

    let oversized = vec![0xFFu8; 1025];
    assert!(BigUint::from_be_bytes(&oversized).is_err());
}

#[test]
fn rsa_pkcs1v15_verifies_valid_signature_and_rejects_forgeries() {
    let (n_bytes, e_bytes, n_int, d_int) = rsa_test_keypair_512();
    let pub_key = RsaPublicKey::from_components(&n_bytes, &e_bytes).unwrap();
    let msg = b"ECMA-376 SignedInfo canonical bytes";
    let digest = HashAlgorithm::Sha256.digest(msg);
    let em = build_emsa_pkcs1v15(HashAlgorithm::Sha256, &digest, pub_key.modulus_bytes).unwrap();
    let em_int = BigUint::from_be_bytes(&em).unwrap();
    let sig_int = em_int.mod_pow(&d_int, &n_int).unwrap();
    let sig_bytes = sig_int.to_be_bytes_padded(pub_key.modulus_bytes).unwrap();

    assert!(pub_key
        .verify_pkcs1v15(HashAlgorithm::Sha256, msg, &sig_bytes)
        .is_ok());

    let mut flipped = sig_bytes.clone();
    flipped[10] ^= 0x01;
    assert_eq!(
        pub_key.verify_pkcs1v15(HashAlgorithm::Sha256, msg, &flipped),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert_eq!(
        pub_key.verify_pkcs1v15(HashAlgorithm::Sha256, b"tampered", &sig_bytes),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert_eq!(
        pub_key.verify_pkcs1v15(HashAlgorithm::Sha1, msg, &sig_bytes),
        Err(CryptoError::IntegrityCheckFailed)
    );
    assert!(matches!(
        pub_key.verify_pkcs1v15(HashAlgorithm::Sha512, msg, &sig_bytes),
        Err(CryptoError::CipherError(_))
    ));
}

#[test]
fn rsa_der_pkcs1_spki_and_x509_extraction_and_malformed_rejection() {
    let (n_bytes, e_bytes, _, _) = rsa_test_keypair_512();
    let mut pkcs1_body = Vec::new();
    pkcs1_body.extend_from_slice(&der_uint(&n_bytes));
    pkcs1_body.extend_from_slice(&der_uint(&e_bytes));
    let pkcs1_der = der_tlv(0x30, &pkcs1_body);

    let k1 = RsaPublicKey::from_pkcs1_der(&pkcs1_der).unwrap();
    let mut oid_alg = der_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01],
    );
    oid_alg.extend_from_slice(&der_tlv(0x05, &[]));
    let alg_seq = der_tlv(0x30, &oid_alg);
    let mut bit_str_body = vec![0x00];
    bit_str_body.extend_from_slice(&pkcs1_der);
    let mut spki_body = Vec::new();
    spki_body.extend_from_slice(&alg_seq);
    spki_body.extend_from_slice(&der_tlv(0x03, &bit_str_body));
    let spki_der = der_tlv(0x30, &spki_body);

    let k2 = RsaPublicKey::from_spki_der(&spki_der).unwrap();
    assert_eq!(k1, k2);

    let mut tbs = Vec::new();
    tbs.extend_from_slice(&der_tlv(0xA0, &der_uint(&[2])));
    tbs.extend_from_slice(&der_uint(&[1]));
    tbs.extend_from_slice(&alg_seq);
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&der_tlv(0x30, &[]));
    tbs.extend_from_slice(&spki_der);
    let cert_der = der_tlv(0x30, &der_tlv(0x30, &tbs));
    let k3 = RsaPublicKey::from_x509_cert_der(&cert_der).unwrap();
    assert_eq!(k1, k3);

    assert!(RsaPublicKey::from_pkcs1_der(&[0x30, 0x81, 0x02, 0x02, 0x00]).is_err());
    assert!(RsaPublicKey::from_components(&[0x01; 32], &[0x01, 0x00, 0x01]).is_err());
}

#[test]
fn xmldsig_c14n_sorts_namespaces_and_attributes_and_expands_empty_tags() {
    let input = "<ds:SignedInfo b=\"2\" xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" a='1&amp;2'><ds:CanonicalizationMethod Algorithm=\"http://example/c14n\"/></ds:SignedInfo>";
    let c14n = canonicalize_xml_fragment(input).unwrap();
    assert_eq!(
        c14n,
        "<ds:SignedInfo xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" a=\"1&amp;2\" b=\"2\"><ds:CanonicalizationMethod Algorithm=\"http://example/c14n\"></ds:CanonicalizationMethod></ds:SignedInfo>"
    );
}

#[test]
fn xmldsig_end_to_end_verification_and_part_tamper_detection() {
    let (n_bytes, e_bytes, n_int, d_int) = rsa_test_keypair_512();
    let pub_key = RsaPublicKey::from_components(&n_bytes, &e_bytes).unwrap();
    let doc_xml = b"<w:document><w:body><w:p>Signed contract</w:p></w:body></w:document>".to_vec();
    let digest_b64 = b64_encode(&HashAlgorithm::Sha256.digest(&doc_xml));
    let signed_info = format!(
        "<SignedInfo xmlns=\"http://www.w3.org/2000/09/xmldsig#\"><CanonicalizationMethod Algorithm=\"http://www.w3.org/TR/2001/REC-xml-c14n-20010315\"/><SignatureMethod Algorithm=\"http://www.w3.org/2001/04/xmldsig-more#rsa-sha256\"/><Reference URI=\"/word/document.xml\"><DigestMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#sha256\"/><DigestValue>{}</DigestValue></Reference></SignedInfo>",
        digest_b64
    );
    let c14n_si = canonicalize_xml_fragment(&signed_info).unwrap();
    let si_digest = HashAlgorithm::Sha256.digest(c14n_si.as_bytes());
    let em = build_emsa_pkcs1v15(HashAlgorithm::Sha256, &si_digest, pub_key.modulus_bytes).unwrap();
    let sig_bytes = BigUint::from_be_bytes(&em)
        .unwrap()
        .mod_pow(&d_int, &n_int)
        .unwrap()
        .to_be_bytes_padded(pub_key.modulus_bytes)
        .unwrap();

    let sig_xml = format!(
        "<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\">{signed_info}<SignatureValue>{}</SignatureValue><KeyInfo><KeyValue><RSAKeyValue><Modulus>{}</Modulus><Exponent>{}</Exponent></RSAKeyValue></KeyValue></KeyInfo></Signature>",
        b64_encode(&sig_bytes),
        b64_encode(&n_bytes),
        b64_encode(&e_bytes)
    );
    let parsed = parse_xml_signature(&sig_xml).unwrap();
    let mut parts = BTreeMap::new();
    parts.insert("word/document.xml".to_string(), doc_xml);

    let report = verify_xml_signature(&parsed, &parts, None).unwrap();
    assert!(report.signature_valid);
    assert_eq!(report.verified_references, 1);
    assert!(report.missing_references.is_empty());
    assert!(report.digest_mismatches.is_empty());

    parts.insert("word/document.xml".to_string(), b"tampered".to_vec());
    let tampered_report = verify_xml_signature(&parsed, &parts, None).unwrap();
    assert!(!tampered_report.signature_valid);
    assert_eq!(
        tampered_report.digest_mismatches,
        vec!["/word/document.xml".to_string()]
    );
}

#[test]
fn encryption_info_strict_validation_for_agile_and_standard_packages() {
    let plain = b"PK\x03\x04fake-ooxml-zip-payload-for-roundtrip-testing".to_vec();
    let params = AgileEncryptParams {
        key_bits: 256,
        key_data_salt: [0x11; 16],
        pw_salt: [0x22; 16],
        verifier_seed: [0x33; 16],
        secret_key: vec![0x44; 32],
        hmac_key_plain: vec![0x55; 64],
        spin_count: 100,
        hash_alg: HashAlgorithm::Sha512,
    };
    let agile_ole = encrypt_agile_package(&plain, "secret-pass", &params).unwrap();
    assert_eq!(
        decrypt_office_package(&agile_ole, "secret-pass").unwrap(),
        plain
    );
    assert_eq!(
        decrypt_office_package(&agile_ole, "wrong-pass"),
        Err(CryptoError::InvalidPassword)
    );
    let (agile_info, _) = read_cfb_encryption_streams(&agile_ole).unwrap();
    let summary = validate_encryption_info_strict(&agile_info).unwrap();
    assert!(summary.is_agile);
    assert_eq!(summary.key_bits, 256);
    assert!(summary.has_hmac_integrity);

    let std_ole = encrypt_standard_package(&plain, "std-pass", &[0x77; 16], &[0x88; 16]).unwrap();
    assert_eq!(decrypt_office_package(&std_ole, "std-pass").unwrap(), plain);
    let (std_info, _) = read_cfb_encryption_streams(&std_ole).unwrap();
    let std_summary = validate_encryption_info_strict(&std_info).unwrap();
    assert!(!std_summary.is_agile);
    assert_eq!(std_summary.key_bits, 128);
    assert!(!std_summary.has_hmac_integrity);

    assert!(validate_encryption_info_strict(&[9, 0, 9, 0, 0, 0, 0, 0]).is_err());
}

#[test]
fn document_write_protection_hash_and_legacy_xor_verifier() {
    let salt = [0xA5u8; 16];
    let creds = compute_document_protection_hash("EditLock!23", &salt, HashAlgorithm::Sha512, 1000);
    assert!(verify_document_protection_password(
        "EditLock!23",
        &creds.salt_b64,
        &creds.hash_b64,
        creds.alg,
        creds.spin_count,
    )
    .unwrap());
    assert!(!verify_document_protection_password(
        "WrongLock!23",
        &creds.salt_b64,
        &creds.hash_b64,
        creds.alg,
        creds.spin_count,
    )
    .unwrap());

    let xor_v = compute_legacy_word_xor_verifier("password");
    assert_ne!(xor_v, 0);
    assert_eq!(xor_v, compute_legacy_word_xor_verifier("password"));
    assert_ne!(xor_v, compute_legacy_word_xor_verifier("Password"));
}
