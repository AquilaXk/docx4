// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Full Host Office Shell Embed Contract (`MessageChannel` / `MessagePort`) RPC end-to-end tests:
 *  - `docx4-connect` handshake & origin validation
 *  - `ready`, `loadFile` (transferable ArrayBuffer + >64 MiB Fail-Closed rejection)
 *  - `createBlankDocument`, `exportDocx/Pdf/Html/Markdown`, `verifyBytes`
 *  - `getDocumentState`, `notifySaved`, `getPrintPages`
 *  - `chrome.set`, `automation.execute`, `setShellContext`, `setDragOver`
 *  - `getCaretRect`, `readParagraphRange`, `applyCopilotEdits`
 *  - `host-fonts-v1` (`shell_fonts` list & read over MessagePort)
 *  - `shell_shortcut`, `shell_command`, `document-change-events-v1`
 */

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  Canvas2dPageRenderer,
  DOCX4_MAX_DOCUMENT_BYTES,
  Docx4EmbedClient,
  Docx4EmbedHost,
  Docx4ViewerElement,
  Docx4WasmBridge,
  EMBED_CAPABILITIES,
  EMBED_PROTOCOL_VERSION,
  WebGpuPageRenderer,
  createDocx4ViewerComponent,
  createDocx4VueComponent,
  isConnectMessage,
  isUsableParentOrigin,
} from "../dist/index.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_DIR = path.resolve(__dirname, "..");
const ROOT_DIR = path.resolve(WEB_DIR, "..");
const WASM_PATH = path.join(WEB_DIR, "docx4_wasm.wasm");
const FONTS_DIR = path.join(ROOT_DIR, "assets", "fonts");

test("Host office shell handshake guards and origin checks", () => {
  const connect = Docx4EmbedClient.createConnectMessage("sess-001");
  assert.equal(connect.type, "docx4-connect");
  assert.equal(connect.version, EMBED_PROTOCOL_VERSION);
  assert.equal(isConnectMessage(connect), true);
  assert.equal(isConnectMessage({ ...connect, version: 99 }), false);
  assert.equal(isConnectMessage({ ...connect, capabilities: [] }), false);
  assert.ok(EMBED_CAPABILITIES.includes("host-fonts-v1"));
  assert.ok(EMBED_CAPABILITIES.includes("document-change-events-v1"));

  assert.equal(isUsableParentOrigin("https://consors.local"), true);
  assert.equal(isUsableParentOrigin("http://tauri.localhost"), true);
  assert.equal(isUsableParentOrigin("tauri://localhost"), true);
  assert.equal(isUsableParentOrigin("null"), false);
  assert.equal(isUsableParentOrigin("javascript:alert(1)"), false);
});

test("Host office shell MessagePort RPC end-to-end with host-fonts-v1 and 64 MiB Fail-Closed guard", async () => {
  assert.equal(fs.existsSync(WASM_PATH), true, `Missing compiled WASM binary at ${WASM_PATH}`);
  const bridge = await Docx4WasmBridge.load(WASM_PATH);
  bridge.clearFonts();

  const channel = new MessageChannel();
  const sessionId = "consors-e2e-session-1";
  const events = [];
  let chromeObserved = null;
  let shellContextObserved = null;
  let dragOverObserved = false;

  const client = new Docx4EmbedClient(channel.port1, sessionId);
  const readyPromise = new Promise((resolve) => {
    const off = client.onEvent("ready", (payload) => {
      off();
      resolve(payload);
    });
  });
  client.onEvent("*", (evt) => {
    events.push(evt);
  });

  const fontFiles = [
    { id: "face-regular", family: "latin-regular", file: "Carlito-Regular.ttf", weight: 400, style: "normal" },
    { id: "face-bold", family: "latin-bold", file: "Carlito-Bold.ttf", weight: 700, style: "normal" },
  ];
  const unsubFonts = client.attachHostFontResponder({
    list() {
      return {
        revision: "fonts-rev-1",
        faces: fontFiles.map(({ id, family, weight, style }) => ({ id, family, weight, style })),
      };
    },
    read(faceId, revision) {
      assert.equal(revision, "fonts-rev-1");
      const found = fontFiles.find((f) => f.id === faceId);
      assert.ok(found, `Unknown font face requested: ${faceId}`);
      const raw = fs.readFileSync(path.join(FONTS_DIR, found.file));
      const copy = new Uint8Array(raw.byteLength);
      copy.set(raw);
      return { bytes: copy.buffer, faceIndex: 0 };
    },
  });

  const host = new Docx4EmbedHost(bridge, channel.port2, sessionId, {
    onChromeChange(chrome) {
      chromeObserved = chrome;
    },
    onShellContextChange(ctx) {
      shellContextObserved = ctx;
    },
    onDragOverChange(active) {
      dragOverObserved = active;
    },
  });

  try {
    // 1. ready event & RPC
    const readyEvent = await readyPromise;
    assert.equal(readyEvent.protocolVersion, 1);
    assert.equal(readyEvent.maxFileBytes, DOCX4_MAX_DOCUMENT_BYTES);
    const readyRpc = await client.request("ready");
    assert.equal(readyRpc.ready, true);

    // 2. host-fonts-v1 over MessagePort (shell_fonts list + read + transferable ArrayBuffer)
    const fontSync = await client.request("enableHostFonts", { registerBrowserFontFace: false });
    assert.equal(fontSync.revision, "fonts-rev-1");
    assert.equal(fontSync.registeredCount, 2);
    assert.ok(bridge.fontCount() >= 2);

    // 3. loadFile > 64 MiB Fail-Closed rejection
    const oversized = new ArrayBuffer(DOCX4_MAX_DOCUMENT_BYTES + 1);
    await assert.rejects(
      () => client.request("loadFile", { bytes: oversized }, [oversized]),
      (err) => err.code === "FILE_TOO_LARGE",
    );

    // 4. loadFile real .docx via transferable ArrayBuffer
    const sampleRaw = fs.readFileSync(
      path.join(ROOT_DIR, "tests", "corpus", "word_real_samples", "spec_tbl-props.docx"),
    );
    const transferBuf = new ArrayBuffer(sampleRaw.byteLength);
    new Uint8Array(transferBuf).set(sampleRaw);
    const loadedState = await client.request("loadFile", { bytes: transferBuf }, [transferBuf]);
    assert.equal(transferBuf.byteLength, 0, "loadFile ArrayBuffer must be detached after transfer");
    assert.ok(loadedState.pageCount >= 1);
    assert.equal(loadedState.dirty, false);

    // 5. verifyBytes
    const validBuf = new ArrayBuffer(sampleRaw.byteLength);
    new Uint8Array(validBuf).set(sampleRaw);
    const verifyOk = await client.request("verifyBytes", { bytes: validBuf }, [validBuf]);
    assert.equal(verifyOk.valid, true);

    const bogusBuf = new Uint8Array([1, 2, 3, 4]).buffer;
    const verifyBad = await client.request("verifyBytes", { bytes: bogusBuf }, [bogusBuf]);
    assert.equal(verifyBad.valid, false);

    // 6. getPrintPages (transferable RGBA8 bitmaps)
    const printResult = await client.request("getPrintPages", { startPage: 0, count: 1, dpi: 96 });
    assert.equal(printResult.pageCount, loadedState.pageCount);
    assert.equal(printResult.pages.length, 1);
    assert.ok(printResult.pages[0].rgba instanceof ArrayBuffer);
    assert.equal(
      printResult.pages[0].rgba.byteLength,
      printResult.pages[0].width * printResult.pages[0].height * 4,
    );

    // 7. createBlankDocument + automation.execute + document-change-events-v1
    const blankState = await client.request("createBlankDocument");
    assert.ok(blankState.pageCount >= 1);

    const execRes = await client.request("automation.execute", {
      op: "append_paragraph",
      text: "Hello Host Shell RPC",
    });
    assert.equal(execRes.state.dirty, true);

    const stateCheck = await client.request("getDocumentState");
    assert.equal(stateCheck.dirty, true);
    assert.equal(stateCheck.canUndo, true);

    // 8. getCaretRect + readParagraphRange + applyCopilotEdits
    const caret = await client.request("getCaretRect");
    assert.equal(typeof caret.paragraph, "number");
    assert.equal(typeof caret.x, "number");
    assert.equal(typeof caret.y, "number");

    const paraRes = await client.request("readParagraphRange", { start: 0, count: 10 });
    assert.ok(Array.isArray(paraRes.paragraphs) && paraRes.paragraphs.length >= 1);

    const copilotRes = await client.request("applyCopilotEdits", {
      edits: [{ index: 0, text: "Edited by Host Shell Copilot" }],
    });
    assert.equal(copilotRes.state.dirty, true);

    // 9. notifySaved
    const savedState = await client.request("notifySaved");
    assert.equal(savedState.dirty, false);

    // 10. All 4 exports over MessagePort
    const expDocx = await client.request("exportDocx");
    assert.ok(expDocx.bytes instanceof ArrayBuffer && expDocx.bytes.byteLength > 200);
    const expPdf = await client.request("exportPdf");
    assert.ok(expPdf.bytes instanceof ArrayBuffer && expPdf.bytes.byteLength > 200);
    const expHtml = await client.request("exportHtml");
    assert.ok(typeof expHtml.html === "string" && expHtml.html.includes("Edited by Host Shell Copilot"));
    const expMd = await client.request("exportMarkdown");
    assert.ok(typeof expMd.markdown === "string" && expMd.markdown.includes("Edited by Host Shell Copilot"));

    // 11. chrome.set, setShellContext, setDragOver
    const chromeRes = await client.request("chrome.set", { toolbarVisible: false, readOnly: true });
    assert.equal(chromeRes.toolbarVisible, false);
    assert.equal(chromeObserved.readOnly, true);

    const ctxRes = await client.request("setShellContext", {
      theme: "dark",
      locale: "ko-KR",
      recentDocuments: [{ id: "d1", title: "Spec.docx" }],
    });
    assert.equal(ctxRes.theme, "dark");
    assert.equal(shellContextObserved.locale, "ko-KR");

    const dragRes = await client.request("setDragOver", { active: true });
    assert.equal(dragRes.active, true);
    assert.equal(dragOverObserved, true);

    // 12. shell_shortcut & shell_command
    const shortcutRes = await client.request("shell_shortcut", { key: "s", metaKey: true });
    assert.equal(shortcutRes.handled, true);
    const cmdRes = await client.request("shell_command", { command: "file.save" });
    assert.equal(cmdRes.handled, true);

    // Verify document-change-events-v1, shell_shortcut, shell_command events arrived
    assert.ok(
      events.some(
        (e) => e.event === "document-change" && e.payload?.reason === "document-change-events-v1",
      ),
      "Expected document-change-events-v1 event",
    );
    assert.ok(
      events.some((e) => e.event === "shell_shortcut" && e.payload?.key === "s"),
      "Expected shell_shortcut event",
    );
    assert.ok(
      events.some((e) => e.event === "shell_command" && e.payload?.command === "file.save"),
      "Expected shell_command event",
    );
  } finally {
    unsubFonts();
    host.dispose();
    client.dispose();
    channel.port1.close();
    channel.port2.close();
  }
});

test("Canvas2D, WebGPU fallback, React, Vue, and Custom Element adapters instantiate cleanly", async () => {
  // Minimal mock Canvas2D surface to verify zero-copy blit path in Node
  let putCalls = 0;
  let fillRectCalls = 0;
  const mockCanvas = {
    width: 0,
    height: 0,
    style: { width: "", height: "" },
    getContext(kind) {
      if (kind !== "2d") return null;
      return {
        createImageData(w, h) {
          return { width: w, height: h, data: new Uint8ClampedArray(w * h * 4) };
        },
        putImageData() {
          putCalls += 1;
        },
        save() {},
        restore() {},
        fillRect() {
          fillRectCalls += 1;
        },
        clearRect() {},
        fillStyle: "",
      };
    },
  };

  const c2d = new Canvas2dPageRenderer(mockCanvas, { dpr: 2, zoom: 1.5 });
  const rgba = new Uint8ClampedArray(64 * 32 * 4);
  const vp = c2d.present(
    { pageIndex: 0, dpi: 150, width: 64, height: 32, byteLength: rgba.byteLength, rgba, copyRgba: () => rgba.slice() },
    { paragraph: 0, offset: 0, x: 10, y: 12, height: 14, page: 0 },
  );
  assert.equal(putCalls, 1);
  assert.equal(fillRectCalls, 1);
  assert.equal(vp.cssWidth, 48);
  assert.equal(vp.cssHeight, 24);
  c2d.dispose();

  // WebGPU gracefully falls back to Canvas2D in Node (where navigator.gpu is absent)
  const wgpu = await WebGpuPageRenderer.create(mockCanvas, { allowCanvas2dFallback: true });
  assert.equal(wgpu.backend, "canvas2d");
  wgpu.dispose();

  // React & Vue component factories produce valid descriptors without external frameworks
  const ReactComp = createDocx4ViewerComponent({
    createElement: (type, props, ...children) => ({ type, props, children }),
    useRef: (v) => ({ current: v }),
    useEffect: () => {},
    useState: (v) => [v, () => {}],
  });
  const reactTree = ReactComp({ className: "custom-viewer" });
  assert.equal(reactTree.type, "div");
  assert.equal(reactTree.props.className, "custom-viewer");

  const VueComp = createDocx4VueComponent({
    ref: (v) => ({ value: v }),
    onMounted: () => {},
    onBeforeUnmount: () => {},
    watch: () => {},
    h: (type, props, children) => ({ type, props, children }),
  });
  assert.equal(VueComp.name, "Docx4Viewer");
  const renderFn = VueComp.setup({}, { emit: () => {} });
  assert.equal(renderFn().type, "div");

  // Custom Element class exports observedAttributes
  assert.deepEqual([...Docx4ViewerElement.observedAttributes], ["dpi", "zoom", "renderer", "page"]);
});

test("app.js embed handshake enforces isUsableParentOrigin guard", async () => {
  const fs = await import("node:fs");
  const path = await import("node:path");
  const url = await import("node:url");
  const appPath = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), "..", "app.js");
  const src = fs.readFileSync(appPath, "utf8");
  assert.ok(src.includes("isUsableParentOrigin"), "app.js must import and use isUsableParentOrigin");
  assert.match(
    src,
    /if\s*\(!isUsableParentOrigin\(event\.origin\)\)\s*\{\s*return;\s*\}/,
    "app.js docx4-connect handler must enforce isUsableParentOrigin(event.origin)",
  );
  assert.equal(isUsableParentOrigin("https://consors.office.example"), true);
  assert.equal(isUsableParentOrigin("http://127.0.0.1:4173"), true);
  assert.equal(isUsableParentOrigin("null"), false);
  assert.equal(isUsableParentOrigin("file://"), false);
  assert.equal(isUsableParentOrigin(""), false);
});
