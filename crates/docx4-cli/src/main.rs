// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, BufReader};
use std::net::TcpListener;
use std::path::Path;
use std::process;
use std::time::Instant;

use docx4::{
    CostModel, DocumentQuery, Docx, MarkupViewMode, PdfExportOptions, TrueTypeFontRegistry,
    WordConformanceTier,
};
use docx4_engine::{
    command_counts_by_prefix, compute_parity_summary, CmdVal, EngineWorkspace, COMMAND_SPECS_688,
};
use docx4_formats::{
    convert_document_bytes, import_to_docx_bytes, sniff_document_format, DocumentFormat,
};
use docx4_mcp::{parse_json_str, ControlKeyAuth, DualRootConfinement, JsonVal, McpServer};
use docx4_render::{compare_png_bytes, render_page_to_svg, render_pages_parallel};
use docx4_validate::{
    auto_repair_docx_bytes, compare_packages_canonical_delta, compare_roundtrip_docx,
    validate_docx_with_profile, ValidationProfile,
};
use docx4_zotero::{serve_zotero_once_on_listener, ZoteroIntegrationBridge, ZOTERO_DEFAULT_PORT};

pub const CLI_SUBCOMMANDS_11: [&str; 11] = [
    "convert", "info", "text", "inspect", "render", "run", "commands", "parity", "validate", "mcp",
    "zotero",
];

pub const CLI_ALL_SUBCOMMANDS: [&str; 19] = [
    "init-sample",
    "convert",
    "convert-doc",
    "pdf",
    "info",
    "text",
    "inspect",
    "render",
    "export-svg",
    "render-diff",
    "diff",
    "explain-query",
    "bench",
    "run",
    "commands",
    "parity",
    "validate",
    "mcp",
    "zotero",
];

const VALUED_FLAGS: [&str; 22] = [
    "--password",
    "--out-password",
    "--threads",
    "--dpi",
    "--in",
    "--out",
    "-o",
    "--out-dir",
    "--prefix",
    "--repair",
    "--automation-read-root",
    "--automation-write-root",
    "--tcp",
    "--control-key",
    "--port",
    "--query",
    "--selector",
    "--text",
    "--iterations",
    "--format",
    "--threshold",
    "--diff-out",
];

fn print_usage(to_stdout: bool) {
    let usage = "docx4 v0.7.0 pure-Rust ECMA-376 (.docx / .doc) Core Engine CLI\n\
         Usage:\n\
           docx4 init-sample   -o <out.docx>\n\
           docx4 validate      <input> [--strict] [--json] [--sarif] [--repair <out.docx>]\n\
           docx4 inspect       <input> [--password <pw>] [--json]\n\
           docx4 render        <input> <out_dir> [--dpi <n>] [dpi] [--threads <n>] [--password <pw>]\n\
           docx4 export-svg    <input> <out_dir> [--password <pw>]\n\
           docx4 render-diff   <a.png> <b.png> [--threshold <pct>] [--diff-out <out.png>]\n\
           docx4 pdf           <input> <output.pdf> [--password <pw>]\n\
           docx4 diff          <left.docx> <right.docx> [--json]\n\
           docx4 convert-doc   <input.doc> <output.docx|.pdf|.txt> [--password <pw>]\n\
           docx4 explain-query <input.docx> [--text <tokens>] [--tables] [--images] [--charts] [--json]\n\
           docx4 bench         <input.docx> [--iterations <n>] [--dpi <n>] [--json]\n\
           docx4 convert       <input> <output> [--password <pw>] [--out-password <pw>]\n\
           docx4 info          <input> [--password <pw>] [--json]\n\
           docx4 text          <input> [--password <pw>]\n\
           docx4 run           <script.json> [--in <input>] [--out <output>]\n\
           docx4 commands      [--prefix <pfx>] [--json]\n\
           docx4 parity        [--json]\n\
           docx4 mcp           [--headless] [--automation-read-root <dir>] [--automation-write-root <dir>] [--tcp <addr>] [--control-key <key>]\n\
           docx4 zotero        [--port <port>] [--once]";
    if to_stdout {
        println!("{}", usage);
    } else {
        eprintln!("{}", usage);
    }
}

fn flag_val(args: &[String], flag: &str) -> Option<String> {
    let prefix_eq = format!("{}=", flag);
    let mut i = 1usize;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(rest) = args[i].strip_prefix(&prefix_eq) {
            return Some(rest.to_string());
        }
        i += 1;
    }
    None
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().skip(1).any(|a| a == flag)
}

fn extract_subcommand_and_positionals(args: &[String]) -> Option<(String, Vec<String>)> {
    let mut all_pos = Vec::new();
    let mut i = 1usize;
    while i < args.len() {
        let a = args[i].as_str();
        if VALUED_FLAGS.contains(&a) {
            i += 2;
            continue;
        }
        if a.starts_with("--") || a == "-h" || a == "-V" {
            i += 1;
            continue;
        }
        all_pos.push(args[i].clone());
        i += 1;
    }
    if all_pos.is_empty() {
        None
    } else {
        let cmd = all_pos.remove(0);
        Some((cmd, all_pos))
    }
}

fn die_err(msg: impl std::fmt::Display) -> ! {
    eprintln!("{}", msg);
    process::exit(1);
}

fn cmd_init_sample(args: &[String], pos: &[String]) {
    let out_path = flag_val(args, "-o")
        .or_else(|| flag_val(args, "--out"))
        .or_else(|| pos.first().cloned())
        .unwrap_or_else(|| {
            print_usage(false);
            process::exit(2);
        });
    let mut sample =
        Docx::create_sample().unwrap_or_else(|e| die_err(format!("create_sample failed: {}", e)));
    let bytes = sample
        .save_bytes()
        .unwrap_or_else(|e| die_err(format!("save sample failed: {}", e)));
    if let Some(parent) = Path::new(&out_path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .unwrap_or_else(|e| die_err(format!("mkdir {} failed: {}", parent.display(), e)));
        }
    }
    fs::write(&out_path, &bytes)
        .unwrap_or_else(|e| die_err(format!("write {} failed: {}", out_path, e)));
    println!("created sample {} ({} bytes)", out_path, bytes.len());
}

fn cmd_export_svg(args: &[String], pos: &[String]) {
    if pos.is_empty() {
        print_usage(false);
        process::exit(2);
    }
    let in_path = &pos[0];
    let out_dir_str = flag_val(args, "-o")
        .or_else(|| flag_val(args, "--out-dir"))
        .or_else(|| flag_val(args, "--out"))
        .or_else(|| pos.get(1).cloned())
        .unwrap_or_else(|| {
            print_usage(false);
            process::exit(2);
        });
    let out_dir = Path::new(&out_dir_str);
    fs::create_dir_all(out_dir).unwrap_or_else(|e| die_err(format!("mkdir failed: {}", e)));
    let raw =
        fs::read(in_path).unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
    let pw = flag_val(args, "--password");
    let docx_bytes =
        import_to_docx_bytes(&raw, DocumentFormat::from_extension(in_path), pw.as_deref())
            .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
    let docx = Docx::open_reader_lenient(&docx_bytes)
        .unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
    let laid = docx
        .layout(&fonts, MarkupViewMode::AllMarkup)
        .unwrap_or_else(|e| die_err(format!("layout failed: {}", e)));
    for (i, page) in laid.pages.iter().enumerate() {
        let svg = render_page_to_svg(page);
        let target = out_dir.join(format!("page_{:03}.svg", i + 1));
        fs::write(&target, svg)
            .unwrap_or_else(|e| die_err(format!("write {} failed: {}", target.display(), e)));
    }
    println!(
        "exported {} SVG page(s) into {}",
        laid.pages.len(),
        out_dir.display()
    );
}

fn cmd_render_diff(args: &[String], pos: &[String]) {
    if pos.len() < 2 {
        print_usage(false);
        process::exit(2);
    }
    let left_path = &pos[0];
    let right_path = &pos[1];
    let threshold: f64 = flag_val(args, "--threshold")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(2.0);
    let diff_out = flag_val(args, "--diff-out");
    let left_raw = fs::read(left_path)
        .unwrap_or_else(|e| die_err(format!("read {} failed: {}", left_path, e)));
    let right_raw = fs::read(right_path)
        .unwrap_or_else(|e| die_err(format!("read {} failed: {}", right_path, e)));
    let (metrics, diff_png) =
        compare_png_bytes(&left_raw, &right_raw, threshold, diff_out.is_some())
            .unwrap_or_else(|e| die_err(format!("render-diff failed: {}", e)));
    if let (Some(out_p), Some(png_bytes)) = (diff_out, diff_png) {
        if let Some(parent) = Path::new(&out_p).parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).unwrap_or_else(|e| {
                    die_err(format!("mkdir {} failed: {}", parent.display(), e))
                });
            }
        }
        fs::write(&out_p, png_bytes)
            .unwrap_or_else(|e| die_err(format!("write {} failed: {}", out_p, e)));
    }
    println!("{}", metrics.to_json());
    if !metrics.passed {
        process::exit(2);
    }
}

fn cmd_bench(args: &[String], pos: &[String]) {
    if pos.is_empty() {
        print_usage(false);
        process::exit(2);
    }
    let in_path = &pos[0];
    let iters: usize = flag_val(args, "--iterations")
        .and_then(|s| s.parse().ok())
        .unwrap_or(5)
        .max(1);
    let dpi: u32 = flag_val(args, "--dpi")
        .and_then(|s| s.parse().ok())
        .unwrap_or(150);
    let raw =
        fs::read(in_path).unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
    let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();

    let t_open = Instant::now();
    let mut docx =
        Docx::open_reader_lenient(&raw).unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
    let open_us = t_open.elapsed().as_micros();

    let t_layout = Instant::now();
    let mut pages = 0usize;
    let mut laid_opt = None;
    for _ in 0..iters {
        let laid = docx
            .layout(&fonts, MarkupViewMode::AllMarkup)
            .unwrap_or_else(|e| die_err(format!("layout failed: {}", e)));
        pages = laid.pages.len();
        laid_opt = Some(laid);
    }
    let layout_us = t_layout.elapsed().as_micros() / (iters as u128);

    let t_idx = Instant::now();
    docx.build_secondary_index();
    let qres = docx.execute_query(&DocumentQuery::new().with_tables());
    let query_us = t_idx.elapsed().as_micros();

    let render_us = if let Some(laid) = laid_opt {
        let t_r = Instant::now();
        let _pix = render_pages_parallel(&laid.pages[..1.min(laid.pages.len())], dpi, &fonts, 4);
        t_r.elapsed().as_micros()
    } else {
        0
    };

    if has_flag(args, "--json") {
        let mut o = JsonVal::obj();
        o.insert("file", JsonVal::Str(in_path.clone()));
        o.insert("bytes", JsonVal::Num(raw.len() as f64));
        o.insert("pages", JsonVal::Num(pages as f64));
        o.insert("dpi", JsonVal::Num(dpi as f64));
        o.insert("iterations", JsonVal::Num(iters as f64));
        o.insert("open_us", JsonVal::Num(open_us as f64));
        o.insert("layout_avg_us", JsonVal::Num(layout_us as f64));
        o.insert("query_us", JsonVal::Num(query_us as f64));
        o.insert("table_hits", JsonVal::Num(qres.hits.len() as f64));
        o.insert("render_p1_us", JsonVal::Num(render_us as f64));
        println!("{}", o.to_json_string());
    } else {
        println!(
            "bench file={} bytes={} pages={} dpi={} iters={} open_us={} layout_avg_us={} query_us={} table_hits={} render_p1_us={}",
            in_path,
            raw.len(),
            pages,
            dpi,
            iters,
            open_us,
            layout_us,
            query_us,
            qres.hits.len(),
            render_us
        );
    }
}

fn cmd_parity(args: &[String]) {
    let sum = compute_parity_summary();
    if has_flag(args, "--json") {
        println!(
            "{{\"total_catalog_features\":{},\"applicable_headless_features\":{},\"implemented_headless_features\":{},\"not_applicable_os_window\":{},\"headless_coverage_percent\":{:.1},\"total_commands\":{}}}",
            sum.total_catalog_features,
            sum.applicable_headless_features,
            sum.implemented_headless_features,
            sum.not_applicable_os_window,
            sum.headless_coverage_percent,
            COMMAND_SPECS_688.len()
        );
    } else {
        println!(
            "catalog={} applicable_headless={} implemented={} os_window_na={} coverage={:.1}% commands={}",
            sum.total_catalog_features,
            sum.applicable_headless_features,
            sum.implemented_headless_features,
            sum.not_applicable_os_window,
            sum.headless_coverage_percent,
            COMMAND_SPECS_688.len()
        );
    }
}

fn cmd_commands(args: &[String]) {
    let pfx_filter = flag_val(args, "--prefix");
    if has_flag(args, "--json") {
        let mut items = Vec::new();
        for spec in &COMMAND_SPECS_688 {
            if let Some(pf) = &pfx_filter {
                if spec.prefix != pf {
                    continue;
                }
            }
            let mut o = JsonVal::obj();
            o.insert("id", JsonVal::Str(spec.id.to_string()));
            o.insert("prefix", JsonVal::Str(spec.prefix.to_string()));
            o.insert("tab", JsonVal::Str(spec.ribbon_tab.to_string()));
            items.push(o);
        }
        println!("{}", JsonVal::Arr(items).to_json_string());
    } else {
        let counts = command_counts_by_prefix();
        let mut shown = 0usize;
        for spec in &COMMAND_SPECS_688 {
            if let Some(pf) = &pfx_filter {
                if spec.prefix != pf {
                    continue;
                }
            }
            println!(
                "{}\t{}\tmutates={}",
                spec.id, spec.ribbon_tab, spec.mutates_document
            );
            shown += 1;
        }
        println!("total_listed={} prefixes={}", shown, counts.len());
    }
}

fn cmd_convert_or_pdf(cmd: &str, args: &[String], pos: &[String]) {
    if pos.len() < 2 {
        print_usage(false);
        process::exit(2);
    }
    let in_path = &pos[0];
    let out_path = &pos[1];
    let in_pw = flag_val(args, "--password");
    let out_pw = flag_val(args, "--out-password");
    let raw =
        fs::read(in_path).unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
    let src_fmt = if cmd == "convert-doc" {
        Some(DocumentFormat::LegacyDoc)
    } else {
        DocumentFormat::from_extension(in_path)
    };
    let lower_out = out_path.to_ascii_lowercase();
    let out_bytes = if cmd == "pdf" || lower_out.ends_with(".pdf") {
        let docx_bytes = import_to_docx_bytes(&raw, src_fmt, in_pw.as_deref())
            .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
        let docx = Docx::open_reader_lenient(&docx_bytes)
            .unwrap_or_else(|e| die_err(format!("open docx failed: {}", e)));
        let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
        docx.export_pdf_bytes(&fonts, &PdfExportOptions::default())
            .unwrap_or_else(|e| die_err(format!("pdf export failed: {}", e)))
    } else {
        let dst_fmt = DocumentFormat::from_extension(out_path).unwrap_or(DocumentFormat::Docx);
        if dst_fmt == DocumentFormat::Docx && out_pw.is_none() {
            // Always parse and save through `Docx::save_bytes` so `.docx -> .docx` convert
            // performs a genuine WordprocessingML roundtrip rather than a raw byte copy.
            let docx_bytes = import_to_docx_bytes(&raw, src_fmt, in_pw.as_deref())
                .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let mut docx = Docx::open_reader_lenient(&docx_bytes)
                .unwrap_or_else(|e| die_err(format!("open docx failed: {}", e)));
            docx.save_bytes()
                .unwrap_or_else(|e| die_err(format!("save docx failed: {}", e)))
        } else {
            convert_document_bytes(&raw, src_fmt, dst_fmt, in_pw.as_deref(), out_pw.as_deref())
                .unwrap_or_else(|e| die_err(format!("convert failed: {}", e)))
        }
    };
    fs::write(out_path, &out_bytes)
        .unwrap_or_else(|e| die_err(format!("write {} failed: {}", out_path, e)));
    println!(
        "converted {} -> {} ({} bytes)",
        in_path,
        out_path,
        out_bytes.len()
    );
}

fn cmd_diff(args: &[String], pos: &[String]) {
    if pos.len() < 2 {
        print_usage(false);
        process::exit(2);
    }
    let left_path = &pos[0];
    let right_path = &pos[1];
    let left_raw = fs::read(left_path)
        .unwrap_or_else(|e| die_err(format!("read {} failed: {}", left_path, e)));
    let right_raw = fs::read(right_path)
        .unwrap_or_else(|e| die_err(format!("read {} failed: {}", right_path, e)));
    let report = compare_roundtrip_docx(&left_raw, &right_raw);
    let delta = compare_packages_canonical_delta(&left_raw, &right_raw);
    let changed_parts = delta
        .as_ref()
        .map(|d| d.modified_xml_parts.len())
        .unwrap_or(0);
    if has_flag(args, "--json") {
        let mut o = JsonVal::obj();
        o.insert("lossless", JsonVal::Bool(report.is_lossless()));
        o.insert("text_preserved", JsonVal::Bool(report.text_preserved));
        o.insert(
            "before_paragraphs",
            JsonVal::Num(report.before_paragraphs as f64),
        );
        o.insert(
            "after_paragraphs",
            JsonVal::Num(report.after_paragraphs as f64),
        );
        o.insert("before_tables", JsonVal::Num(report.before_tables as f64));
        o.insert("after_tables", JsonVal::Num(report.after_tables as f64));
        o.insert(
            "missing_parts",
            JsonVal::Num(report.missing_parts.len() as f64),
        );
        o.insert("added_parts", JsonVal::Num(report.added_parts.len() as f64));
        o.insert("modified_parts", JsonVal::Num(changed_parts as f64));
        println!("{}", o.to_json_string());
    } else {
        println!(
            "lossless={} text_preserved={} paragraphs={}->{} tables={}->{} missing_parts={} added_parts={} modified_parts={}",
            report.is_lossless(),
            report.text_preserved,
            report.before_paragraphs,
            report.after_paragraphs,
            report.before_tables,
            report.after_tables,
            report.missing_parts.len(),
            report.added_parts.len(),
            changed_parts
        );
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if has_flag(&args, "--help") || has_flag(&args, "-h") {
        print_usage(true);
        process::exit(0);
    }
    if has_flag(&args, "--version") || has_flag(&args, "-V") {
        println!("docx4 0.7.0 ({} subcommands)", CLI_ALL_SUBCOMMANDS.len());
        process::exit(0);
    }
    let (cmd_owned, pos) = match extract_subcommand_and_positionals(&args) {
        Some(pair) => pair,
        None => {
            print_usage(false);
            process::exit(2);
        }
    };
    let cmd = cmd_owned.as_str();
    if cmd == "help" {
        print_usage(true);
        process::exit(0);
    }
    if CLI_SUBCOMMANDS_11.is_empty() || CLI_ALL_SUBCOMMANDS.is_empty() {
        process::exit(2);
    }

    match cmd {
        "init-sample" => cmd_init_sample(&args, &pos),
        "export-svg" => cmd_export_svg(&args, &pos),
        "render-diff" => cmd_render_diff(&args, &pos),
        "parity" => cmd_parity(&args),
        "commands" => cmd_commands(&args),
        "convert" | "convert-doc" | "pdf" => cmd_convert_or_pdf(cmd, &args, &pos),
        "diff" => cmd_diff(&args, &pos),
        "explain-query" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let pw = flag_val(&args, "--password");
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let docx_bytes =
                import_to_docx_bytes(&raw, DocumentFormat::from_extension(in_path), pw.as_deref())
                    .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let mut docx = Docx::open_reader_lenient(&docx_bytes)
                .unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
            if let Some(sel) = flag_val(&args, "--selector") {
                let mut opt = docx.build_cost_optimizer(CostModel::balanced());
                let ores = opt
                    .execute_selector(&docx.document, &sel)
                    .unwrap_or_else(|e| die_err(format!("selector error: {:?}", e)));
                if has_flag(&args, "--json") {
                    println!("{}", ores.plan.to_json());
                } else {
                    println!("{}", ores.plan.to_human_readable());
                }
            } else {
                docx.build_secondary_index();
                let mut q = DocumentQuery::new();
                if has_flag(&args, "--tables") {
                    q = q.with_tables();
                }
                if has_flag(&args, "--images") {
                    q = q.with_images();
                }
                if has_flag(&args, "--charts") {
                    q = q.with_charts();
                }
                let text_filter = flag_val(&args, "--text").or_else(|| flag_val(&args, "--query"));
                if let Some(ref tf) = text_filter {
                    let toks: Vec<&str> = tf.split_whitespace().collect();
                    if !toks.is_empty() {
                        q = q.all_tokens(&toks);
                    }
                }
                let t0 = Instant::now();
                let res = docx.execute_query(&q);
                let elapsed_us = t0.elapsed().as_micros();
                let mut opt = docx.build_cost_optimizer(CostModel::balanced());
                let sel_expr = match &text_filter {
                    Some(t) => format!("p:contains(\"{}\")", t.replace('"', "")),
                    None if has_flag(&args, "--tables") => "table".to_string(),
                    None => "p".to_string(),
                };
                let cost_plan = opt.execute_selector(&docx.document, &sel_expr).ok();
                if has_flag(&args, "--json") {
                    let mut o = JsonVal::obj();
                    o.insert("file", JsonVal::Str(in_path.clone()));
                    o.insert(
                        "access_path",
                        JsonVal::Str(format!("{:?}", res.explain.access_path)),
                    );
                    o.insert(
                        "blocks_considered",
                        JsonVal::Num(res.explain.blocks_considered as f64),
                    );
                    o.insert(
                        "blocks_matched",
                        JsonVal::Num(res.explain.blocks_matched as f64),
                    );
                    o.insert("hits", JsonVal::Num(res.hits.len() as f64));
                    o.insert("elapsed_us", JsonVal::Num(elapsed_us as f64));
                    if let Some(cp) = cost_plan {
                        o.insert(
                            "cost_optimizer_op",
                            JsonVal::Str(cp.plan.chosen_op.name().to_string()),
                        );
                    }
                    println!("{}", o.to_json_string());
                } else {
                    println!(
                        "file={} access_path={:?} blocks_considered={} hits={} elapsed_us={}",
                        in_path,
                        res.explain.access_path,
                        res.explain.blocks_considered,
                        res.hits.len(),
                        elapsed_us
                    );
                    if let Some(cp) = cost_plan {
                        println!("{}", cp.plan.to_human_readable());
                    }
                }
            }
        }
        "bench" => cmd_bench(&args, &pos),
        "info" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let pw = flag_val(&args, "--password");
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let detected = sniff_document_format(&raw);
            let ext_fmt = DocumentFormat::from_extension(in_path).or(Some(detected));
            let docx_bytes = import_to_docx_bytes(&raw, ext_fmt, pw.as_deref())
                .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let mut ws = EngineWorkspace::new();
            ws.open_bytes_in_new_tab(in_path, &docx_bytes, Some(DocumentFormat::Docx), None)
                .unwrap_or_else(|e| die_err(format!("workspace open failed: {}", e)));
            let txt = ws.active_tab().plain_text();
            let words = txt.split_whitespace().count();
            let chars = txt.chars().count();
            let blocks = ws.active_tab().session.doc.body.blocks.len();
            if has_flag(&args, "--json") {
                let mut o = JsonVal::obj();
                o.insert("file", JsonVal::Str(in_path.clone()));
                o.insert("format", JsonVal::Str(format!("{:?}", detected)));
                o.insert("bytes", JsonVal::Num(raw.len() as f64));
                o.insert("blocks", JsonVal::Num(blocks as f64));
                o.insert("words", JsonVal::Num(words as f64));
                o.insert("chars", JsonVal::Num(chars as f64));
                println!("{}", o.to_json_string());
            } else {
                println!(
                    "file={} format={:?} bytes={} blocks={} words={} chars={}",
                    in_path,
                    detected,
                    raw.len(),
                    blocks,
                    words,
                    chars
                );
            }
        }
        "text" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let pw = flag_val(&args, "--password");
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let fmt = DocumentFormat::from_extension(in_path);
            let docx_bytes = import_to_docx_bytes(&raw, fmt, pw.as_deref())
                .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let mut ws = EngineWorkspace::new();
            ws.open_bytes_in_new_tab(in_path, &docx_bytes, Some(DocumentFormat::Docx), None)
                .unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
            println!("{}", ws.active_tab().plain_text());
        }
        "inspect" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let pw = flag_val(&args, "--password");
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let docx_bytes =
                import_to_docx_bytes(&raw, DocumentFormat::from_extension(in_path), pw.as_deref())
                    .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let docx = Docx::open_reader_lenient(&docx_bytes)
                .unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
            let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
            let laid = docx
                .layout(&fonts, MarkupViewMode::AllMarkup)
                .unwrap_or_else(|e| die_err(format!("layout failed: {}", e)));
            let charts: usize = laid.pages.iter().map(|p| p.placed_charts.len()).sum();
            let shapes: usize = laid.pages.iter().map(|p| p.placed_shapes.len()).sum();
            let equations: usize = laid.pages.iter().map(|p| p.placed_math_boxes.len()).sum();
            if has_flag(&args, "--json") {
                let mut o = JsonVal::obj();
                o.insert("file", JsonVal::Str(in_path.clone()));
                o.insert("parts", JsonVal::Num(docx.package.entries.len() as f64));
                o.insert(
                    "blocks",
                    JsonVal::Num(docx.document.body.blocks.len() as f64),
                );
                o.insert("pages", JsonVal::Num(laid.pages.len() as f64));
                o.insert("passes", JsonVal::Num(laid.layout_passes_executed as f64));
                o.insert("charts", JsonVal::Num(charts as f64));
                o.insert("shapes", JsonVal::Num(shapes as f64));
                o.insert("equations", JsonVal::Num(equations as f64));
                println!("{}", o.to_json_string());
            } else {
                println!(
                    "parts={} blocks={} pages={} passes={} charts={} shapes={} equations={}",
                    docx.package.entries.len(),
                    docx.document.body.blocks.len(),
                    laid.pages.len(),
                    laid.layout_passes_executed,
                    charts,
                    shapes,
                    equations
                );
            }
        }
        "render" => {
            if pos.len() < 2 {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let out_dir_str = flag_val(&args, "--out-dir").unwrap_or_else(|| pos[1].clone());
            let out_dir = Path::new(&out_dir_str);
            let dpi: u32 = flag_val(&args, "--dpi")
                .and_then(|s| s.parse().ok())
                .or_else(|| pos.get(2).and_then(|s| s.parse().ok()))
                .unwrap_or(150)
                .clamp(36, 600);
            let threads: usize = flag_val(&args, "--threads")
                .and_then(|s| s.parse().ok())
                .unwrap_or(4)
                .max(1);
            fs::create_dir_all(out_dir).unwrap_or_else(|e| die_err(format!("mkdir failed: {}", e)));
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let pw = flag_val(&args, "--password");
            let docx_bytes =
                import_to_docx_bytes(&raw, DocumentFormat::from_extension(in_path), pw.as_deref())
                    .unwrap_or_else(|e| die_err(format!("import failed: {}", e)));
            let docx = Docx::open_reader_lenient(&docx_bytes)
                .unwrap_or_else(|e| die_err(format!("open failed: {}", e)));
            let fonts = TrueTypeFontRegistry::load_system_word_compatible_defaults();
            let laid = docx
                .layout(&fonts, MarkupViewMode::AllMarkup)
                .unwrap_or_else(|e| die_err(format!("layout failed: {}", e)));
            let pixmaps = render_pages_parallel(&laid.pages, dpi, &fonts, threads);
            for (i, pix) in pixmaps.iter().enumerate() {
                let png = pix
                    .encode_png()
                    .unwrap_or_else(|e| die_err(format!("encode PNG failed: {}", e)));
                let target = out_dir.join(format!("page_{:03}.png", i + 1));
                fs::write(&target, png).unwrap_or_else(|e| {
                    die_err(format!("write {} failed: {}", target.display(), e))
                });
            }
            println!(
                "rendered {} page(s) at {} DPI ({} threads) into {}",
                pixmaps.len(),
                dpi,
                threads,
                out_dir.display()
            );
        }
        "run" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let script_path = &pos[0];
            let script_txt = fs::read_to_string(script_path)
                .unwrap_or_else(|e| die_err(format!("read script {} failed: {}", script_path, e)));
            let json = parse_json_str(&script_txt)
                .unwrap_or_else(|e| die_err(format!("invalid JSON script: {}", e)));
            let mut ws = EngineWorkspace::new();
            if let Some(in_p) = flag_val(&args, "--in") {
                let raw = fs::read(&in_p)
                    .unwrap_or_else(|e| die_err(format!("read --in {} failed: {}", in_p, e)));
                ws.open_bytes_in_new_tab(&in_p, &raw, DocumentFormat::from_extension(&in_p), None)
                    .unwrap_or_else(|e| die_err(format!("open --in failed: {}", e)));
            }
            let steps = json
                .as_arr()
                .or_else(|| json.get("commands").and_then(JsonVal::as_arr))
                .unwrap_or(&[]);
            let mut calls: Vec<(String, BTreeMap<String, CmdVal>)> = Vec::new();
            for st in steps {
                if let Some(cid) = st
                    .get("command")
                    .or_else(|| st.get("id"))
                    .and_then(JsonVal::as_str)
                {
                    let mut cargs = BTreeMap::new();
                    let arg_src = st.get("args").unwrap_or(st);
                    if let Some(obj) = arg_src.as_obj() {
                        for (k, v) in obj {
                            if k != "command" && k != "id" {
                                cargs.insert(k.clone(), v.to_cmd_val());
                            }
                        }
                    }
                    calls.push((cid.to_string(), cargs));
                }
            }
            let res = ws
                .execute_batch(&calls)
                .unwrap_or_else(|e| die_err(format!("batch execution failed: {}", e)));
            if let Some(out_p) = flag_val(&args, "--out") {
                let fmt = DocumentFormat::from_extension(&out_p).unwrap_or(DocumentFormat::Docx);
                let out_bytes = ws
                    .active_tab_mut()
                    .sync_and_export(fmt, None)
                    .unwrap_or_else(|e| die_err(format!("export {} failed: {}", out_p, e)));
                fs::write(&out_p, out_bytes)
                    .unwrap_or_else(|e| die_err(format!("write {} failed: {}", out_p, e)));
            }
            println!("executed {} command(s)", res.len());
        }
        "validate" => {
            if pos.is_empty() {
                print_usage(false);
                process::exit(2);
            }
            let in_path = &pos[0];
            let raw = fs::read(in_path)
                .unwrap_or_else(|e| die_err(format!("read {} failed: {}", in_path, e)));
            let profile = if has_flag(&args, "--strict") {
                ValidationProfile::IsoStrictConformance
            } else {
                ValidationProfile::WordDesktopEmpirical
            };
            let rep = validate_docx_with_profile(&raw, profile);
            if let Some(repair_out) = flag_val(&args, "--repair") {
                let (fixed, actions) = auto_repair_docx_bytes(&raw)
                    .unwrap_or_else(|e| die_err(format!("auto-repair failed: {}", e)));
                fs::write(&repair_out, fixed)
                    .unwrap_or_else(|e| die_err(format!("write {} failed: {}", repair_out, e)));
                eprintln!("repaired {} action(s) -> {}", actions.len(), repair_out);
            }
            if has_flag(&args, "--sarif") {
                println!("{}", rep.to_sarif_json(in_path));
            } else if has_flag(&args, "--json") {
                println!("{}", rep.to_json());
            } else {
                println!(
                    "file={} worst_tier={:?} editable_clean={} findings={}",
                    in_path,
                    rep.worst_tier,
                    rep.is_word_editable_clean(),
                    rep.findings.len()
                );
                for f in &rep.findings {
                    println!("  [{:?}] {} ({:?}): {}", f.tier, f.code, f.part, f.detail);
                }
            }
            if rep.worst_tier >= WordConformanceTier::EditRefusedCorrupt {
                process::exit(1);
            }
        }
        "mcp" => {
            let rr = flag_val(&args, "--automation-read-root");
            let wr = flag_val(&args, "--automation-write-root");
            let confinement = DualRootConfinement::new(
                rr.as_deref().map(Path::new),
                wr.as_deref().map(Path::new),
            )
            .unwrap_or_else(|e| die_err(format!("confinement setup failed: {}", e)));
            let auth = flag_val(&args, "--control-key").map(|k| ControlKeyAuth::from_secret(&k));
            let mut server = McpServer::new(confinement, auth);
            if let Some(tcp_addr) = flag_val(&args, "--tcp") {
                let listener = TcpListener::bind(&tcp_addr)
                    .unwrap_or_else(|e| die_err(format!("bind {} failed: {}", tcp_addr, e)));
                server
                    .serve_tcp_once(&listener)
                    .unwrap_or_else(|e| die_err(format!("mcp tcp error: {}", e)));
            } else {
                let stdin = io::stdin();
                let stdout = io::stdout();
                let reader = BufReader::new(stdin.lock());
                server
                    .serve_stdio(reader, stdout.lock())
                    .unwrap_or_else(|e| die_err(format!("mcp stdio error: {}", e)));
            }
        }
        "zotero" => {
            let port: u16 = flag_val(&args, "--port")
                .and_then(|s| s.parse().ok())
                .unwrap_or(ZOTERO_DEFAULT_PORT);
            let once = has_flag(&args, "--once");
            let bind_addr = format!("127.0.0.1:{}", port);
            let listener = TcpListener::bind(&bind_addr)
                .unwrap_or_else(|e| die_err(format!("zotero bind {} failed: {}", bind_addr, e)));
            let mut ws = EngineWorkspace::new();
            let mut bridge = ZoteroIntegrationBridge::new();
            loop {
                serve_zotero_once_on_listener(&listener, &mut bridge, &mut ws)
                    .unwrap_or_else(|e| die_err(format!("zotero wire error: {}", e)));
                if once {
                    break;
                }
            }
        }
        _ => {
            print_usage(false);
            process::exit(2);
        }
    }
}
