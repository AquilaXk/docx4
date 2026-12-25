#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use docx4_validate::calibration_contract_suite::verify_builtin_30_calibration_contracts;
use docx4_validate::deep_suite_orchestrator::run_deep_bundle_from_bytes;
use docx4_validate::recognizer_cli_report::{
    render_batch_dossiers_tsv, render_dossier_json, triage_document_buffer,
};
use docx4_validate::repair_planner_engine::{
    execute_surgical_package_repair, SurgicalRepairPolicy,
};
use docx4_validate::report_formatter_rich::{
    format_compact_terminal_summary, format_github_actions_annotations,
    format_markdown_evidence_report,
};
use docx4_validate::{validate_docx_bytes, ValidationProfile, WordConformanceTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Compact,
    Json,
    Sarif,
    Tsv,
    Markdown,
    GithubActions,
}

#[derive(Debug, Clone)]
struct CliConfig {
    strict: bool,
    deep: bool,
    calibrate_30: bool,
    format: OutputFormat,
    repair_out: Option<PathBuf>,
    inputs: Vec<PathBuf>,
}

fn parse_cli_args(args: &[String]) -> Result<CliConfig, String> {
    let mut cfg = CliConfig {
        strict: false,
        deep: false,
        calibrate_30: false,
        format: OutputFormat::Compact,
        repair_out: None,
        inputs: Vec::new(),
    };

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--strict" => cfg.strict = true,
            "--deep" => cfg.deep = true,
            "--calibrate-30" => cfg.calibrate_30 = true,
            "--json" => cfg.format = OutputFormat::Json,
            "--sarif" => cfg.format = OutputFormat::Sarif,
            "--tsv" => cfg.format = OutputFormat::Tsv,
            "--markdown" => cfg.format = OutputFormat::Markdown,
            "--gha" => cfg.format = OutputFormat::GithubActions,
            "--repair" => {
                i += 1;
                if i >= args.len() {
                    return Err("--repair requires output path argument".to_string());
                }
                cfg.repair_out = Some(PathBuf::from(&args[i]));
            }
            "--help" | "-h" => {
                print_usage();
                process::exit(0);
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag '{}'", other));
            }
            path_arg => cfg.inputs.push(PathBuf::from(path_arg)),
        }
        i += 1;
    }

    Ok(cfg)
}

fn print_usage() {
    println!(
        "docx4-recognizer [--strict] [--deep] [--json|--sarif|--tsv|--markdown|--gha] [--repair <out.docx>] [--calibrate-30] <path...>"
    );
}

fn collect_target_files(paths: &[PathBuf], out: &mut Vec<PathBuf>) {
    for p in paths {
        if p.is_dir() {
            if let Ok(rd) = fs::read_dir(p) {
                let mut children: Vec<PathBuf> =
                    rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
                children.sort();
                collect_target_files(&children, out);
            }
        } else if p.is_file() {
            out.push(p.clone());
        }
    }
}

fn run_single_file_repair(input: &Path, out_path: &Path) -> i32 {
    let bytes = match fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error reading '{}': {}", input.display(), e);
            return 2;
        }
    };
    let policy = SurgicalRepairPolicy::default();
    match execute_surgical_package_repair(&bytes, &policy) {
        Ok(res) => {
            if let Err(e) = fs::write(out_path, &res.repaired_bytes) {
                eprintln!("error writing '{}': {}", out_path.display(), e);
                return 2;
            }
            println!(
                "repaired '{}' -> '{}': {:?} -> {:?} ({} actions, idempotent={})",
                input.display(),
                out_path.display(),
                res.before_report.worst_tier,
                res.after_report.worst_tier,
                res.actions_applied.len(),
                res.idempotent_verified
            );
            0
        }
        Err(msg) => {
            eprintln!("repair failed: {}", msg);
            1
        }
    }
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let cfg = match parse_cli_args(&raw_args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("argument error: {}", e);
            print_usage();
            process::exit(2);
        }
    };

    if cfg.calibrate_30 {
        let ver = verify_builtin_30_calibration_contracts();
        println!(
            "calibration-30: {}/{} passed",
            ver.passed_cases, ver.total_cases
        );
        if !ver.failed_slugs.is_empty() {
            for (slug, exp, got) in &ver.failed_slugs {
                eprintln!("  FAIL {}: expected {:?}, observed {:?}", slug, exp, got);
            }
            process::exit(1);
        }
        if cfg.inputs.is_empty() {
            process::exit(0);
        }
    }

    if let Some(ref repair_target) = cfg.repair_out {
        if cfg.inputs.len() != 1 {
            eprintln!("--repair requires exactly one input file");
            process::exit(2);
        }
        process::exit(run_single_file_repair(&cfg.inputs[0], repair_target));
    }

    let mut files = Vec::new();
    collect_target_files(&cfg.inputs, &mut files);
    if files.is_empty() {
        eprintln!("no input files provided");
        process::exit(2);
    }

    let mut exit_code = 0i32;
    let mut tsv_dossiers = Vec::new();

    for fpath in &files {
        let label = fpath.to_string_lossy().to_string();
        let bytes = match fs::read(fpath) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("read error '{}': {}", label, e);
                exit_code = 2;
                continue;
            }
        };

        let dossier = triage_document_buffer(&label, &bytes, cfg.strict);
        if dossier.ooxml_word_candidate {
            let rep = if cfg.deep || cfg.strict {
                let prof = if cfg.strict {
                    ValidationProfile::IsoStrictConformance
                } else {
                    ValidationProfile::AuthoringPreSave
                };
                run_deep_bundle_from_bytes(&bytes, prof).0
            } else {
                validate_docx_bytes(&bytes)
            };

            if rep.worst_tier > WordConformanceTier::Warning
                || (cfg.strict && rep.worst_tier > WordConformanceTier::Clean)
            {
                exit_code = 1;
            }

            match cfg.format {
                OutputFormat::Compact => {
                    println!("{}", format_compact_terminal_summary(&label, &rep))
                }
                OutputFormat::Json => println!("{}", rep.to_json()),
                OutputFormat::Sarif => println!("{}", rep.to_sarif_json(&label)),
                OutputFormat::Markdown => {
                    println!("{}", format_markdown_evidence_report(&label, &rep))
                }
                OutputFormat::GithubActions => {
                    print!("{}", format_github_actions_annotations(&label, &rep))
                }
                OutputFormat::Tsv => tsv_dossiers.push(dossier),
            }
        } else {
            match cfg.format {
                OutputFormat::Json => println!("{}", render_dossier_json(&dossier)),
                OutputFormat::Tsv => tsv_dossiers.push(dossier),
                _ => println!(
                    "{}: format={:?} envelope={:?} encrypted={} pipeline={}",
                    label,
                    dossier.recognition.format,
                    dossier.recognition.envelope,
                    dossier.recognition.encrypted,
                    dossier.recommended_pipeline
                ),
            }
        }
    }

    if cfg.format == OutputFormat::Tsv {
        print!("{}", render_batch_dossiers_tsv(&tsv_dossiers));
    }

    process::exit(exit_code);
}
