# `@aquilaxk/docx4-wasm`

Clean-room WebAssembly ECMA-376 WordprocessingML (`.docx`) & CFBF binary (`.doc`) engine package with zero runtime dependencies.

## Features

- **Pure WASM C-ABI Bridge (`Docx4WasmBridge`, `Docx4Session`)**: Dynamic linear-memory allocation up to 64 MiB per document, automatic CSPRNG + UTC clock seeding, multi-session handles, zero-copy RGBA8 page pixel views, undo/redo, and `.docx` / `.pdf` / `.html` / `.md` export.
- **Concrete Browser Renderers**:
  - `Canvas2dPageRenderer` (`HTMLCanvasElement` + `CanvasRenderingContext2D` zero-copy `ImageData` blit with DPR scaling and caret overlay).
  - `WebGpuPageRenderer` (`GPUDevice` + `GPUCanvasContext` + WGSL textured quad pipeline with automatic Canvas2D fallback).
- **Framework Adapters**: React (`createDocx4ViewerComponent` / `Docx4ViewerController`), Vue 3 (`createDocx4VueComponent`), and Web Components (`Docx4ViewerElement` / `<docx4-viewer>`).
- **Host Office Shell Embed Contract (`./embed/protocol`, `./embed/host-fonts`)**: Sandboxed `iframe` + `MessagePort` RPC (`docx4-connect`, `ready`, transferable `loadFile` <= 64 MiB, `createBlankDocument`, `exportDocx`/`exportPdf`/`exportHtml`/`exportMarkdown`, `verifyBytes`, `getDocumentState`, `notifySaved`, `getPrintPages`, `chrome.set`, `automation.execute`, `setShellContext`, `setDragOver`, `getCaretRect`, `readParagraphRange`, `applyCopilotEdits`, `shell_shortcut`, `shell_command`, `document-change-events-v1`, and `host-fonts-v1`).
- **Fail-Closed Provenance (`PROVENANCE.json`)**: Verifies exact byte lengths and SHA-256 hashes of `docx4_wasm.wasm` and all compiled `dist/` artifacts.

## Commands

```bash
npm run build             # Emit ESM (.js) and TypeScript declarations (.d.ts) into web/dist/
npm run dev               # Start CSP-safe COOP/COEP browser studio dev server
npm test                  # Run Node WASM runtime, 0-LSB parity, embed RPC, and provenance tests
npm run verify:provenance # Verify web/PROVENANCE.json (Fail-Closed)
npm run pack:check        # Inspect npm publish tarball manifest (dry run)
```

## License

Dual-licensed under MIT OR Apache-2.0.
