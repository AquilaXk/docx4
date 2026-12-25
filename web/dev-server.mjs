#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Pure Node ESM HTTP dev server for the CSP-safe `docx4` browser studio.
 * Serves COOP/COEP + strict CSP headers and `application/wasm` MIME type.
 * Supports `--check` for automated non-interactive smoke verification.
 */

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = __dirname;
const ASSETS_FONTS_DIR = path.resolve(WEB_DIR, "..", "assets", "fonts");

export const STUDIO_CSP =
  "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; font-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'self'";

const MIME_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".ttf": "font/ttf",
  ".otf": "font/otf",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".d.ts": "text/plain; charset=utf-8",
};

function getMimeType(filePath) {
  if (filePath.endsWith(".d.ts")) {
    return MIME_TYPES[".d.ts"];
  }
  return MIME_TYPES[path.extname(filePath).toLowerCase()] ?? "application/octet-stream";
}

function setSecurityHeaders(res) {
  res.setHeader("Content-Security-Policy", STUDIO_CSP);
  res.setHeader("Cross-Origin-Opener-Policy", "same-origin");
  res.setHeader("Cross-Origin-Embedder-Policy", "require-corp");
  res.setHeader("Cross-Origin-Resource-Policy", "same-origin");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.setHeader("Cache-Control", "no-store");
}

function resolveRequestFile(urlPath) {
  const decoded = decodeURIComponent(urlPath.split("?")[0] || "/");
  const normalized = decoded === "/" ? "/index.html" : decoded;

  // Optional read-only access to bundled OFL Carlito fonts for local studio demo.
  if (normalized.startsWith("/assets/fonts/")) {
    const fontRel = normalized.slice("/assets/fonts/".length);
    const full = path.resolve(ASSETS_FONTS_DIR, fontRel);
    if (!full.startsWith(ASSETS_FONTS_DIR + path.sep)) {
      return null;
    }
    return full;
  }

  const rel = normalized.replace(/^\/+/, "");
  const full = path.resolve(WEB_DIR, rel);
  if (full !== WEB_DIR && !full.startsWith(WEB_DIR + path.sep)) {
    return null;
  }
  return full;
}

export function createStudioServer() {
  return http.createServer((req, res) => {
    setSecurityHeaders(res);
    if (req.method !== "GET" && req.method !== "HEAD") {
      res.writeHead(405, { "Content-Type": "text/plain; charset=utf-8" });
      res.end("Method Not Allowed");
      return;
    }
    let filePath = null;
    try {
      filePath = resolveRequestFile(req.url ?? "/");
    } catch {
      res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
      res.end("Bad Request");
      return;
    }
    if (!filePath || !fs.existsSync(filePath) || !fs.statSync(filePath).isFile()) {
      res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
      res.end("Not Found");
      return;
    }
    const contentType = getMimeType(filePath);
    const data = fs.readFileSync(filePath);
    res.writeHead(200, {
      "Content-Type": contentType,
      "Content-Length": String(data.byteLength),
    });
    if (req.method === "HEAD") {
      res.end();
      return;
    }
    res.end(data);
  });
}

async function runSmokeCheck() {
  const server = createStudioServer();
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  if (!addr || typeof addr === "string") {
    server.close();
    throw new Error("Failed to bind ephemeral port for dev-server smoke check");
  }
  const baseUrl = `http://127.0.0.1:${addr.port}`;
  try {
    const routes = ["/index.html", "/app.js", "/styles.css", "/dist/index.js"];
    for (const route of routes) {
      const resp = await fetch(`${baseUrl}${route}`);
      if (resp.status !== 200) {
        throw new Error(`Expected 200 for ${route}, got ${resp.status}`);
      }
      const csp = resp.headers.get("content-security-policy") ?? "";
      const coop = resp.headers.get("cross-origin-opener-policy") ?? "";
      const coep = resp.headers.get("cross-origin-embedder-policy") ?? "";
      if (!csp.includes("wasm-unsafe-eval") || coop !== "same-origin" || coep !== "require-corp") {
        throw new Error(`Missing required security headers on ${route}`);
      }
    }
    const html = await (await fetch(`${baseUrl}/index.html`)).text();
    const inlineScript = [...html.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/gi)].some(
      (m) => m[1].trim().length > 0,
    );
    if (inlineScript || /<style[\s>]/i.test(html) || /https?:\/\//i.test(html)) {
      throw new Error("CSP audit failed: inline script/style or external URL detected in index.html");
    }
    process.stdout.write(`DEV_SERVER_CHECK=PASS routes=${routes.length} csp=strict coop_coep=enabled\n`);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.includes("--check")) {
    runSmokeCheck().catch((err) => {
      process.stderr.write(
        `DEV_SERVER_CHECK=FAIL ${err instanceof Error ? err.message : String(err)}\n`,
      );
      process.exit(1);
    });
  } else {
    const port = Number.parseInt(process.env.PORT ?? "4174", 10) || 4174;
    const host = process.env.HOST ?? "127.0.0.1";
    const server = createStudioServer();
    server.listen(port, host, () => {
      process.stdout.write(`docx4 studio dev server listening on http://${host}:${port}\n`);
    });
  }
}
