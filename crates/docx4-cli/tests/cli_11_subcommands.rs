// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[test]
fn cli_help_version_and_dpi_flag_in_any_position() {
    let bin = env!("CARGO_BIN_EXE_docx4");

    let help_out = Command::new(bin).arg("--help").output().unwrap();
    assert!(help_out.status.success(), "--help must exit 0");
    let help_txt = String::from_utf8(help_out.stdout).unwrap();
    assert!(
        help_txt.contains("render")
            && help_txt.contains("--dpi")
            && help_txt.contains("explain-query")
    );

    let ver_out = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver_out.status.success(), "--version must exit 0");
    assert!(String::from_utf8(ver_out.stdout).unwrap().contains("docx4"));

    let work = std::env::temp_dir().join("docx4_cli_dpi_test");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    let md_path = work.join("doc.md");
    let docx_path = work.join("doc.docx");
    fs::write(
        &md_path,
        b"# DPI Test\n\nVerifying --dpi in any argument position.\n",
    )
    .unwrap();
    assert!(Command::new(bin)
        .args([
            "convert",
            md_path.to_str().unwrap(),
            docx_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());

    let out_a = work.join("png_trailing_flag");
    let r1 = Command::new(bin)
        .args([
            "render",
            docx_path.to_str().unwrap(),
            out_a.to_str().unwrap(),
            "--dpi",
            "150",
        ])
        .output()
        .unwrap();
    assert!(
        r1.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&r1.stderr)
    );
    assert!(String::from_utf8_lossy(&r1.stdout).contains("150 DPI"));
    assert!(out_a.join("page_001.png").exists());

    let out_b = work.join("png_leading_flag");
    let r2 = Command::new(bin)
        .args([
            "--dpi=96",
            "render",
            docx_path.to_str().unwrap(),
            out_b.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        r2.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&r2.stderr)
    );
    assert!(String::from_utf8_lossy(&r2.stdout).contains("96 DPI"));
    assert!(out_b.join("page_001.png").exists());

    let _ = fs::remove_dir_all(&work);
}

#[test]
fn cli_all_11_subcommands_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_docx4");
    let work = std::env::temp_dir().join("docx4_cli_11_test");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();

    let parity_out = Command::new(bin)
        .args(["--json", "parity"])
        .output()
        .unwrap();
    assert!(parity_out.status.success());
    let parity_str = String::from_utf8(parity_out.stdout).unwrap();
    assert!(parity_str.contains("\"total_catalog_features\":"));
    assert!(parity_str.contains("\"total_commands\":688"));

    let cmds_out = Command::new(bin)
        .args(["commands", "--prefix", "table"])
        .output()
        .unwrap();
    assert!(cmds_out.status.success());
    let cmds_str = String::from_utf8(cmds_out.stdout).unwrap();
    assert!(cmds_str.contains("total_listed=48 prefixes=39"));

    let md_path = work.join("sample.md");
    let docx_path = work.join("sample.docx");
    let odt_path = work.join("sample.odt");
    let pdf_path = work.join("sample.pdf");
    fs::write(
        &md_path,
        b"# CLI Parity Check\n\nPure-Rust **docx4** subcommand suite.\n",
    )
    .unwrap();

    assert!(Command::new(bin)
        .args([
            "convert",
            md_path.to_str().unwrap(),
            docx_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    assert!(Command::new(bin)
        .args([
            "convert",
            docx_path.to_str().unwrap(),
            odt_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    assert!(Command::new(bin)
        .args([
            "pdf",
            odt_path.to_str().unwrap(),
            pdf_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    assert!(fs::read(&pdf_path).unwrap().starts_with(b"%PDF-1.7"));

    let info_out = Command::new(bin)
        .args(["info", docx_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(info_out.status.success());
    assert!(String::from_utf8(info_out.stdout)
        .unwrap()
        .contains("\"blocks\":2"));

    let text_out = Command::new(bin)
        .args(["text", odt_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(text_out.status.success());
    assert!(String::from_utf8(text_out.stdout)
        .unwrap()
        .contains("CLI Parity Check"));

    let insp_out = Command::new(bin)
        .args(["inspect", docx_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(insp_out.status.success());
    assert!(String::from_utf8(insp_out.stdout)
        .unwrap()
        .contains("\"pages\":1"));

    let diff_out = Command::new(bin)
        .args([
            "diff",
            docx_path.to_str().unwrap(),
            docx_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(diff_out.status.success());
    assert!(String::from_utf8(diff_out.stdout)
        .unwrap()
        .contains("\"lossless\":true"));

    let eq_out = Command::new(bin)
        .args([
            "explain-query",
            docx_path.to_str().unwrap(),
            "--text",
            "Parity",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(eq_out.status.success());
    assert!(String::from_utf8(eq_out.stdout)
        .unwrap()
        .contains("\"access_path\""));

    let bench_out = Command::new(bin)
        .args([
            "bench",
            docx_path.to_str().unwrap(),
            "--iterations",
            "2",
            "--dpi",
            "72",
        ])
        .output()
        .unwrap();
    assert!(bench_out.status.success());
    assert!(String::from_utf8(bench_out.stdout)
        .unwrap()
        .contains("layout_avg_us="));

    let png_dir = work.join("pngs");
    assert!(Command::new(bin)
        .args([
            "render",
            docx_path.to_str().unwrap(),
            png_dir.to_str().unwrap(),
            "--dpi",
            "96",
            "--threads",
            "4"
        ])
        .status()
        .unwrap()
        .success());
    assert!(png_dir.join("page_001.png").exists());

    let script_path = work.join("batch.json");
    let run_out_path = work.join("scripted.docx");
    fs::write(
        &script_path,
        b"[{\"command\":\"text.insert\",\"args\":{\"text\":\"Automated Script Run\"}},{\"command\":\"format.bold\"}]",
    )
    .unwrap();
    assert!(Command::new(bin)
        .args([
            "run",
            "--out",
            run_out_path.to_str().unwrap(),
            script_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());
    assert!(run_out_path.exists());

    let val_out = Command::new(bin)
        .args([
            "validate",
            docx_path.to_str().unwrap(),
            "--strict",
            "--sarif",
        ])
        .output()
        .unwrap();
    assert!(val_out.status.success());
    let sarif = String::from_utf8(val_out.stdout).unwrap();
    assert!(
        sarif.contains("2.1.0") && sarif.contains("runs"),
        "sarif={}",
        sarif
    );

    let sample_doc = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/corpus/apache_poi_doc/sample.doc");
    if sample_doc.is_file() {
        let converted_doc = work.join("from_bin.docx");
        let cdoc = Command::new(bin)
            .args([
                "convert-doc",
                sample_doc.to_str().unwrap(),
                converted_doc.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            cdoc.status.success(),
            "convert-doc stderr={}",
            String::from_utf8_lossy(&cdoc.stderr)
        );
        assert!(converted_doc.exists());
    }

    let mut mcp_child = Command::new(bin)
        .args([
            "mcp",
            "--headless",
            "--automation-read-root",
            work.to_str().unwrap(),
            "--automation-write-root",
            work.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = mcp_child.stdin.as_mut().unwrap();
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\",\"params\":{}}\n")
            .unwrap();
    }
    let mcp_res = mcp_child.wait_with_output().unwrap();
    assert!(mcp_res.status.success());
    assert!(String::from_utf8(mcp_res.stdout)
        .unwrap()
        .contains("agent_folders"));

    let _ = fs::remove_dir_all(&work);
}

#[test]
fn cli_init_sample_export_svg_render_diff_pdf_determinism_and_bench_json() {
    let bin = env!("CARGO_BIN_EXE_docx4");
    let work = std::env::temp_dir().join("docx4_cli_parity_gate_test");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();

    let sample_path = work.join("sample.docx");
    let rt_path = work.join("sample_rt.docx");
    let png_a = work.join("png_a");
    let png_b = work.join("png_b");
    let svg_dir = work.join("svgs");
    let diff_png = work.join("diff.png");
    let pdf1 = work.join("out1.pdf");
    let pdf2 = work.join("out2.pdf");

    // 1. init-sample -o <out.docx>
    let init_out = Command::new(bin)
        .args(["init-sample", "-o", sample_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "init-sample failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(sample_path.exists());

    // 2. strict validate
    let val_out = Command::new(bin)
        .args(["validate", sample_path.to_str().unwrap(), "--strict"])
        .output()
        .unwrap();
    assert!(
        val_out.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&val_out.stdout)
    );

    // 3. convert roundtrip
    assert!(Command::new(bin)
        .args([
            "convert",
            sample_path.to_str().unwrap(),
            rt_path.to_str().unwrap()
        ])
        .status()
        .unwrap()
        .success());

    // 4. render both to PNG
    for (inp, outd) in [(&sample_path, &png_a), (&rt_path, &png_b)] {
        let r = Command::new(bin)
            .args([
                "render",
                inp.to_str().unwrap(),
                outd.to_str().unwrap(),
                "--dpi",
                "96",
            ])
            .output()
            .unwrap();
        assert!(
            r.status.success(),
            "render failed: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    assert!(png_a.join("page_001.png").exists());
    assert!(png_b.join("page_001.png").exists());

    // 5. render-diff passes within 2.0% threshold & emits JSON + diff PNG
    let rd_pass = Command::new(bin)
        .args([
            "render-diff",
            png_a.join("page_001.png").to_str().unwrap(),
            png_b.join("page_001.png").to_str().unwrap(),
            "--threshold",
            "2.0",
            "--diff-out",
            diff_png.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        rd_pass.status.success(),
        "render-diff pass failed: stdout={} stderr={}",
        String::from_utf8_lossy(&rd_pass.stdout),
        String::from_utf8_lossy(&rd_pass.stderr)
    );
    let rd_json = String::from_utf8(rd_pass.stdout).unwrap();
    assert!(
        rd_json.contains("\"mismatch_percent\":")
            && rd_json.contains("\"mae\":")
            && rd_json.contains("\"rmse\":")
            && rd_json.contains("\"psnr\":")
            && rd_json.contains("\"ssim_approx\":")
            && rd_json.contains("\"passed\":true"),
        "unexpected render-diff json: {}",
        rd_json
    );
    assert!(diff_png.exists());

    // 6. render-diff exits with code 2 when threshold exceeded
    let mut black = docx4::RgbaPixmap::new_solid(16, 16, [0, 0, 0, 255]);
    let white = docx4::RgbaPixmap::new_solid(16, 16, [255, 255, 255, 255]);
    black.fill_rect(0, 0, 16, 16, [0, 0, 0, 255]);
    let p_blk = work.join("blk.png");
    let p_wht = work.join("wht.png");
    fs::write(&p_blk, black.encode_png().unwrap()).unwrap();
    fs::write(&p_wht, white.encode_png().unwrap()).unwrap();
    let rd_fail = Command::new(bin)
        .args([
            "render-diff",
            p_blk.to_str().unwrap(),
            p_wht.to_str().unwrap(),
            "--threshold",
            "2.0",
        ])
        .output()
        .unwrap();
    assert_eq!(rd_fail.status.code(), Some(2));
    assert!(String::from_utf8(rd_fail.stdout)
        .unwrap()
        .contains("\"passed\":false"));

    // 7. export-svg
    let svg_out = Command::new(bin)
        .args([
            "export-svg",
            sample_path.to_str().unwrap(),
            svg_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        svg_out.status.success(),
        "export-svg failed: {}",
        String::from_utf8_lossy(&svg_out.stderr)
    );
    let svg_p1 = fs::read_to_string(svg_dir.join("page_001.svg")).unwrap();
    assert!(svg_p1.contains("<svg ") && svg_p1.contains("</svg>"));

    // 8. byte-reproducible PDF export
    for out_pdf in [&pdf1, &pdf2] {
        assert!(Command::new(bin)
            .args([
                "pdf",
                sample_path.to_str().unwrap(),
                out_pdf.to_str().unwrap()
            ])
            .status()
            .unwrap()
            .success());
    }
    assert_eq!(
        fs::read(&pdf1).unwrap(),
        fs::read(&pdf2).unwrap(),
        "PDF export must be byte-reproducible"
    );

    // 9. bench --json
    let bench_out = Command::new(bin)
        .args([
            "bench",
            sample_path.to_str().unwrap(),
            "--iterations",
            "2",
            "--dpi",
            "72",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(bench_out.status.success());
    let bench_json = String::from_utf8(bench_out.stdout).unwrap();
    assert!(
        bench_json.contains("\"open_us\":")
            && bench_json.contains("\"layout_avg_us\":")
            && bench_json.contains("\"query_us\":")
            && bench_json.contains("\"render_p1_us\":"),
        "unexpected bench json: {}",
        bench_json
    );

    let _ = fs::remove_dir_all(&work);
}
