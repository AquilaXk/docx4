#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Zero-dependency TypeScript -> ESM (.js) + Declaration (.d.ts) builder for `@aquilaxk/docx4-wasm`.
 * Uses Node.js built-in `module.stripTypeScriptTypes` (Node 22.6+ / Node 26).
 * Does NOT modify `web/docx4_wasm.wasm` (compiled by Rust `docx4-wasm`).
 */

import crypto from "node:crypto";
import fs from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, "..");
const DIST_DIR = path.join(WEB_DIR, "dist");

const MODULES = [
  { src: "src/index.ts", dist: "index" },
  { src: "src/bridge.ts", dist: "bridge" },
  { src: "src/canvas2d.ts", dist: "canvas2d" },
  { src: "src/webgpu.ts", dist: "webgpu" },
  { src: "src/adapters/react.ts", dist: "adapters/react" },
  { src: "src/adapters/vue.ts", dist: "adapters/vue" },
  { src: "src/adapters/custom-element.ts", dist: "adapters/custom-element" },
  { src: "embed/host-fonts.ts", dist: "embed/host-fonts" },
  { src: "embed/protocol.ts", dist: "embed/protocol" },
];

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

function mapSourcePathToDistPath(srcRelNoExt) {
  if (srcRelNoExt.startsWith("src/")) {
    return srcRelNoExt.slice(4);
  }
  return srcRelNoExt;
}

function rewriteSpecifier(entry, spec) {
  if (!spec.startsWith("./") && !spec.startsWith("../")) {
    return spec;
  }
  const cleanSpec = spec.replace(/\.(?:ts|js|mjs)$/, "");
  const srcDir = path.posix.dirname(entry.src);
  const resolvedSrc = path.posix.normalize(path.posix.join(srcDir, cleanSpec));
  const targetDist = mapSourcePathToDistPath(resolvedSrc);
  const fromDistDir = path.posix.dirname(entry.dist);
  let rel = path.posix.relative(fromDistDir, targetDist);
  if (!rel.startsWith("./") && !rel.startsWith("../")) {
    rel = `./${rel}`;
  }
  return `${rel}.js`;
}

function rewriteImportsForDist(entry, code) {
  return code
    .replace(
      /(from\s+["'])(\.\.?\/[^"']+?)(["'])/g,
      (_m, p1, spec, p3) => `${p1}${rewriteSpecifier(entry, spec)}${p3}`,
    )
    .replace(
      /(import\s*\(\s*["'])(\.\.?\/[^"']+?)(["']\s*\))/g,
      (_m, p1, spec, p3) => `${p1}${rewriteSpecifier(entry, spec)}${p3}`,
    );
}

function braceDelta(line) {
  let delta = 0;
  let inSingle = false;
  let inDouble = false;
  let inBacktick = false;
  for (let idx = 0; idx < line.length; idx += 1) {
    const ch = line[idx];
    const prev = idx > 0 ? line[idx - 1] : "";
    if (!inDouble && !inBacktick && ch === "'" && prev !== "\\") {
      inSingle = !inSingle;
      continue;
    }
    if (!inSingle && !inBacktick && ch === '"' && prev !== "\\") {
      inDouble = !inDouble;
      continue;
    }
    if (!inSingle && !inDouble && ch === "`" && prev !== "\\") {
      inBacktick = !inBacktick;
      continue;
    }
    if (inSingle || inDouble || inBacktick) {
      continue;
    }
    if (ch === "/" && line[idx + 1] === "/") {
      break;
    }
    if (ch === "{") delta += 1;
    else if (ch === "}") delta -= 1;
  }
  return delta;
}

/**
 * Emits clean TypeScript `.d.ts` ambient declarations directly from strict erasable TS source.
 */
function emitDeclaration(entry, tsSource) {
  const rewritten = rewriteImportsForDist(entry, tsSource);
  const lines = rewritten.split(/\r?\n/);
  const out = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (trimmed.startsWith("export * from ")) {
      out.push(line);
      i += 1;
      continue;
    }

    if (trimmed.startsWith("import ")) {
      let stmt = line;
      while (i + 1 < lines.length && !stmt.trimEnd().endsWith(";")) {
        i += 1;
        stmt += "\n" + lines[i];
      }
      out.push(stmt);
      i += 1;
      continue;
    }

    if (trimmed.startsWith("export interface ")) {
      out.push(line);
      let depth = braceDelta(line);
      while (i + 1 < lines.length && depth > 0) {
        i += 1;
        out.push(lines[i]);
        depth += braceDelta(lines[i]);
      }
      i += 1;
      continue;
    }

    if (trimmed.startsWith("export type ")) {
      out.push(line);
      let depth = braceDelta(line);
      let ended = trimmed.endsWith(";") && depth <= 0;
      while (i + 1 < lines.length && !ended) {
        i += 1;
        out.push(lines[i]);
        depth += braceDelta(lines[i]);
        if (depth <= 0 && lines[i].trimEnd().endsWith(";")) {
          ended = true;
        }
      }
      i += 1;
      continue;
    }

    const constMatch = line.match(/^export const (\w+)(?:\s*:\s*([^=]+))?\s*=\s*(.*)$/);
    if (constMatch) {
      const [, name, explicitType, rhsStart] = constMatch;
      let rhs = rhsStart;
      let bracketDepth =
        (rhsStart.match(/[\[{]/g) || []).length - (rhsStart.match(/[\]}]/g) || []).length;
      while (i + 1 < lines.length && (bracketDepth > 0 || !rhs.trimEnd().endsWith(";"))) {
        i += 1;
        rhs += "\n" + lines[i];
        bracketDepth +=
          (lines[i].match(/[\[{]/g) || []).length - (lines[i].match(/[\]}]/g) || []).length;
        if (bracketDepth <= 0 && lines[i].trimEnd().endsWith(";")) {
          break;
        }
      }
      const cleanRhs = rhs.trim().replace(/;$/, "").trim();
      let inferredType = explicitType ? explicitType.trim() : "unknown";
      if (!explicitType) {
        if (/^".*"\s+as\s+const$/.test(cleanRhs)) {
          inferredType = cleanRhs.replace(/\s+as\s+const$/, "");
        } else if (/^\d+\s+as\s+const$/.test(cleanRhs)) {
          inferredType = cleanRhs.replace(/\s+as\s+const$/, "");
        } else if (cleanRhs.startsWith("[") && cleanRhs.endsWith("as const")) {
          inferredType = "readonly string[]";
        } else if (cleanRhs.startsWith("`") || cleanRhs.startsWith('"') || cleanRhs.startsWith("'")) {
          inferredType = "string";
        } else if (/^[\d_*\s+\-/.]+$/.test(cleanRhs) || cleanRhs === "DOCX4_MAX_DOCUMENT_BYTES") {
          inferredType = "number";
        }
      }
      out.push(`export declare const ${name}: ${inferredType};`);
      i += 1;
      continue;
    }

    const fnMatch = line.match(/^export (async )?function (\w+)/);
    if (fnMatch) {
      let sig = line;
      while (i + 1 < lines.length && !sig.includes("{")) {
        i += 1;
        sig += "\n" + lines[i];
      }
      const braceIdx = sig.indexOf("{");
      if (braceIdx !== -1) {
        const header = sig
          .slice(0, braceIdx)
          .trim()
          .replace(/^export (?:async )?function /, "export declare function ");
        out.push(`${header};`);
        let depth = braceDelta(sig.slice(braceIdx));
        while (i + 1 < lines.length && depth > 0) {
          i += 1;
          depth += braceDelta(lines[i]);
        }
      }
      i += 1;
      continue;
    }

    const clsMatch = line.match(/^export class (\w+)([^{]*)\{/);
    if (clsMatch) {
      const heritage = clsMatch[2].replace(/\bBaseHTMLElement\b/g, "HTMLElement");
      out.push(`export declare class ${clsMatch[1]}${heritage}{`);
      let depth = 1;
      i += 1;
      while (i < lines.length && depth > 0) {
        const cl = lines[i];
        const ct = cl.trim();
        if (
          depth === 1 &&
          (ct.startsWith("public ") || ct.startsWith("static ") || ct.startsWith("readonly "))
        ) {
          if (ct.includes("(")) {
            let sig = cl;
            while (i + 1 < lines.length && !sig.includes("{") && !sig.trimEnd().endsWith(";")) {
              i += 1;
              sig += "\n" + lines[i];
            }
            const bi = sig.indexOf("{");
            if (bi !== -1) {
              out.push(`${sig.slice(0, bi).trimEnd().replace(/\basync\s+/, "")};`);
              let md = braceDelta(sig.slice(bi));
              while (i + 1 < lines.length && md > 0) {
                i += 1;
                md += braceDelta(lines[i]);
              }
            } else {
              out.push(sig);
            }
            i += 1;
            continue;
          } else {
            const eq = cl.indexOf("=");
            if (eq !== -1) {
              const lhs = cl.slice(0, eq).trimEnd();
              if (lhs.includes(":")) {
                out.push(`${lhs};`);
              } else {
                const rhs = cl.slice(eq + 1).trim().replace(/;$/, "");
                const inferred = rhs.endsWith("as const")
                  ? rhs.startsWith("[")
                    ? `readonly ${rhs.replace(/\s+as\s+const$/, "")}`
                    : rhs.replace(/\s+as\s+const$/, "")
                  : rhs.startsWith("[")
                    ? "readonly string[]"
                    : "unknown";
                out.push(`${lhs}: ${inferred};`);
              }
            } else {
              out.push(cl);
            }
          }
        }
        depth += braceDelta(cl);
        i += 1;
      }
      out.push("}");
      continue;
    }

    i += 1;
  }

  return out.join("\n") + "\n";
}

function sha256Hex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function main() {
  const strictWasm = process.argv.includes("--strict-wasm");
  fs.rmSync(DIST_DIR, { recursive: true, force: true });
  fs.mkdirSync(DIST_DIR, { recursive: true });

  let emittedJs = 0;
  let emittedDts = 0;

  for (const entry of MODULES) {
    const srcPath = path.join(WEB_DIR, entry.src);
    const tsCode = fs.readFileSync(srcPath, "utf8");

    const stripped = stripTypeScriptTypes(tsCode, { mode: "strip" });
    const jsCode = rewriteImportsForDist(entry, stripped);
    const dtsCode = emitDeclaration(entry, tsCode);

    const outJsPath = path.join(DIST_DIR, `${entry.dist}.js`);
    const outDtsPath = path.join(DIST_DIR, `${entry.dist}.d.ts`);
    fs.mkdirSync(path.dirname(outJsPath), { recursive: true });
    fs.writeFileSync(outJsPath, jsCode, "utf8");
    fs.writeFileSync(outDtsPath, dtsCode, "utf8");
    emittedJs += 1;
    emittedDts += 1;
  }

  const wasmPath = path.join(WEB_DIR, "docx4_wasm.wasm");
  let wasmSummary = "wasm=pending";
  if (fs.existsSync(wasmPath)) {
    const wasmBytes = fs.readFileSync(wasmPath);
    const mod = new WebAssembly.Module(wasmBytes);
    const exportNames = WebAssembly.Module.exports(mod).map((e) => e.name);
    const missing = REQUIRED_WASM_EXPORTS.filter((name) => !exportNames.includes(name));
    if (missing.length > 0) {
      throw new Error(
        `docx4_wasm.wasm missing required C-ABI exports: ${missing.join(", ")}`,
      );
    }
    wasmSummary = `wasm_bytes=${wasmBytes.byteLength} wasm_exports=${exportNames.length} wasm_sha256=${sha256Hex(wasmBytes).slice(0, 16)}...`;
  } else if (strictWasm) {
    throw new Error(`Missing required WASM binary at ${wasmPath}`);
  }

  process.stdout.write(
    `WEB_BUILD=PASS js_files=${emittedJs} dts_files=${emittedDts} ${wasmSummary}\n`,
  );
}

main();
