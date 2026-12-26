// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adversarial tests for `CryptoPolicy` (`max_agile_spin_count` cap) and
//! caller-supplied entropy (Fail-Closed without `RandomState`/time DRBG).

use docx4_crypto::{
    decrypt_office_package_with_policy, encrypt_agile_package, encrypt_agile_package_with_policy,
    encrypt_standard_package_with_entropy, parse_agile_encryption_info_with_policy,
    read_cfb_encryption_streams, verify_document_protection_password_with_policy,
    AgileEncryptParams, CryptoError, CryptoPolicy, HashAlgorithm, DEFAULT_MAX_AGILE_SPIN_COUNT,
};

#[test]
fn host_csprng_fails_closed_until_explicitly_seeded() {
    let mut buf = [0u8; 32];
    assert!(matches!(
        docx4_crypto::fill_host_csprng(&mut buf),
        Err(CryptoError::CsprngUnavailable(_))
    ));
    assert!(matches!(
        docx4_crypto::seed_host_csprng(&[0u8; 32]),
        Err(CryptoError::CsprngUnavailable(_))
    ));
    docx4_crypto::seed_host_csprng(&[0x33u8; 32]).unwrap();
    docx4_crypto::fill_host_csprng(&mut buf).unwrap();
    assert!(!buf.iter().all(|&b| b == 0));
}

#[test]
fn caller_entropy_rejects_weak_seeds_and_roundtrips_agile_and_standard() {
    let payload = b"PK\x03\x04minimal-docx-payload-bytes";
    assert!(matches!(
        AgileEncryptParams::from_entropy(1_000, &[0xAB; 16]),
        Err(CryptoError::CsprngUnavailable(_))
    ));
    assert!(matches!(
        AgileEncryptParams::from_entropy(1_000, &[0u8; 32]),
        Err(CryptoError::CsprngUnavailable(_))
    ));
    assert!(matches!(
        encrypt_standard_package_with_entropy(payload, "pw", &[0u8; 32]),
        Err(CryptoError::CsprngUnavailable(_))
    ));

    let entropy = [0x42u8; 32];
    let params = AgileEncryptParams::from_entropy(1_000, &entropy).unwrap();
    assert_ne!(params.key_data_salt, params.pw_salt);
    let enc_agile = encrypt_agile_package(payload, "Secret#1", &params).unwrap();
    let dec_agile =
        decrypt_office_package_with_policy(&enc_agile, "Secret#1", &CryptoPolicy::default())
            .unwrap();
    assert_eq!(dec_agile, payload);

    let enc_std = encrypt_standard_package_with_entropy(payload, "Secret#2", &entropy).unwrap();
    let dec_std =
        decrypt_office_package_with_policy(&enc_std, "Secret#2", &CryptoPolicy::default()).unwrap();
    assert_eq!(dec_std, payload);
}

#[test]
fn agile_spin_count_policy_caps_parse_decrypt_and_encrypt() {
    assert_eq!(DEFAULT_MAX_AGILE_SPIN_COUNT, 10_000_000);
    let host_policy = CryptoPolicy::new().with_max_agile_spin_count(1_000_000);
    assert_eq!(host_policy.max_agile_spin_count, 1_000_000);

    // Parameter creation & encryption enforce the configured ceiling.
    let entropy = [0x7Fu8; 32];
    assert!(matches!(
        AgileEncryptParams::from_entropy_with_policy(1_000_001, &entropy, &host_policy),
        Err(CryptoError::MalformedDescriptor(_))
    ));
    assert!(matches!(
        AgileEncryptParams::from_entropy_with_policy(0, &entropy, &host_policy),
        Err(CryptoError::MalformedDescriptor(_))
    ));

    // Encrypt at spin_count = 2_000, then verify a stricter policy (max = 1_500)
    // rejects parsing, decryption, and re-encryption fail-closed.
    let payload = b"PK\x03\x04policy-test";
    let params = AgileEncryptParams::from_entropy(2_000, &entropy).unwrap();
    let strict_policy = CryptoPolicy::new().with_max_agile_spin_count(1_500);
    assert!(matches!(
        encrypt_agile_package_with_policy(payload, "pw", &params, &strict_policy),
        Err(CryptoError::MalformedDescriptor(_))
    ));

    let enc = encrypt_agile_package(payload, "pw", &params).unwrap();
    let (info, _pkg) = read_cfb_encryption_streams(&enc).unwrap();
    assert!(matches!(
        parse_agile_encryption_info_with_policy(&info, &strict_policy),
        Err(CryptoError::MalformedDescriptor(_))
    ));
    assert!(matches!(
        decrypt_office_package_with_policy(&enc, "pw", &strict_policy),
        Err(CryptoError::MalformedDescriptor(_))
    ));
    // Exact boundary succeeds.
    let exact_policy = CryptoPolicy::new().with_max_agile_spin_count(2_000);
    assert_eq!(
        decrypt_office_package_with_policy(&enc, "pw", &exact_policy).unwrap(),
        payload
    );
}

#[test]
fn document_protection_spin_count_policy_enforces_host_ceiling() {
    let policy = CryptoPolicy::new().with_max_doc_protection_spin_count(1_000_000);
    assert!(matches!(
        verify_document_protection_password_with_policy(
            "pw",
            "AAAAAAAAAAAAAAAAAAAAAA==",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            HashAlgorithm::Sha512,
            1_000_001,
            &policy
        ),
        Err(CryptoError::MalformedDescriptor(_))
    ));
}
