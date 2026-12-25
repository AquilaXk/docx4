// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use docx4_docbin::cfb::CfbError;
use docx4_docbin::doc_inspector::{compute_doc_statistics, extract_tables_as_grids};
use docx4_docbin::fib::FibError;
use docx4_docbin::{open_doc_bytes, open_encrypted_doc_bytes, DocBinError};
use std::path::PathBuf;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("workspace root")
        .join("tests/corpus/apache_poi_doc")
}

fn read_fixture(name: &str) -> Vec<u8> {
    std::fs::read(corpus_dir().join(name)).expect("read corpus fixture")
}

#[test]
fn corpus_all_173_fixtures_parse_or_fail_closed_zero_panics() {
    let dir = corpus_dir();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("corpus dir")
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 173);

    let mut parsed_ok = 0usize;
    let mut converted_docx_ok = 0usize;
    let mut non_empty_text = 0usize;
    let mut encrypted = 0usize;
    let mut malformed_cfb = 0usize;
    let mut malformed_fib = 0usize;
    let mut malformed_pt = 0usize;
    let mut bridge_err = 0usize;
    let mut panics = 0usize;

    for p in &paths {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let raw = std::fs::read(p).expect("read fixture");
        let open_res = std::panic::catch_unwind(|| open_doc_bytes(&raw));
        match open_res {
            Err(_) => {
                panics += 1;
                eprintln!("PANIC_OPEN: {}", name);
            }
            Ok(Ok(doc)) => {
                parsed_ok += 1;
                if !doc.all_stories_plain_text().trim().is_empty() {
                    non_empty_text += 1;
                }
                match std::panic::catch_unwind(|| doc.to_word_document()) {
                    Err(_) => {
                        panics += 1;
                        eprintln!("PANIC_BRIDGE: {}", name);
                    }
                    Ok(Ok(_)) => converted_docx_ok += 1,
                    Ok(Err(e)) => {
                        bridge_err += 1;
                        eprintln!("BRIDGE_ERR: {} -> {:?}", name, e);
                    }
                }
            }
            Ok(Err(DocBinError::EncryptedPasswordRequired)) => encrypted += 1,
            Ok(Err(DocBinError::Cfb(_))) => malformed_cfb += 1,
            Ok(Err(DocBinError::Fib(_))) => malformed_fib += 1,
            Ok(Err(DocBinError::PieceTable(e))) => {
                malformed_pt += 1;
                eprintln!("MALFORMED_PT: {} -> {}", name, e);
            }
            Ok(Err(e)) => eprintln!("OTHER_ERR: {} -> {:?}", name, e),
        }
    }

    eprintln!(
        "CORPUS_169: parsed_ok={} converted_docx_ok={} non_empty_text={} encrypted={} cfb_err={} fib_err={} pt_err={} bridge_err={} panics={}",
        parsed_ok,
        converted_docx_ok,
        non_empty_text,
        encrypted,
        malformed_cfb,
        malformed_fib,
        malformed_pt,
        bridge_err,
        panics
    );

    assert_eq!(panics, 0, "ZERO panics allowed across all 173 fixtures");
    assert_eq!(bridge_err, 0, "ZERO bridge conversion failures allowed");
    assert_eq!(parsed_ok, converted_docx_ok);
    assert_eq!(
        parsed_ok + encrypted + malformed_cfb + malformed_fib + malformed_pt,
        173
    );
    assert!(
        parsed_ok >= 158,
        "expected >= 158 valid .doc fixtures parsed, got {}",
        parsed_ok
    );
    assert!(
        non_empty_text >= 145,
        "expected >= 145 fixtures with extracted text, got {}",
        non_empty_text
    );
    assert_eq!(encrypted, 3);
    assert!(
        malformed_pt <= 1,
        "at most 1 malformed fuzzer piece table expected, got {}",
        malformed_pt
    );
}

#[test]
fn corpus_encrypted_fixtures_fail_closed_and_decrypt_live() {
    for fname in [
        "PasswordProtected.doc",
        "password_tika_binaryrc4.doc",
        "password_password_cryptoapi.doc",
    ] {
        let raw = read_fixture(fname);
        assert!(matches!(
            open_doc_bytes(&raw),
            Err(DocBinError::EncryptedPasswordRequired)
        ));
        assert!(matches!(
            open_encrypted_doc_bytes(&raw, "definitely-wrong-password"),
            Err(DocBinError::InvalidPasswordVerifier)
        ));
    }

    let tika = read_fixture("password_tika_binaryrc4.doc");
    let dec_tika = open_encrypted_doc_bytes(&tika, "tika").expect("decrypt Binary RC4 fixture");
    assert!(!dec_tika.plain_text().trim().is_empty());
    assert!(dec_tika.to_word_document().is_ok());

    let capi = read_fixture("password_password_cryptoapi.doc");
    let dec_capi =
        open_encrypted_doc_bytes(&capi, "password").expect("decrypt CryptoAPI RC4 fixture");
    assert!(!dec_capi.plain_text().trim().is_empty());
    assert!(dec_capi.to_word_document().is_ok());
}

#[test]
fn corpus_embedded_ole_fixtures_resolve_root_table_stream() {
    for fname in [
        "53379.doc",
        "Bug50936_3.doc",
        "Bug61268.doc",
        "multimedia.doc",
        "word_with_embeded.doc",
    ] {
        let raw = read_fixture(fname);
        let doc = open_doc_bytes(&raw).expect("root 1Table stream should parse cleanly");
        assert!(
            !doc.all_stories_plain_text().trim().is_empty(),
            "{} should extract real text",
            fname
        );
        assert!(doc.to_word_document().is_ok());
    }
}

#[test]
fn corpus_hyperlink_internal_anchor_and_pictures_and_tables() {
    let bug51686 = open_doc_bytes(&read_fixture("Bug51686.doc")).unwrap();
    assert!(bug51686.to_word_document().is_ok());

    let pics = open_doc_bytes(&read_fixture("testPictures.doc")).unwrap();
    assert!(!pics.plain_text().trim().is_empty());
    assert!(
        !pics.blips.is_empty(),
        "testPictures.doc must extract real BLIPs"
    );
    assert!(pics.to_word_document().is_ok());

    let art = open_doc_bytes(&read_fixture("WithArtShapes.doc")).unwrap();
    assert!(!art.shapes.is_empty() || !art.blips.is_empty());
    assert!(art.to_word_document().is_ok());

    let bug45473 = open_doc_bytes(&read_fixture("Bug45473.doc")).unwrap();
    assert!(!bug45473.plain_text().trim().is_empty());

    let test2 = open_doc_bytes(&read_fixture("test2.doc")).unwrap();
    assert!(!test2.plain_text().trim().is_empty());

    let force = open_doc_bytes(&read_fixture("20-Force-on-a-current-S00.doc")).unwrap();
    let stats = compute_doc_statistics(&force);
    assert!(stats.word_count > 50);
    assert!(!force.fonts.is_empty());
    assert!(!force.styles.is_empty());
    let _grids = extract_tables_as_grids(&force);
}

#[test]
fn corpus_word95_word2_non_word_and_clusterfuzz_fail_closed() {
    let w95 = open_doc_bytes(&read_fixture("Bug51944.doc"))
        .expect("[MS-DOC] legacy 6/95 0xA699 should parse");
    assert!(w95.fib.is_word6_or_95());
    assert!(w95.to_word_document().is_ok());

    assert!(matches!(
        open_doc_bytes(&read_fixture("word2.doc")),
        Err(DocBinError::Cfb(CfbError::InvalidMagic))
    ));
    assert!(matches!(
        open_doc_bytes(&read_fixture("TestRobert_Flaherty.doc")),
        Err(DocBinError::Cfb(CfbError::StreamNotFound(_)))
    ));
    assert!(matches!(
        open_doc_bytes(&read_fixture(
            "clusterfuzz-testcase-minimized-POIHWPFFuzzer-5074346559012864.doc"
        )),
        Err(DocBinError::Fib(FibError::UnsupportedIdent(_)))
    ));
}
