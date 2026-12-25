// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Fail-Closed PROVENANCE.json, CSP dev-server, and private local studio bundle verification.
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
  assert.ok(result.wasmExports >= 32, `Expected >= 32 WASM exports, got ${result.wasmExports}`);
});

test("CSP-safe studio dev-server smoke check passes with strict headers", () => {
  const out = execFileSync(process.execPath, [path.join(WEB_DIR, "dev-server.mjs"), "--check"], {
    cwd: WEB_DIR,
    encoding: "utf8",
  });
  assert.ok(out.includes("DEV_SERVER_CHECK=PASS"), `Unexpected dev-server output: ${out}`);
});

test("web/package.json stays private and all local studio/SDK artifacts exist", () => {
  const pkg = JSON.parse(fs.readFileSync(path.join(WEB_DIR, "package.json"), "utf8"));
  assert.equal(pkg.name, "docx4-web");
  assert.equal(pkg.private, true);
  assert.equal(pkg.publishConfig, undefined);
  assert.equal(pkg.scripts?.["pack:check"], undefined);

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
    assert.equal(
      fs.existsSync(path.join(WEB_DIR, req)),
      true,
      `local web studio missing required artifact: ${req}`,
    );
  }
});
