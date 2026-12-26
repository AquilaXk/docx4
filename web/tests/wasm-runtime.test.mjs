// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * End-to-end Node WASM runtime tests for `docx4-web`:
 *  - ABI v1 initialization, clock & CSPRNG seeding, multi-session handles
 *  - Bundled OFL Carlito font registration (`docx4_register_font_bytes`)
 *  - Real `.docx` & `.doc` corpus loading, editing, undo/redo, export round-trip
 *  - 100.000% 0-LSB pixel parity: Native CLI PNG RGBA8 == WASM RGBA8 (skip-never!)
 */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

import { DOCX4_ABI_VERSION, Docx4WasmBridge } from "../dist/index.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, "..");
const ROOT_DIR = path.resolve(WEB_DIR, "..");
const WASM_PATH = path.join(WEB_DIR, "docx4_wasm.wasm");
const FONTS_DIR = path.join(ROOT_DIR, "assets", "fonts");

/**
 * Minimal pure-Node PNG decoder (8-bit RGB/RGBA, standard zlib IDAT, filters 0..4)
 * for exact 0-LSB native PNG vs WASM RGBA8 verification with zero external deps.
 */
function decodePngToRgba8(pngBuf) {
  const sig = [137, 80, 78, 71, 13, 10, 26, 10];
  for (let i = 0; i < 8; i += 1) {
    if (pngBuf[i] !== sig[i]) {
      throw new Error("Invalid PNG signature");
    }
  }
  let offset = 8;
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  const idatChunks = [];

  while (offset + 8 <= pngBuf.byteLength) {
    const length = pngBuf.readUInt32BE(offset);
    const type = pngBuf.toString("ascii", offset + 4, offset + 8);
    const dataStart = offset + 8;
    const dataEnd = dataStart + length;
    if (type === "IHDR") {
      width = pngBuf.readUInt32BE(dataStart);
      height = pngBuf.readUInt32BE(dataStart + 4);
      bitDepth = pngBuf[dataStart + 8];
      colorType = pngBuf[dataStart + 9];
    } else if (type === "IDAT") {
      idatChunks.push(pngBuf.subarray(dataStart, dataEnd));
    } else if (type === "IEND") {
      break;
    }
    offset = dataEnd + 4;
  }

  if (bitDepth !== 8 || (colorType !== 6 && colorType !== 2)) {
    throw new Error(`Unsupported PNG format: bitDepth=${bitDepth}, colorType=${colorType}`);
  }
  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  const inflated = zlib.inflateSync(Buffer.concat(idatChunks));
  const raw = new Uint8Array(height * stride);

  function paeth(a, b, c) {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    if (pa <= pb && pa <= pc) return a;
    if (pb <= pc) return b;
    return c;
  }

  let src = 0;
  for (let y = 0; y < height; y += 1) {
    const filter = inflated[src++];
    const rowOff = y * stride;
    const prevOff = (y - 1) * stride;
    for (let x = 0; x < stride; x += 1) {
      const val = inflated[src++];
      const a = x >= bpp ? raw[rowOff + x - bpp] : 0;
      const b = y > 0 ? raw[prevOff + x] : 0;
      const c = y > 0 && x >= bpp ? raw[prevOff + x - bpp] : 0;
      let recon = val;
      if (filter === 1) recon = (val + a) & 0xff;
      else if (filter === 2) recon = (val + b) & 0xff;
      else if (filter === 3) recon = (val + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) recon = (val + paeth(a, b, c)) & 0xff;
      else if (filter !== 0) throw new Error(`Unsupported PNG filter: ${filter}`);
      raw[rowOff + x] = recon;
    }
  }

  if (bpp === 4) {
    return { width, height, rgba: raw };
  }
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0, j = 0; i < raw.length; i += 3, j += 4) {
    rgba[j] = raw[i];
    rgba[j + 1] = raw[i + 1];
    rgba[j + 2] = raw[i + 2];
    rgba[j + 3] = 255;
  }
  return { width, height, rgba };
}

function registerBundledFonts(bridge, includeOsHostFonts = false) {
  bridge.clearFonts();
  const pairs = [
    ["latin-regular", "Carlito-Regular.ttf"],
    ["latin-bold", "Carlito-Bold.ttf"],
    ["latin-italic", "Carlito-Italic.ttf"],
    ["latin-bold-italic", "Carlito-BoldItalic.ttf"],
  ];
  for (const [family, fileName] of pairs) {
    const raw = fs.readFileSync(path.join(FONTS_DIR, fileName));
    bridge.registerFontBytes(family, raw, 0);
  }
  if (includeOsHostFonts) {
    const searchDirs = [
      FONTS_DIR,
      "/usr/share/fonts/truetype/crosextra",
      "/usr/share/fonts/truetype/liberation2",
      "/usr/share/fonts/truetype/liberation",
      "/usr/share/fonts/opentype/noto",
      "/usr/share/fonts/truetype/noto",
    ];
    const extraSlots = [
      ["__serif_reg", "LiberationSerif-Regular.ttf", ["/System/Library/Fonts/Supplemental/Times New Roman.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"]],
      ["__serif_bold", "LiberationSerif-Bold.ttf", ["/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf"]],
      ["__serif_italic", "LiberationSerif-Italic.ttf", ["/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Italic.ttf"]],
      ["__serif_bold_italic", "LiberationSerif-BoldItalic.ttf", ["/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif-BoldItalic.ttf"]],
      ["__cambria_reg", "Caladea-Regular.ttf", ["/System/Library/Fonts/Supplemental/Georgia.ttf", "/System/Library/Fonts/Supplemental/Times New Roman.ttf"]],
      ["__cambria_bold", "Caladea-Bold.ttf", ["/System/Library/Fonts/Supplemental/Georgia Bold.ttf", "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf"]],
      ["__cambria_italic", "Caladea-Italic.ttf", ["/System/Library/Fonts/Supplemental/Georgia Italic.ttf", "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf"]],
      ["__cambria_bold_italic", "Caladea-BoldItalic.ttf", ["/System/Library/Fonts/Supplemental/Georgia Bold Italic.ttf", "/System/Library/Fonts/Supplemental/Times New Roman Bold Italic.ttf"]],
      ["__sans_reg", "LiberationSans-Regular.ttf", ["/System/Library/Fonts/Supplemental/Arial.ttf"]],
      ["__sans_bold", "LiberationSans-Bold.ttf", ["/System/Library/Fonts/Supplemental/Arial Bold.ttf"]],
      ["__mono_reg", "LiberationMono-Regular.ttf", ["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", "/System/Library/Fonts/Supplemental/Courier New.ttf"]],
      ["__mono_bold", "LiberationMono-Bold.ttf", ["/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf", "/System/Library/Fonts/Supplemental/Courier New Bold.ttf"]],
    ];
    for (const [slotKey, primaryFile, fallbacks] of extraSlots) {
      const cands = [...searchDirs.map((d) => path.join(d, primaryFile)), ...fallbacks];
      for (const p of cands) {
        if (fs.existsSync(p)) {
          bridge.registerFontBytes(slotKey, fs.readFileSync(p), 0);
          break;
        }
      }
    }
    const cjkRegCands = [
      ...searchDirs.flatMap((d) => [
        [path.join(d, "NotoSansKR-Regular.ttf"), 0],
        [path.join(d, "NotoSansKR-Regular.otf"), 0],
        [path.join(d, "NotoSansCJK-Regular.ttc"), 1],
      ]),
      ["/System/Library/Fonts/AppleSDGothicNeo.ttc", 0],
    ];
    for (const [p, idx] of cjkRegCands) {
      if (fs.existsSync(p)) {
        bridge.registerFontBytes("east-asia-regular", fs.readFileSync(p), idx);
        break;
      }
    }
    const cjkBoldCands = [
      ...searchDirs.flatMap((d) => [
        [path.join(d, "NotoSansKR-Bold.ttf"), 0],
        [path.join(d, "NotoSansKR-Bold.otf"), 0],
        [path.join(d, "NotoSansCJK-Bold.ttc"), 1],
      ]),
      ["/System/Library/Fonts/AppleSDGothicNeo.ttc", 2],
    ];
    for (const [p, idx] of cjkBoldCands) {
      if (fs.existsSync(p)) {
        bridge.registerFontBytes("east-asia-bold", fs.readFileSync(p), idx);
        break;
      }
    }
  }
}

function locateNativeCliBinary() {
  const targetDir = process.env.CARGO_TARGET_DIR;
  const candidates = [
    process.env.DOCX4_CLI_BIN,
    targetDir ? path.join(targetDir, "release", "docx4") : null,
    targetDir ? path.join(targetDir, "debug", "docx4") : null,
    path.join(ROOT_DIR, "target", "release", "docx4"),
    path.join(ROOT_DIR, "target", "debug", "docx4"),
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}

test("WASM runtime: ABI init, font registration, real .docx/.doc corpus load, edit, undo/redo, exports", async () => {
  assert.equal(fs.existsSync(WASM_PATH), true, `Missing compiled WASM binary at ${WASM_PATH}`);
  const bridge = await Docx4WasmBridge.load(WASM_PATH);
  assert.equal(bridge.abiVersion, DOCX4_ABI_VERSION);

  registerBundledFonts(bridge, false);
  assert.ok(bridge.fontCount() >= 4, `Expected >=4 registered fonts, got ${bridge.fontCount()}`);

  // 1. Real .docx corpus samples
  const docxSamples = [
    path.join(ROOT_DIR, "artifacts", "docx4_phase5_reference.docx"),
    path.join(ROOT_DIR, "tests", "corpus", "word_real_samples", "spec_tbl-props.docx"),
    path.join(ROOT_DIR, "tests", "corpus", "poi_word_samples", "61745.docx"),
  ];
  for (const samplePath of docxSamples) {
    const bytes = fs.readFileSync(samplePath);
    assert.equal(bridge.verifyBytes(bytes), true, `verifyBytes must pass for ${path.basename(samplePath)}`);
    const session = bridge.openBytes(bytes);
    try {
      const pages = session.pageCount();
      assert.ok(pages >= 1, `${path.basename(samplePath)} must have >= 1 page`);
      const frame = session.renderPageRgba(0, 96);
      assert.ok(frame.width > 100 && frame.height > 100);
      assert.equal(frame.rgba.byteLength, frame.width * frame.height * 4);
      const state = session.getState();
      assert.equal(state.pageCount, pages);
      assert.equal(state.dirty, false);
    } finally {
      session.close();
    }
  }

  // 2. Real legacy binary .doc sample from apache_poi_doc
  const docPath = path.join(ROOT_DIR, "tests", "corpus", "apache_poi_doc", "47304.doc");
  assert.equal(fs.existsSync(docPath), true, `Missing legacy .doc corpus fixture: ${docPath}`);
  const docBytes = fs.readFileSync(docPath);
  const docSession = bridge.openBytes(docBytes);
  try {
    assert.ok(docSession.pageCount() >= 1);
    const frame = docSession.renderPageRgba(0, 96);
    assert.ok(frame.width > 100 && frame.height > 100);
    const paras = docSession.readParagraphRange(0, 20);
    assert.ok(Array.isArray(paras) && paras.length >= 1);
  } finally {
    docSession.close();
  }

  // 3. Reject invalid bytes Fail-Closed
  assert.equal(bridge.verifyBytes(new Uint8Array([0, 1, 2, 3, 4, 5])), false);

  // 3b. Built-in showcase sample via bridge.createSample()
  const sampleSession = bridge.createSample();
  try {
    assert.ok(sampleSession.pageCount() >= 1);
    const sampleFrame = sampleSession.renderPageRgba(0, 96);
    assert.ok(sampleFrame.width > 100 && sampleFrame.height > 100);
    const sampleParas = sampleSession.readParagraphRange(0, 20);
    assert.ok(sampleParas.some((p) => p.text.includes("docx4 Engineering Showcase Report")));
    const sampleBytes = sampleSession.exportDocx();
    assert.equal(bridge.verifyBytes(sampleBytes), true);
  } finally {
    sampleSession.close();
  }

  // 4. Blank session editing, undo/redo, copilot edits, mark_saved, and all 4 export formats
  const editSession = bridge.createBlank();
  try {
    const rev1 = editSession.appendParagraph("docx4 WASM Engine Verification");
    assert.ok(rev1 >= 1);
    const rev2 = editSession.setBold(true, 0);
    assert.ok(rev2 >= rev1);
    editSession.setItalic(true, 0);
    editSession.setFontSize(14, 0);
    editSession.setCaret(0, 5);
    editSession.insertText(" [v1]", 0, 5);

    const dirtyState = editSession.getState();
    assert.equal(dirtyState.dirty, true);
    assert.equal(dirtyState.canUndo, true);
    assert.ok(dirtyState.paragraphCount >= 1);

    assert.equal(editSession.undo(), true);
    assert.equal(editSession.getState().canRedo, true);
    assert.equal(editSession.redo(), true);

    const parasBefore = editSession.readParagraphRange(0, 10);
    assert.ok(parasBefore.length >= 1);

    editSession.applyCopilotEdits([{ index: 0, text: "Copilot Updated Paragraph" }]);
    const parasAfter = editSession.readParagraphRange(0, 10);
    assert.ok(
      parasAfter.some((p) => p.text.includes("Copilot Updated Paragraph")),
      "applyCopilotEdits must update paragraph text",
    );

    editSession.markSaved();
    assert.equal(editSession.getState().dirty, false);

    // Export DOCX & verify round-trip
    const exportedDocx = editSession.exportDocx();
    assert.ok(exportedDocx.byteLength > 200);
    assert.equal(exportedDocx[0], 0x50); // 'P'
    assert.equal(exportedDocx[1], 0x4b); // 'K'
    assert.equal(bridge.verifyBytes(exportedDocx), true);

    // Export PDF
    const exportedPdf = editSession.exportPdf();
    const pdfHead = new TextDecoder().decode(exportedPdf.subarray(0, 5));
    const pdfTail = new TextDecoder().decode(exportedPdf.subarray(Math.max(0, exportedPdf.byteLength - 32)));
    assert.equal(pdfHead, "%PDF-");
    assert.ok(pdfTail.includes("%%EOF"));

    // Export HTML & Markdown
    const html = editSession.exportHtml();
    assert.ok(html.includes("<") && html.includes("Copilot Updated Paragraph"));
    const md = editSession.exportMarkdown();
    assert.ok(md.includes("Copilot Updated Paragraph"));

    // Verify getCaretRect returns real proportional layout coordinates (not linear 6.5*offset)
    editSession.execCommand({ op: "replace_paragraph", paragraph: 0, text: "WWWWWWWWWW" });
    editSession.execCommand({ op: "replace_paragraph", paragraph: 1, text: "iiiiiiiiii" });
    editSession.execCommand({ op: "set_caret", paragraph: 0, offset: 0 });
    const c0 = editSession.getState().caret;
    editSession.execCommand({ op: "set_caret", paragraph: 0, offset: 10 });
    const cW = editSession.getState().caret;
    editSession.execCommand({ op: "set_caret", paragraph: 1, offset: 10 });
    const cI = editSession.getState().caret;
    assert.ok(cW.x > c0.x + 40, `10 W advance should exceed 40pt: ${cW.x} vs ${c0.x}`);
    assert.ok(cI.x > c0.x, `10 i advance should exceed margin: ${cI.x} vs ${c0.x}`);
    assert.ok(
      cW.x > cI.x + 15,
      `proportional layout must place 10 'W's (${cW.x}) well right of 10 'i's (${cI.x})`,
    );
    assert.ok(cI.y > c0.y + 5, `paragraph 1 (${cI.y}) must sit below paragraph 0 (${c0.y})`);
  } finally {
    editSession.close();
  }
});

test("0-LSB pixel parity: Native CLI PNG RGBA8 == WASM RGBA8 on real .docx page (skip-never)", async () => {
  assert.equal(fs.existsSync(WASM_PATH), true, `Missing compiled WASM binary at ${WASM_PATH}`);
  const cliBin = locateNativeCliBinary();
  assert.ok(
    cliBin !== null,
    "Native docx4 CLI binary is required for 0-LSB parity check (build target/release/docx4 or target/debug/docx4)",
  );

  const bridge = await Docx4WasmBridge.load(WASM_PATH);
  registerBundledFonts(bridge, true);

  const parityDocs = [
    path.join(ROOT_DIR, "artifacts", "docx4_phase5_reference.docx"),
    path.join(ROOT_DIR, "tests", "corpus", "word_real_samples", "spec_tbl-props.docx"),
  ];
  const dpi = 150;

  for (const docPath of parityDocs) {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "docx4-wasm-parity-"));
    try {
      execFileSync(cliBin, ["render", docPath, tmpDir, "--dpi", String(dpi), "--threads", "1"], {
        cwd: ROOT_DIR,
        env: { ...process.env, DOCX4_FONT_DIR: FONTS_DIR },
        stdio: "pipe",
      });
      const nativePngPath = path.join(tmpDir, "page_001.png");
      assert.equal(fs.existsSync(nativePngPath), true, `CLI did not emit ${nativePngPath}`);
      const nativeImg = decodePngToRgba8(fs.readFileSync(nativePngPath));

      const rawDoc = fs.readFileSync(docPath);
      const session = bridge.openBytes(rawDoc);
      try {
        const wasmFrame = session.renderPageRgba(0, dpi);
        assert.equal(
          wasmFrame.width,
          nativeImg.width,
          `Width mismatch on ${path.basename(docPath)}: wasm=${wasmFrame.width} native=${nativeImg.width}`,
        );
        assert.equal(
          wasmFrame.height,
          nativeImg.height,
          `Height mismatch on ${path.basename(docPath)}: wasm=${wasmFrame.height} native=${nativeImg.height}`,
        );

        let diffPixels = 0;
        let maxChannelDiff = 0;
        let firstDiff = "";
        const totalPixels = nativeImg.width * nativeImg.height;
        for (let p = 0; p < totalPixels; p += 1) {
          const i = p * 4;
          const dr = Math.abs(wasmFrame.rgba[i] - nativeImg.rgba[i]);
          const dg = Math.abs(wasmFrame.rgba[i + 1] - nativeImg.rgba[i + 1]);
          const db = Math.abs(wasmFrame.rgba[i + 2] - nativeImg.rgba[i + 2]);
          const da = Math.abs(wasmFrame.rgba[i + 3] - nativeImg.rgba[i + 3]);
          const m = Math.max(dr, dg, db, da);
          if (m > 0) {
            diffPixels += 1;
            if (m > maxChannelDiff) maxChannelDiff = m;
            if (!firstDiff) {
              const x = p % nativeImg.width;
              const y = Math.floor(p / nativeImg.width);
              firstDiff = `(${x},${y}) wasm=[${wasmFrame.rgba[i]},${wasmFrame.rgba[i + 1]},${wasmFrame.rgba[i + 2]},${wasmFrame.rgba[i + 3]}] native=[${nativeImg.rgba[i]},${nativeImg.rgba[i + 1]},${nativeImg.rgba[i + 2]},${nativeImg.rgba[i + 3]}]`;
            }
          }
        }

        assert.equal(
          diffPixels,
          0,
          `0-LSB parity failed on ${path.basename(docPath)}: ${diffPixels}/${totalPixels} pixels differ (maxDiff=${maxChannelDiff}, first=${firstDiff})`,
        );
      } finally {
        session.close();
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
});
