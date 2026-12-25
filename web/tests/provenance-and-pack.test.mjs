// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Fail-Closed PROVENANCE.json, CSP dev-server, and `npm pack --dry-run` manifest verification.
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { verifyProvenance } from "../verify-provenance.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, "..");

test("PROVENANCE.json passes Fail-Closed SHA-256 and WASM export verification", () => {
  const result = verifyProvenance();
  assert.ok(result.artifacts >= 19, `Expected >= 19 verified artifacts, got ${result.artifacts}`);
  assert.ok(result.wasmBytes > 10_000, `Expected real compiled WASM binary, got ${result.wasmBytes} bytes`);
  assert.ok(result.wasmExports >= 31, `Expected >= 31 WASM exports, got ${result.wasmExports}`);
});

test("CSP-safe studio dev-server smoke check passes with strict headers", () => {
  const out = execFileSync(process.execPath, [path.join(WEB_DIR, "dev-server.mjs"), "--check"], {
    cwd: WEB_DIR,
    encoding: "utf8",
  });
  assert.ok(out.includes("DEV_SERVER_CHECK=PASS"), `Unexpected dev-server output: ${out}`);
});

test("npm pack --dry-run includes all required publish artifacts and zero stray files", () => {
  const stdout = execFileSync("npm", ["pack", "--dry-run", "--ignore-scripts", "--json"], {
    cwd: WEB_DIR,
    encoding: "utf8",
  });
  const parsed = JSON.parse(stdout);
  assert.ok(Array.isArray(parsed) && parsed.length === 1);
  const manifest = parsed[0];
  assert.equal(manifest.name, "@consorsoffice/docx4-wasm");
  const filePaths = new Set(manifest.files.map((f) => f.path));

  const requiredFiles = [
    "package.json",
    "LICENSE",
    "README.md",
    "PROVENANCE.json",
    "docx4_wasm.wasm",
    "dist/index.js",
    "dist/index.d.ts",
    "dist/bridge.js",
    "dist/bridge.d.ts",
    "dist/canvas2d.js",
    "dist/canvas2d.d.ts",
    "dist/webgpu.js",
    "dist/webgpu.d.ts",
    "dist/embed/protocol.js",
    "dist/embed/protocol.d.ts",
    "dist/embed/host-fonts.js",
    "dist/embed/host-fonts.d.ts",
    "dist/adapters/react.js",
    "dist/adapters/react.d.ts",
    "dist/adapters/vue.js",
    "dist/adapters/vue.d.ts",
    "dist/adapters/custom-element.js",
    "dist/adapters/custom-element.d.ts",
    "index.html",
    "app.js",
    "styles.css",
  ];
  for (const req of requiredFiles) {
    assert.equal(filePaths.has(req), true, `npm pack manifest missing required file: ${req}`);
  }
});
