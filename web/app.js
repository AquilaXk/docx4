// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * CSP-safe browser studio controller for `docx4`.
 * Supports standalone interactive usage AND host office shell sandboxed iframe MessagePort embed.
 */

import {
  Canvas2dPageRenderer,
  Docx4EmbedHost,
  Docx4WasmBridge,
  WebGpuPageRenderer,
  isConnectMessage,
  isUsableParentOrigin,
} from "./dist/index.js";

const canvas = document.getElementById("page-canvas");
const statusMessage = document.getElementById("status-message");
const statusMeta = document.getElementById("status-meta");
const pageIndicator = document.getElementById("page-indicator");
const inputText = document.getElementById("input-text");
const selectZoom = document.getElementById("select-zoom");
const selectRenderer = document.getElementById("select-renderer");
const fileOpen = document.getElementById("file-open");
const fileFont = document.getElementById("file-font");

let bridge = null;
let session = null;
let renderer = null;
let embedHost = null;
let currentPage = 0;
let currentDpi = 150;
let boldActive = false;
let italicActive = false;

function setStatus(message) {
  if (statusMessage) {
    statusMessage.textContent = message;
  }
}

function updateMeta() {
  const state = session && !session.isClosed ? session.getState() : null;
  const pageCount = state ? state.pageCount : 0;
  if (pageIndicator) {
    pageIndicator.textContent =
      pageCount > 0 ? `Page ${currentPage + 1} / ${pageCount}` : "Page 0 / 0";
  }
  if (statusMeta) {
    const backend = renderer ? renderer.backend : "none";
    const fonts = bridge ? bridge.fontCount() : 0;
    const rev = state ? state.revision : 0;
    const dirtyTag = state && state.dirty ? " *" : "";
    statusMeta.textContent = `Backend: ${backend} | Fonts: ${fonts} | Rev: ${rev}${dirtyTag}`;
  }
}

function renderCurrentPage() {
  if (!session || session.isClosed || !renderer) {
    updateMeta();
    return;
  }
  const total = session.pageCount();
  currentPage = Math.max(0, Math.min(total - 1, currentPage));
  const state = session.getState();
  const frame = session.renderPageRgba(currentPage, currentDpi);
  renderer.present(frame, state.caret);
  updateMeta();
}

async function initRenderer(mode) {
  if (renderer) {
    renderer.dispose();
  }
  const zoom = Number(selectZoom?.value ?? "1") || 1;
  renderer =
    mode === "webgpu"
      ? await WebGpuPageRenderer.create(canvas, { zoom, allowCanvas2dFallback: true })
      : new Canvas2dPageRenderer(canvas, { zoom });
  renderCurrentPage();
}

async function tryBootstrapBundledFonts() {
  const pairs = [
    ["latin-regular", "./assets/fonts/Carlito-Regular.ttf"],
    ["latin-bold", "./assets/fonts/Carlito-Bold.ttf"],
    ["latin-italic", "./assets/fonts/Carlito-Italic.ttf"],
    ["latin-bold-italic", "./assets/fonts/Carlito-BoldItalic.ttf"],
  ];
  for (const [family, url] of pairs) {
    try {
      const resp = await fetch(url);
      if (resp.ok) {
        const buf = await resp.arrayBuffer();
        bridge.registerFontBytes(family, buf, 0);
      }
    } catch {
      // Optional local studio demo font preload; host-fonts-v1 supplies fonts in sandboxed embed.
    }
  }
}

function downloadBlob(bytesOrText, mimeType, fileName) {
  const blob = new Blob([bytesOrText], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function bindToolbarEvents() {
  document.getElementById("btn-blank")?.addEventListener("click", () => {
    if (!bridge) return;
    if (session && !session.isClosed) session.close();
    session = bridge.createBlank();
    currentPage = 0;
    renderCurrentPage();
    setStatus("Created blank document");
  });

  fileOpen?.addEventListener("change", async () => {
    const file = fileOpen.files?.[0];
    if (!file || !bridge) return;
    try {
      const buf = await file.arrayBuffer();
      if (session && !session.isClosed) session.close();
      session = bridge.openBytes(buf);
      currentPage = 0;
      renderCurrentPage();
      setStatus(`Opened ${file.name} (${buf.byteLength} bytes)`);
    } catch (err) {
      setStatus(`Open failed: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      fileOpen.value = "";
    }
  });

  fileFont?.addEventListener("change", async () => {
    if (!bridge || !fileFont.files) return;
    let loaded = 0;
    for (const file of fileFont.files) {
      try {
        const buf = await file.arrayBuffer();
        const family = file.name.replace(/\.[^.]+$/, "");
        bridge.registerFontBytes(family, buf, 0);
        loaded += 1;
      } catch (err) {
        setStatus(`Font load failed (${file.name}): ${err instanceof Error ? err.message : String(err)}`);
      }
    }
    if (loaded > 0) {
      renderCurrentPage();
      setStatus(`Registered ${loaded} font face(s)`);
    }
    fileFont.value = "";
  });

  document.getElementById("btn-append")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    const text = inputText?.value.trim() ?? "";
    if (!text) return;
    session.appendParagraph(text);
    if (inputText) inputText.value = "";
    renderCurrentPage();
    setStatus("Appended paragraph");
  });

  document.getElementById("btn-undo")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    if (session.undo()) {
      renderCurrentPage();
      setStatus("Undid last edit");
    }
  });

  document.getElementById("btn-redo")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    if (session.redo()) {
      renderCurrentPage();
      setStatus("Redid edit");
    }
  });

  document.getElementById("btn-bold")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    boldActive = !boldActive;
    session.setBold(boldActive);
    renderCurrentPage();
    setStatus(`Bold ${boldActive ? "enabled" : "disabled"}`);
  });

  document.getElementById("btn-italic")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    italicActive = !italicActive;
    session.setItalic(italicActive);
    renderCurrentPage();
    setStatus(`Italic ${italicActive ? "enabled" : "disabled"}`);
  });

  document.getElementById("btn-prev")?.addEventListener("click", () => {
    if (currentPage > 0) {
      currentPage -= 1;
      renderCurrentPage();
    }
  });

  document.getElementById("btn-next")?.addEventListener("click", () => {
    if (session && !session.isClosed && currentPage + 1 < session.pageCount()) {
      currentPage += 1;
      renderCurrentPage();
    }
  });

  selectZoom?.addEventListener("change", () => {
    const zoom = Number(selectZoom.value) || 1;
    renderer?.setZoom(zoom);
  });

  selectRenderer?.addEventListener("change", () => {
    void initRenderer(selectRenderer.value);
  });

  document.getElementById("btn-export-docx")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    downloadBlob(
      session.exportDocx(),
      "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
      "document.docx",
    );
  });

  document.getElementById("btn-export-pdf")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    downloadBlob(session.exportPdf(), "application/pdf", "document.pdf");
  });

  document.getElementById("btn-export-html")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    downloadBlob(session.exportHtml(), "text/html; charset=utf-8", "document.html");
  });

  document.getElementById("btn-export-md")?.addEventListener("click", () => {
    if (!session || session.isClosed) return;
    downloadBlob(session.exportMarkdown(), "text/markdown; charset=utf-8", "document.md");
  });

  window.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && (event.key === "s" || event.key === "p" || event.key === "o")) {
      if (embedHost) {
        event.preventDefault();
        embedHost.emitShellShortcut({
          key: event.key,
          ctrlKey: event.ctrlKey,
          metaKey: event.metaKey,
          shiftKey: event.shiftKey,
          altKey: event.altKey,
        });
      }
    }
  });
}

function bindEmbedHandshake() {
  window.addEventListener("message", (event) => {
    if (!isUsableParentOrigin(event.origin)) {
      return;
    }
    if (!bridge || !isConnectMessage(event.data)) {
      return;
    }
    const port = event.ports?.[0];
    if (!port) {
      return;
    }
    embedHost?.dispose();
    embedHost = new Docx4EmbedHost(bridge, port, event.data.sessionId, {
      onChromeChange(chrome) {
        document.body.dataset.toolbar = chrome.toolbarVisible === false ? "hidden" : "visible";
        document.body.dataset.statusbar = chrome.statusbarVisible === false ? "hidden" : "visible";
      },
      onShellContextChange(ctx) {
        if (ctx.theme === "dark" || ctx.theme === "light") {
          document.body.dataset.theme = ctx.theme;
        }
      },
      onDragOverChange(active) {
        document.body.dataset.dragOver = active ? "true" : "false";
      },
      onDocumentLoaded() {
        session = embedHost?.getActiveSession() ?? null;
        currentPage = 0;
        renderCurrentPage();
      },
      onDocumentChanged() {
        session = embedHost?.getActiveSession() ?? null;
        renderCurrentPage();
      },
    });
    setStatus(`Connected to host office shell (${event.data.sessionId})`);
  });
}

async function boot() {
  bindToolbarEvents();
  bindEmbedHandshake();
  try {
    bridge = await Docx4WasmBridge.load(new URL("./docx4_wasm.wasm", import.meta.url));
    await tryBootstrapBundledFonts();
    await initRenderer("canvas2d");
    session = bridge.createBlank();
    renderCurrentPage();
    setStatus("Ready");
  } catch (err) {
    setStatus(`Boot error: ${err instanceof Error ? err.message : String(err)}`);
  }
}

void boot();
