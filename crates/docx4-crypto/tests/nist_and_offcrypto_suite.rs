// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_crypto::{
    aes_gcm_decrypt, aes_gcm_encrypt, decrypt_agile_streams, decrypt_office_package,
    decrypt_standard_streams, encrypt_agile_package, encrypt_office_package_agile_default,
    encrypt_standard_package_random, parse_agile_encryption_info, read_cfb_encryption_streams,
    sha1_digest, sha256_digest, sha384_digest, sha512_digest, AesCipher, AgileEncryptParams,
    CryptoError,
};
use docx4_docbin::cfb::build_cfb_v3_container;

fn hex_to_vec(h: &str) -> Vec<u8> {
    let clean: Vec<u8> = h.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    clean
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn nist_fips_197_aes_128_192_256_and_aes_gcm_known_answer_tests() {
    let pt: [u8; 16] = hex_to_vec("00112233445566778899aabbccddeeff")
        .try_into()
        .unwrap();

    let k128 = hex_to_vec("000102030405060708090a0b0c0d0e0f");
    let c128 = AesCipher::new(&k128).unwrap();
    let ct128 = c128.encrypt_block(&pt);
    assert_eq!(
        ct128.to_vec(),
        hex_to_vec("69c4e0d86a7b0430d8cdb78070b4c55a")
    );
    assert_eq!(c128.decrypt_block(&ct128), pt);

    let k192 = hex_to_vec("000102030405060708090a0b0c0d0e0f1011121314151617");
    let c192 = AesCipher::new(&k192).unwrap();
    let ct192 = c192.encrypt_block(&pt);
    assert_eq!(
        ct192.to_vec(),
        hex_to_vec("dda97ca4864cdfe06eaf70a0ec0d7191")
    );
    assert_eq!(c192.decrypt_block(&ct192), pt);

    let k256 = hex_to_vec("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
    let c256 = AesCipher::new(&k256).unwrap();
    let ct256 = c256.encrypt_block(&pt);
    assert_eq!(
        ct256.to_vec(),
        hex_to_vec("8ea2b7ca516745bfeafc49904b496089")
    );
    assert_eq!(c256.decrypt_block(&ct256), pt);

    let gcm_key: [u8; 32] = k256.try_into().unwrap();
    let nonce = [0xA5u8; 12];
    let aad = b"docx4-authenticated-header";
    let msg = b"Confidential Word OOXML Payload";
    let (gcm_ct, tag) = aes_gcm_encrypt(&gcm_key, &nonce, aad, msg).unwrap();
    assert_eq!(
        aes_gcm_decrypt(&gcm_key, &nonce, aad, &gcm_ct, &tag).unwrap(),
        msg
    );
    let mut bad_tag = tag;
    bad_tag[0] ^= 0x80;
    assert_eq!(
        aes_gcm_decrypt(&gcm_key, &nonce, aad, &gcm_ct, &bad_tag),
        Err(CryptoError::IntegrityCheckFailed)
    );
}

#[test]
fn nist_fips_180_4_sha1_sha256_sha384_sha512_known_answer_tests() {
    assert_eq!(
        sha1_digest(b"abc").to_vec(),
        hex_to_vec("a9993e364706816aba3e25717850c26c9cd0d89d")
    );
    assert_eq!(
        sha256_digest(b"abc").to_vec(),
        hex_to_vec("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    assert_eq!(
        sha384_digest(b"abc").to_vec(),
        hex_to_vec("cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7")
    );
    assert_eq!(
        sha512_digest(b"abc").to_vec(),
        hex_to_vec("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f")
    );
}

#[test]
fn csprng_produces_unique_salts_and_ciphertexts_for_agile_and_standard_encryption() {
    let payload: Vec<u8> = (0..9_000usize)
        .map(|i| ((i * 37 + 13) & 0xFF) as u8)
        .collect();

    let p1 = AgileEncryptParams::generate_random_with_spins(1_200).unwrap();
    let p2 = AgileEncryptParams::generate_random_with_spins(1_200).unwrap();
    assert_ne!(p1.key_data_salt, p2.key_data_salt);
    assert_ne!(p1.pw_salt, p2.pw_salt);
    assert_ne!(p1.secret_key, p2.secret_key);

    let enc1 = encrypt_agile_package(&payload, "CorrectHorse#1", &p1).unwrap();
    let enc2 = encrypt_agile_package(&payload, "CorrectHorse#1", &p2).unwrap();
    assert_ne!(enc1, enc2);
    assert_eq!(
        decrypt_office_package(&enc1, "CorrectHorse#1").unwrap(),
        payload
    );
    assert_eq!(
        decrypt_office_package(&enc2, "CorrectHorse#1").unwrap(),
        payload
    );
    assert_eq!(
        decrypt_office_package(&enc1, "WrongPassword"),
        Err(CryptoError::InvalidPassword)
    );

    let std1 = encrypt_standard_package_random(&payload, "StdSecret!9").unwrap();
    let std2 = encrypt_standard_package_random(&payload, "StdSecret!9").unwrap();
    assert_ne!(std1, std2);
    assert_eq!(
        decrypt_office_package(&std1, "StdSecret!9").unwrap(),
        payload
    );
    assert_eq!(
        decrypt_office_package(&std1, "WrongStd"),
        Err(CryptoError::InvalidPassword)
    );

    let def_enc = encrypt_office_package_agile_default(b"default-agile-csprng", "pw").unwrap();
    assert_eq!(
        decrypt_office_package(&def_enc, "pw").unwrap(),
        b"default-agile-csprng"
    );
}

#[test]
fn blocks_standard_vh_size_zero_bypass_missing_data_integrity_and_malicious_block_size_or_key_bits()
{
    let std_ole = encrypt_standard_package_random(b"TopSecretDocxPayload", "RealPass123").unwrap();
    let (mut std_info, std_pkg) = read_cfb_encryption_streams(&std_ole).unwrap();
    let hdr_size =
        u32::from_le_bytes([std_info[8], std_info[9], std_info[10], std_info[11]]) as usize;
    let vh_size_off = 12 + hdr_size + 36;
    assert_eq!(
        u32::from_le_bytes([
            std_info[vh_size_off],
            std_info[vh_size_off + 1],
            std_info[vh_size_off + 2],
            std_info[vh_size_off + 3],
        ]),
        20
    );
    std_info[vh_size_off..vh_size_off + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        decrypt_standard_streams(&std_info, &std_pkg, "AttackerEmptyBypass"),
        Err(CryptoError::MalformedDescriptor(_))
    ));

    let params = AgileEncryptParams::generate_random_with_spins(500).unwrap();
    let agile_ole = encrypt_agile_package(b"AgileProtectedPayload", "AgileKey!7", &params).unwrap();
    let (agile_info, mut agile_pkg) = read_cfb_encryption_streams(&agile_ole).unwrap();

    agile_pkg[12] ^= 0xFF;
    assert_eq!(
        decrypt_agile_streams(&agile_info, &agile_pkg, "AgileKey!7"),
        Err(CryptoError::IntegrityCheckFailed)
    );

    let xml_str = std::str::from_utf8(&agile_info[8..]).unwrap();
    let di_start = xml_str.find("<dataIntegrity ").unwrap();
    let di_end = xml_str[di_start..].find("/>").unwrap() + di_start + 2;
    let stripped_xml = format!("{}{}", &xml_str[..di_start], &xml_str[di_end..]);
    let mut stripped_info = agile_info[..8].to_vec();
    stripped_info.extend_from_slice(stripped_xml.as_bytes());
    let (_, clean_pkg) = read_cfb_encryption_streams(&agile_ole).unwrap();
    assert_eq!(
        decrypt_agile_streams(&stripped_info, &clean_pkg, "AgileKey!7"),
        Err(CryptoError::IntegrityCheckFailed)
    );

    for bad_xml in [
        xml_str.replace("blockSize=\"16\"", "blockSize=\"0\""),
        xml_str.replace("keyBits=\"256\"", "keyBits=\"2147483640\""),
        xml_str.replace("cipherAlgorithm=\"AES\"", "cipherAlgorithm=\"RC4\""),
        xml_str.replace(
            "cipherChaining=\"ChainingModeCBC\"",
            "cipherChaining=\"ChainingModeECB\"",
        ),
    ] {
        let mut bad_info = agile_info[..8].to_vec();
        bad_info.extend_from_slice(bad_xml.as_bytes());
        let forged_cfb = build_cfb_v3_container(&[
            ("EncryptionInfo", &bad_info),
            ("EncryptedPackage", &clean_pkg),
        ]);
        assert!(parse_agile_encryption_info(&bad_info).is_err());
        assert!(decrypt_office_package(&forged_cfb, "AgileKey!7").is_err());
    }
}
