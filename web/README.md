# `@aquilaxk/docx4-wasm`

Node.js 24 or newer. Ships zero-dependency ESM entrypoints, TypeScript declarations, the deterministic `docx4_wasm.wasm` engine (32 C-ABI exports, 0 `unsafe` blocks), Canvas2D and WebGPU renderers, framework adapters, and the host office shell embed protocol.

## Install

```bash
npm install @aquilaxk/docx4-wasm
```

- **Core bridge (`./bridge`)**: `Docx4WasmBridge` and `Docx4Session` manage linear-memory allocation (up to 64 MiB per document), automatic CSPRNG + UTC clock seeding, multi-session handles, zero-copy RGBA8 page views, undo/redo, and `.docx` / `.pdf` / `.html` / `.md` export.
- **Browser renderers (`./canvas2d`, `./webgpu`)**: `Canvas2dPageRenderer` blits zero-copy `ImageData` with DPR scaling and layout-derived caret overlays; `WebGpuPageRenderer` renders via WGSL textured quads with automatic Canvas2D fallback.
- **Framework adapters (`./adapters/react`, `./adapters/vue`, `./adapters/custom-element`)**: `createDocx4ViewerComponent` / `Docx4ReactController`, `createDocx4VueComponent`, and `Docx4ViewerElement` (`<docx4-viewer>`).

```ts
import { Canvas2dPageRenderer, Docx4WasmBridge } from "@aquilaxk/docx4-wasm";

const bridge = await Docx4WasmBridge.load();
const session = bridge.createSample(); // or bridge.createBlank()

session.appendParagraph("Project Brief", "Heading1");
session.appendParagraph("Rendered directly from WebAssembly linear memory.");

const page = session.renderPageRgba(0, 150);
const renderer = new Canvas2dPageRenderer(canvas);
renderer.present(page, session.getState().caret);

const pdfBytes = session.exportPdf();
const docxBytes = session.exportDocx();

renderer.dispose();
session.close();
```

## Host embed RPC & font bridge

Use `./embed/protocol` and `./embed/host-fonts` when hosting the editor inside a sandboxed `iframe` over a `MessagePort`. The handshake guards parent origins with `isUsableParentOrigin`, caps transferable `loadFile` payloads at 64 MiB, supports `getCaretRect`, `readParagraphRange`, `applyCopilotEdits`, `exportDocx`/`exportPdf`/`exportHtml`/`exportMarkdown`, `document-change-events-v1`, and streams host font bytes through `host-fonts-v1`.

```ts
import { Docx4WasmBridge } from "@aquilaxk/docx4-wasm/bridge";
import { Docx4EmbedClient, Docx4EmbedHost, isUsableParentOrigin } from "@aquilaxk/docx4-wasm/embed/protocol";
import { syncHostFontsToWasm } from "@aquilaxk/docx4-wasm/embed/host-fonts";

const bridge = await Docx4WasmBridge.load();
const channel = new MessageChannel();

const host = new Docx4EmbedHost(bridge, channel.port1, "session-1");
const client = new Docx4EmbedClient(channel.port2, "session-1");

client.attachHostFontResponder({
  list: async () => ({ revision: "rev-1", faces: [{ id: "sans-reg", family: "Carlito" }] }),
  read: async (_face, _rev) => ({ bytes: fontArrayBuffer, faceIndex: 0 }),
});

if (isUsableParentOrigin(window.location.origin)) {
  await syncHostFontsToWasm(bridge, host.fontBridge.provider);
  await client.request("createBlankDocument");
}
```

## Verification

Every release pins exact byte lengths and SHA-256 digests of `docx4_wasm.wasm` and all compiled `dist/` files in `PROVENANCE.json` (fail-closed):

```bash
npm run build             # Emit ESM (.js) and declarations (.d.ts) into dist/
npm run verify:provenance # Verify PROVENANCE.json byte sizes, SHA-256 hashes, and 32 WASM exports
npm test                  # Run Node WASM runtime, 0-LSB parity, embed RPC, and provenance tests
npm run pack:check        # Dry-run npm tarball manifest check
npm run dev               # Start CSP-safe COOP/COEP browser studio dev server
```

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE](LICENSE)).
