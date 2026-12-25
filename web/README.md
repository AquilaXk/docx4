# `docx4` WebAssembly Studio & Browser SDK

Node.js 24 or newer. Ships zero-dependency ESM entrypoints, TypeScript declarations, the deterministic `docx4_wasm.wasm` engine (32 C-ABI exports, 0 `unsafe` blocks), Canvas2D and WebGPU renderers, framework adapters, and the host office shell embed protocol under the private local `web/` workspace (`docx4-web`).

## Local Setup

Build the WebAssembly binary from the repository root and emit ESM + `.d.ts` modules into `web/dist/`:

```bash
RUSTFLAGS="--remap-path-prefix=$PWD=/workspace" \
  cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm run build
npm run dev   # starts COOP/COEP + strict CSP local studio at http://127.0.0.1:4174
```

- **Core bridge (`./dist/bridge.js`)**: `Docx4WasmBridge` and `Docx4Session` manage linear-memory allocation (up to 64 MiB per document), automatic CSPRNG + UTC clock seeding, multi-session handles, zero-copy RGBA8 page views, undo/redo, and `.docx` / `.pdf` / `.html` / `.md` export.
- **Browser renderers (`./dist/canvas2d.js`, `./dist/webgpu.js`)**: `Canvas2dPageRenderer` blits zero-copy `ImageData` with DPR scaling and layout-derived caret overlays; `WebGpuPageRenderer` renders via WGSL textured quads with automatic Canvas2D fallback.
- **Framework adapters (`./dist/adapters/react.js`, `./dist/adapters/vue.js`, `./dist/adapters/custom-element.js`)**: `createDocx4ViewerComponent` / `Docx4ReactController`, `createDocx4VueComponent`, and `Docx4ViewerElement` (`<docx4-viewer>`).

```ts
import { Canvas2dPageRenderer, Docx4WasmBridge } from "./dist/index.js";

const bridge = await Docx4WasmBridge.load();
const session = bridge.createSample();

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

Use `./dist/embed/protocol.js` and `./dist/embed/host-fonts.js` when hosting the editor inside a sandboxed `iframe` over a `MessagePort`. The handshake guards parent origins with `isUsableParentOrigin`, caps transferable `loadFile` payloads at 64 MiB, supports `getCaretRect`, `readParagraphRange`, `applyCopilotEdits`, `exportDocx`/`exportPdf`/`exportHtml`/`exportMarkdown`, `document-change-events-v1`, and streams host font bytes through `host-fonts-v1`.

```ts
import { Docx4WasmBridge } from "./dist/bridge.js";
import { Docx4EmbedClient, Docx4EmbedHost, isUsableParentOrigin } from "./dist/embed/protocol.js";
import { syncHostFontsToWasm } from "./dist/embed/host-fonts.js";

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

Every build pins exact byte lengths and SHA-256 digests of `docx4_wasm.wasm` and all compiled `dist/` files in `PROVENANCE.json` (fail-closed):

```bash
npm run build             # Emit ESM (.js) and declarations (.d.ts) into dist/
npm run verify:provenance # Verify PROVENANCE.json byte sizes, SHA-256 hashes, and 32 WASM exports
npm test                  # Run Node WASM runtime, 0-LSB parity, embed RPC, and provenance tests
npm run dev               # Start CSP-safe COOP/COEP browser studio dev server
```

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE](LICENSE)).
