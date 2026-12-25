#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Fail-Closed Provenance generator (`--generate`) and verifier (default) for `@aquilaxk/docx4-wasm`.
 * Zero external dependencies; uses Node.js built-in crypto/fs/path/child_process.
 */

import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = __dirname;
const ROOT_DIR = path.resolve(WEB_DIR, "..");
const DIST_DIR = path.join(WEB_DIR, "dist");
const PROVENANCE_PATH = path.join(WEB_DIR, "PROVENANCE.json");
const WASM_REL = "docx4_wasm.wasm";

const SHA256_RE = /^[0-9a-f]{64}$/;
const SAFE_REL_RE = /^(?:docx4_wasm\.wasm|dist\/[A-Za-z0-9_./-]+)$/;

const REQUIRED_WASM_EXPORTS = [
  "memory",
  "docx4_abi_version",
  "docx4_alloc",
  "docx4_dealloc",
  "docx4_set_clock_unix_secs",
  "docx4_seed_rng",
  "docx4_register_font_bytes",
  "docx4_font_count",
  "docx4_clear_fonts",
  "docx4_create_blank",
  "docx4_create_sample",
  "docx4_open_bytes",
  "docx4_close_session",
  "docx4_verify_bytes",
  "docx4_page_count",
  "docx4_render_page_rgba",
  "docx4_render_rgba_ptr",
  "docx4_render_rgba_width",
  "docx4_render_rgba_height",
  "docx4_exec_command_json",
  "docx4_undo",
  "docx4_redo",
  "docx4_export_docx",
  "docx4_export_pdf",
  "docx4_export_html",
  "docx4_export_markdown",
  "docx4_output_ptr",
  "docx4_output_len",
  "docx4_get_state_json",
  "docx4_read_paragraphs_json",
  "docx4_last_error_ptr",
  "docx4_last_error_len",
];

function sha256Hex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function walkFilesSorted(dir, relPrefix) {
  const out = [];
  if (!fs.existsSync(dir)) {
    return out;
  }
  const entries = fs.readdirSync(dir, { withFileTypes: true });
  entries.sort((a, b) => a.name.localeCompare(b.name));
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    const rel = `${relPrefix}/${entry.name}`;
    if (entry.isDirectory()) {
      out.push(...walkFilesSorted(full, rel));
    } else if (entry.isFile()) {
      out.push(rel);
    }
  }
  return out;
}

function execText(cmd, args, fallback) {
  try {
    return execFileSync(cmd, args, { cwd: ROOT_DIR, encoding: "utf8" }).trim();
  } catch {
    return fallback;
  }
}

function inspectWasmExports(wasmBytes) {
  const mod = new WebAssembly.Module(wasmBytes);
  const names = WebAssembly.Module.exports(mod).map((e) => e.name);
  const missing = REQUIRED_WASM_EXPORTS.filter((name) => !names.includes(name));
  if (missing.length > 0) {
    throw new Error(`docx4_wasm.wasm missing required C-ABI exports: ${missing.join(", ")}`);
  }
  return names.length;
}

export function generateProvenance() {
  const wasmPath = path.join(WEB_DIR, WASM_REL);
  if (!fs.existsSync(wasmPath)) {
    throw new Error(`Cannot generate PROVENANCE.json: missing ${wasmPath}`);
  }
  const wasmBytes = fs.readFileSync(wasmPath);
  if (wasmBytes.byteLength === 0) {
    throw new Error(`Cannot generate PROVENANCE.json: empty ${wasmPath}`);
  }
  const wasmExportCount = inspectWasmExports(wasmBytes);

  const distFiles = walkFilesSorted(DIST_DIR, "dist");
  if (distFiles.length === 0) {
    throw new Error("Cannot generate PROVENANCE.json: web/dist/ is empty (run npm run build first)");
  }

  const artifacts = [
    {
      path: WASM_REL,
      bytes: wasmBytes.byteLength,
      sha256: sha256Hex(wasmBytes),
    },
  ];

  for (const rel of distFiles) {
    const full = path.join(WEB_DIR, rel);
    const buf = fs.readFileSync(full);
    if (buf.byteLength === 0) {
      throw new Error(`Refusing to record zero-byte artifact: ${rel}`);
    }
    artifacts.push({
      path: rel,
      bytes: buf.byteLength,
      sha256: sha256Hex(buf),
    });
  }

  const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, "package.json"), "utf8"));
  const rawRustflags =
    process.env.RUSTFLAGS && process.env.RUSTFLAGS.includes("--remap-path-prefix=")
      ? process.env.RUSTFLAGS
      : `--remap-path-prefix=${ROOT_DIR}=/workspace`;
  const rustflags = rawRustflags.replaceAll(ROOT_DIR, "$WORKSPACE");

  const provenance = {
    schemaVersion: 1,
    package: pkg.name,
    version: pkg.version,
    commit: execText("git", ["rev-parse", "HEAD"], "unknown"),
    rustToolchain: execText("rustc", ["--version"], "unknown"),
    rustflags,
    buildCommand:
      process.env.DOCX4_WASM_BUILD_COMMAND ??
      "CARGO_BUILD_JOBS=2 cargo build -p docx4-wasm --target wasm32-unknown-unknown --release --locked",
    wasmTarget: "wasm32-unknown-unknown",
    wasmExportCount,
    artifacts,
  };

  fs.writeFileSync(PROVENANCE_PATH, JSON.stringify(provenance, null, 2) + "\n", "utf8");
  process.stdout.write(
    `PROVENANCE_GENERATE=PASS schema=1 version=${provenance.version} artifacts=${artifacts.length} wasm_bytes=${wasmBytes.byteLength} exports=${wasmExportCount} sha256=${artifacts[0].sha256.slice(0, 16)}...\n`,
  );
  return provenance;
}

export function verifyProvenance() {
  if (!fs.existsSync(PROVENANCE_PATH)) {
    throw new Error(`Missing PROVENANCE.json at ${PROVENANCE_PATH}`);
  }
  const prov = JSON.parse(fs.readFileSync(PROVENANCE_PATH, "utf8"));
  if (prov.schemaVersion !== 1) {
    throw new Error(`Unsupported PROVENANCE schemaVersion: ${String(prov.schemaVersion)}`);
  }
  for (const field of ["package", "version", "commit", "rustToolchain", "rustflags", "buildCommand"]) {
    if (typeof prov[field] !== "string" || prov[field].trim().length === 0) {
      throw new Error(`PROVENANCE.json missing non-empty required string field '${field}'`);
    }
  }
  if (!prov.rustflags.includes("--remap-path-prefix=")) {
    throw new Error("PROVENANCE.json rustflags must include --remap-path-prefix=");
  }
  if (!Array.isArray(prov.artifacts) || prov.artifacts.length < 3) {
    throw new Error("PROVENANCE.json must list docx4_wasm.wasm and compiled dist/ artifacts");
  }

  const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, "package.json"), "utf8"));
  if (prov.version !== pkg.version) {
    throw new Error(`PROVENANCE version '${prov.version}' differs from web/package.json '${pkg.version}'`);
  }

  const seenPaths = new Set();
  let wasmBytes = 0;
  let wasmSha = "";
  let wasmExports = 0;

  for (const item of prov.artifacts) {
    if (
      !item ||
      typeof item.path !== "string" ||
      !SAFE_REL_RE.test(item.path) ||
      item.path.includes("..")
    ) {
      throw new Error(`Unsafe or invalid artifact path in PROVENANCE.json: ${JSON.stringify(item)}`);
    }
    if (seenPaths.has(item.path)) {
      throw new Error(`Duplicate artifact entry in PROVENANCE.json: ${item.path}`);
    }
    seenPaths.add(item.path);

    if (!Number.isInteger(item.bytes) || item.bytes <= 0) {
      throw new Error(`Artifact ${item.path} must have positive integer bytes`);
    }
    if (typeof item.sha256 !== "string" || !SHA256_RE.test(item.sha256)) {
      throw new Error(`Artifact ${item.path} must have 64-char lowercase hex sha256`);
    }

    const fullPath = path.join(WEB_DIR, item.path);
    if (!fs.existsSync(fullPath)) {
      throw new Error(`Missing artifact listed in PROVENANCE.json: ${item.path}`);
    }
    const raw = fs.readFileSync(fullPath);
    if (raw.byteLength !== item.bytes) {
      throw new Error(
        `Byte size mismatch for ${item.path}: expected ${item.bytes}, actual ${raw.byteLength}`,
      );
    }
    const actualSha = sha256Hex(raw);
    if (actualSha !== item.sha256) {
      throw new Error(
        `SHA-256 mismatch for ${item.path}: expected ${item.sha256}, actual ${actualSha}`,
      );
    }

    if (item.path === WASM_REL) {
      wasmBytes = raw.byteLength;
      wasmSha = actualSha;
      wasmExports = inspectWasmExports(raw);
      if (typeof prov.wasmExportCount === "number" && wasmExports !== prov.wasmExportCount) {
        throw new Error(
          `WASM export count mismatch: PROVENANCE=${prov.wasmExportCount}, binary=${wasmExports}`,
        );
      }
    }
  }

  if (wasmBytes === 0) {
    throw new Error(`PROVENANCE.json missing required ${WASM_REL} entry`);
  }

  // Fail-Closed if web/dist/ contains any unlisted file.
  for (const actualDistFile of walkFilesSorted(DIST_DIR, "dist")) {
    if (!seenPaths.has(actualDistFile)) {
      throw new Error(`Unlisted file present in web/dist/: ${actualDistFile}`);
    }
  }

  process.stdout.write(
    `PROVENANCE_VERIFY=PASS schema=1 version=${prov.version} artifacts=${prov.artifacts.length} wasm_bytes=${wasmBytes} exports=${wasmExports} sha256=${wasmSha.slice(0, 16)}...\n`,
  );
  return { artifacts: prov.artifacts.length, wasmBytes, wasmSha, wasmExports };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    if (process.argv.includes("--generate")) {
      generateProvenance();
    } else {
      verifyProvenance();
    }
  } catch (err) {
    process.stderr.write(
      `PROVENANCE_VERIFY=FAIL ${err instanceof Error ? err.message : String(err)}\n`,
    );
    process.exit(1);
  }
}
