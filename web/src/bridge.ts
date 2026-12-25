// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Pure TypeScript C-ABI bridge for `docx4_wasm.wasm`.
 * Zero external runtime dependencies; works in both browser and Node.js ESM runtimes.
 */

export const DOCX4_ABI_VERSION = 1 as const;
export const DOCX4_MAX_DOCUMENT_BYTES = 64 * 1024 * 1024;
export const DOCX4_MAX_ALLOC_BYTES = 128 * 1024 * 1024;

export const DOCX4_REQUIRED_EXPORTS = [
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
] as const;

export interface Docx4WasmExports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  docx4_abi_version(): number;
  docx4_alloc(size: number): number;
  docx4_dealloc(ptr: number, size: number): void;
  docx4_set_clock_unix_secs(secsLo: number, secsHi: number): void;
  docx4_seed_rng(ptr: number, len: number): number;
  docx4_register_font_bytes(
    familyPtr: number,
    familyLen: number,
    fontPtr: number,
    fontLen: number,
    faceIndex: number,
  ): number;
  docx4_font_count(): number;
  docx4_clear_fonts(): void;
  docx4_create_blank(): number;
  docx4_create_sample(): number;
  docx4_open_bytes(ptr: number, len: number): number;
  docx4_close_session(handle: number): number;
  docx4_verify_bytes(ptr: number, len: number): number;
  docx4_page_count(handle: number): number;
  docx4_render_page_rgba(handle: number, pageIndex: number, dpi: number): number;
  docx4_render_rgba_ptr(handle: number): number;
  docx4_render_rgba_width(handle: number): number;
  docx4_render_rgba_height(handle: number): number;
  docx4_exec_command_json(handle: number, cmdPtr: number, cmdLen: number): number;
  docx4_undo(handle: number): number;
  docx4_redo(handle: number): number;
  docx4_export_docx(handle: number): number;
  docx4_export_pdf(handle: number): number;
  docx4_export_html(handle: number): number;
  docx4_export_markdown(handle: number): number;
  docx4_output_ptr(handle: number): number;
  docx4_output_len(handle: number): number;
  docx4_get_state_json(handle: number): number;
  docx4_read_paragraphs_json(handle: number, start: number, count: number): number;
  docx4_last_error_ptr(): number;
  docx4_last_error_len(): number;
}

export interface Docx4CaretState {
  paragraph: number;
  offset: number;
  x: number;
  y: number;
  height: number;
  page: number;
}

export interface Docx4DocumentState {
  handle: number;
  revision: number;
  dirty: boolean;
  pageCount: number;
  paragraphCount: number;
  canUndo: boolean;
  canRedo: boolean;
  sourceFormat: string;
  caret: Docx4CaretState;
}

export interface Docx4ParagraphRecord {
  index: number;
  text: string;
  style: string;
}

export interface Docx4CopilotEdit {
  index: number;
  text: string;
  op?: "replace" | "insert_after" | "delete";
}

export type Docx4Command =
  | { op: "insert_text"; text: string; paragraph?: number; offset?: number }
  | { op: "append_paragraph"; text: string; style?: string }
  | { op: "replace_paragraph"; index: number; text: string }
  | { op: "delete_paragraph"; index: number }
  | { op: "set_bold"; enabled: boolean; paragraph?: number }
  | { op: "set_italic"; enabled: boolean; paragraph?: number }
  | { op: "set_font_size"; sizePt: number; paragraph?: number }
  | { op: "apply_copilot_edits"; edits: readonly Docx4CopilotEdit[] }
  | { op: "mark_saved" }
  | { op: "set_caret"; paragraph: number; offset: number };

export interface Docx4RenderedPage {
  pageIndex: number;
  dpi: number;
  width: number;
  height: number;
  byteLength: number;
  /** Zero-copy view directly into WebAssembly linear memory. Valid until next WASM call. */
  rgba: Uint8ClampedArray;
  /** Copies the RGBA8 pixels into a detached owned buffer suitable for transfer or retention. */
  copyRgba(): Uint8ClampedArray;
}

export type WasmBytesSource =
  | URL
  | string
  | ArrayBuffer
  | ArrayBufferView
  | WebAssembly.Module;

export interface Docx4BridgeOptions {
  /** Override initial unix timestamp (seconds) for deterministic runs. */
  clockUnixSecs?: number;
  /** Override initial 32-byte RNG seed for deterministic runs. */
  rngSeed?: Uint8Array;
  /** Additional WebAssembly import object if needed. */
  imports?: WebAssembly.Imports;
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder("utf-8", { fatal: false });

function toUint8Array(input: Uint8Array | ArrayBuffer | ArrayBufferView): Uint8Array {
  if (input instanceof Uint8Array) {
    return input;
  }
  if (input instanceof ArrayBuffer) {
    return new Uint8Array(input);
  }
  return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
}

function fillSecureRandom(out: Uint8Array): void {
  const cryptoObj = globalThis.crypto;
  if (!cryptoObj || typeof cryptoObj.getRandomValues !== "function") {
    throw new Error("CSPRNG unavailable: globalThis.crypto.getRandomValues is required");
  }
  cryptoObj.getRandomValues(out);
}

async function resolveWasmModule(source?: WasmBytesSource): Promise<WebAssembly.Module> {
  if (source instanceof WebAssembly.Module) {
    return source;
  }
  if (source instanceof ArrayBuffer) {
    return WebAssembly.compile(new Uint8Array(source));
  }
  if (ArrayBuffer.isView(source)) {
    const view = new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    return WebAssembly.compile(view);
  }

  const resolved = source ?? new URL("../docx4_wasm.wasm", import.meta.url);
  const href = resolved instanceof URL ? resolved.href : resolved;

  const isNode =
    typeof process !== "undefined" &&
    typeof process.versions === "object" &&
    typeof process.versions.node === "string";

  if (isNode && !href.startsWith("http://") && !href.startsWith("https://")) {
    const fsMod = await import("node:fs/promises");
    const urlMod = await import("node:url");
    const filePath = href.startsWith("file://") ? urlMod.fileURLToPath(href) : href;
    const raw = await fsMod.readFile(filePath);
    return WebAssembly.compile(raw);
  }

  const response = await fetch(href);
  if (!response.ok) {
    throw new Error(`Failed to fetch docx4_wasm.wasm (${response.status} ${response.statusText})`);
  }
  const bytes = await response.arrayBuffer();
  return WebAssembly.compile(bytes);
}

function assertRequiredExports(exportsObj: WebAssembly.Exports): Docx4WasmExports {
  const missing: string[] = [];
  for (const name of DOCX4_REQUIRED_EXPORTS) {
    if (!(name in exportsObj)) {
      missing.push(name);
    }
  }
  if (missing.length > 0) {
    throw new Error(`docx4_wasm.wasm missing required C-ABI exports: ${missing.join(", ")}`);
  }
  return exportsObj as Docx4WasmExports;
}

export class Docx4WasmBridge {
  public readonly exports: Docx4WasmExports;
  public readonly abiVersion: number;

  public constructor(exportsObj: WebAssembly.Exports, options?: Docx4BridgeOptions) {
    this.exports = assertRequiredExports(exportsObj);
    const abi = this.exports.docx4_abi_version();
    if (abi !== DOCX4_ABI_VERSION) {
      throw new Error(`Unsupported docx4 WASM ABI version: expected ${DOCX4_ABI_VERSION}, got ${abi}`);
    }
    this.abiVersion = abi;
    this.syncClock(options?.clockUnixSecs);
    this.seedRng(options?.rngSeed);
  }

  public static async load(
    source?: WasmBytesSource,
    options?: Docx4BridgeOptions,
  ): Promise<Docx4WasmBridge> {
    const mod = await resolveWasmModule(source);
    const instance = await WebAssembly.instantiate(mod, options?.imports ?? {});
    return new Docx4WasmBridge(instance.exports, options);
  }

  public syncClock(unixSecs?: number): void {
    const secs = unixSecs !== undefined ? Math.floor(unixSecs) : Math.floor(Date.now() / 1000);
    const lo = secs >>> 0;
    const hi = Math.floor(secs / 0x1_0000_0000) >>> 0;
    this.exports.docx4_set_clock_unix_secs(lo, hi);
  }

  public seedRng(seedBytes?: Uint8Array): void {
    const seed = seedBytes ? new Uint8Array(seedBytes) : new Uint8Array(32);
    if (!seedBytes) {
      fillSecureRandom(seed);
    }
    if (seed.byteLength === 0) {
      throw new Error("RNG seed must be non-empty");
    }
    const rc = this.withCopiedBytes(seed, (ptr, len) => this.exports.docx4_seed_rng(ptr, len));
    seed.fill(0);
    if (rc < 0) {
      throw new Error(`docx4_seed_rng failed (${rc}): ${this.getLastError()}`);
    }
  }

  public getLastError(): string {
    const ptr = this.exports.docx4_last_error_ptr() >>> 0;
    const len = this.exports.docx4_last_error_len() >>> 0;
    if (ptr === 0 || len === 0) {
      return "";
    }
    const view = new Uint8Array(this.exports.memory.buffer, ptr, len);
    return textDecoder.decode(view);
  }

  public alloc(size: number): number {
    if (!Number.isSafeInteger(size) || size < 0 || size > DOCX4_MAX_ALLOC_BYTES) {
      throw new RangeError(
        `Invalid allocation size ${String(size)} (must be 0..=${DOCX4_MAX_ALLOC_BYTES})`,
      );
    }
    if (size === 0) {
      return 0;
    }
    const ptr = this.exports.docx4_alloc(size) >>> 0;
    if (ptr === 0) {
      throw new Error(`docx4_alloc(${size}) returned null pointer: ${this.getLastError()}`);
    }
    return ptr;
  }

  public dealloc(ptr: number, size: number): void {
    if (ptr !== 0 && size > 0) {
      this.exports.docx4_dealloc(ptr >>> 0, size);
    }
  }

  public withCopiedBytes<T>(bytes: Uint8Array, fn: (ptr: number, len: number) => T): T {
    const len = bytes.byteLength;
    const ptr = this.alloc(len);
    try {
      if (len > 0) {
        new Uint8Array(this.exports.memory.buffer, ptr, len).set(bytes);
      }
      return fn(ptr, len);
    } finally {
      this.dealloc(ptr, len);
    }
  }

  public withUtf8<T>(text: string, fn: (ptr: number, len: number) => T): T {
    return this.withCopiedBytes(textEncoder.encode(text), fn);
  }

  public registerFontBytes(
    family: string,
    fontBytes: Uint8Array | ArrayBuffer,
    faceIndex?: number,
  ): number {
    const resolvedFaceIndex = faceIndex ?? 0;
    if (!family || family.trim().length === 0) {
      throw new Error("Font family name must be non-empty");
    }
    if (!Number.isSafeInteger(resolvedFaceIndex) || resolvedFaceIndex < 0) {
      throw new RangeError(`Invalid faceIndex: ${String(resolvedFaceIndex)}`);
    }
    const bytes = toUint8Array(fontBytes);
    if (bytes.byteLength === 0 || bytes.byteLength > DOCX4_MAX_DOCUMENT_BYTES) {
      throw new RangeError(
        `Font payload size ${bytes.byteLength} out of bounds (1..=${DOCX4_MAX_DOCUMENT_BYTES})`,
      );
    }
    const famBytes = textEncoder.encode(family);
    const famPtr = this.alloc(famBytes.byteLength);
    const fontPtr = this.alloc(bytes.byteLength);
    try {
      new Uint8Array(this.exports.memory.buffer, famPtr, famBytes.byteLength).set(famBytes);
      new Uint8Array(this.exports.memory.buffer, fontPtr, bytes.byteLength).set(bytes);
      const rc = this.exports.docx4_register_font_bytes(
        famPtr,
        famBytes.byteLength,
        fontPtr,
        bytes.byteLength,
        resolvedFaceIndex,
      );
      if (rc < 0) {
        throw new Error(`docx4_register_font_bytes(${family}) failed (${rc}): ${this.getLastError()}`);
      }
      return rc;
    } finally {
      this.dealloc(fontPtr, bytes.byteLength);
      this.dealloc(famPtr, famBytes.byteLength);
    }
  }

  public fontCount(): number {
    return this.exports.docx4_font_count();
  }

  public clearFonts(): void {
    this.exports.docx4_clear_fonts();
  }

  public createBlank(): Docx4Session {
    this.syncClock();
    const handle = this.exports.docx4_create_blank();
    if (handle <= 0) {
      throw new Error(`docx4_create_blank failed: ${this.getLastError()}`);
    }
    return new Docx4Session(this, handle);
  }

  public createSample(): Docx4Session {
    this.syncClock();
    const handle = this.exports.docx4_create_sample();
    if (handle <= 0) {
      throw new Error(`docx4_create_sample failed: ${this.getLastError()}`);
    }
    return new Docx4Session(this, handle);
  }

  public openBytes(input: Uint8Array | ArrayBuffer): Docx4Session {
    const bytes = toUint8Array(input);
    if (bytes.byteLength === 0) {
      throw new Error("Cannot open empty document buffer");
    }
    if (bytes.byteLength > DOCX4_MAX_DOCUMENT_BYTES) {
      throw new RangeError(
        `Document size ${bytes.byteLength} exceeds 64 MiB limit (${DOCX4_MAX_DOCUMENT_BYTES})`,
      );
    }
    this.syncClock();
    const handle = this.withCopiedBytes(bytes, (ptr, len) =>
      this.exports.docx4_open_bytes(ptr, len),
    );
    if (handle <= 0) {
      throw new Error(`docx4_open_bytes failed: ${this.getLastError()}`);
    }
    return new Docx4Session(this, handle);
  }

  public verifyBytes(input: Uint8Array | ArrayBuffer): boolean {
    const bytes = toUint8Array(input);
    if (bytes.byteLength === 0 || bytes.byteLength > DOCX4_MAX_DOCUMENT_BYTES) {
      return false;
    }
    const rc = this.withCopiedBytes(bytes, (ptr, len) =>
      this.exports.docx4_verify_bytes(ptr, len),
    );
    return rc === 1;
  }

  public closeSession(handle: number): void {
    const rc = this.exports.docx4_close_session(handle);
    if (rc < 0) {
      throw new Error(`docx4_close_session(${handle}) failed (${rc}): ${this.getLastError()}`);
    }
  }

  public pageCount(handle: number): number {
    const count = this.exports.docx4_page_count(handle);
    if (count < 0) {
      throw new Error(`docx4_page_count(${handle}) failed (${count}): ${this.getLastError()}`);
    }
    return count;
  }

  public renderPageRgba(handle: number, pageIndex: number, dpi?: number): Docx4RenderedPage {
    if (!Number.isSafeInteger(pageIndex) || pageIndex < 0) {
      throw new RangeError(`pageIndex must be a non-negative integer, got ${String(pageIndex)}`);
    }
    const clampedDpi = Math.max(36, Math.min(600, Math.round(dpi ?? 150)));
    const byteLength = this.exports.docx4_render_page_rgba(handle, pageIndex, clampedDpi);
    if (byteLength <= 0) {
      throw new Error(
        `docx4_render_page_rgba(${handle}, ${pageIndex}, ${clampedDpi}) failed (${byteLength}): ${this.getLastError()}`,
      );
    }
    const ptr = this.exports.docx4_render_rgba_ptr(handle) >>> 0;
    const width = this.exports.docx4_render_rgba_width(handle) >>> 0;
    const height = this.exports.docx4_render_rgba_height(handle) >>> 0;
    const expectedBytes = width * height * 4;
    if (ptr === 0 || width === 0 || height === 0 || expectedBytes !== byteLength) {
      throw new Error(
        `Invalid rendered RGBA buffer metadata (ptr=${ptr}, ${width}x${height}, bytes=${byteLength})`,
      );
    }
    const rgba = new Uint8ClampedArray(this.exports.memory.buffer, ptr, byteLength);
    return {
      pageIndex,
      dpi: clampedDpi,
      width,
      height,
      byteLength,
      rgba,
      copyRgba(): Uint8ClampedArray {
        const copy = new Uint8ClampedArray(byteLength);
        copy.set(rgba);
        return copy;
      },
    };
  }

  public execCommand(handle: number, command: Docx4Command | Record<string, unknown>): number {
    const payload = JSON.stringify(command);
    const rev = this.withUtf8(payload, (ptr, len) =>
      this.exports.docx4_exec_command_json(handle, ptr, len),
    );
    if (rev < 0) {
      throw new Error(`docx4_exec_command_json failed (${rev}): ${this.getLastError()}`);
    }
    return rev;
  }

  public undo(handle: number): boolean {
    const rc = this.exports.docx4_undo(handle);
    if (rc < 0) {
      throw new Error(`docx4_undo(${handle}) failed (${rc}): ${this.getLastError()}`);
    }
    return rc === 1;
  }

  public redo(handle: number): boolean {
    const rc = this.exports.docx4_redo(handle);
    if (rc < 0) {
      throw new Error(`docx4_redo(${handle}) failed (${rc}): ${this.getLastError()}`);
    }
    return rc === 1;
  }

  private readOutputBytes(handle: number, byteLen: number, opName: string): Uint8Array {
    if (byteLen < 0) {
      throw new Error(`${opName} failed (${byteLen}): ${this.getLastError()}`);
    }
    const ptr = this.exports.docx4_output_ptr(handle) >>> 0;
    const outLen = this.exports.docx4_output_len(handle) >>> 0;
    const actualLen = outLen > 0 ? outLen : byteLen;
    if (actualLen === 0) {
      return new Uint8Array(0);
    }
    if (ptr === 0) {
      throw new Error(`${opName} returned null output pointer for ${actualLen} bytes`);
    }
    const view = new Uint8Array(this.exports.memory.buffer, ptr, actualLen);
    const copy = new Uint8Array(actualLen);
    copy.set(view);
    return copy;
  }

  public exportDocx(handle: number): Uint8Array {
    const len = this.exports.docx4_export_docx(handle);
    return this.readOutputBytes(handle, len, "docx4_export_docx");
  }

  public exportPdf(handle: number): Uint8Array {
    const len = this.exports.docx4_export_pdf(handle);
    return this.readOutputBytes(handle, len, "docx4_export_pdf");
  }

  public exportHtmlBytes(handle: number): Uint8Array {
    const len = this.exports.docx4_export_html(handle);
    return this.readOutputBytes(handle, len, "docx4_export_html");
  }

  public exportHtml(handle: number): string {
    return textDecoder.decode(this.exportHtmlBytes(handle));
  }

  public exportMarkdownBytes(handle: number): Uint8Array {
    const len = this.exports.docx4_export_markdown(handle);
    return this.readOutputBytes(handle, len, "docx4_export_markdown");
  }

  public exportMarkdown(handle: number): string {
    return textDecoder.decode(this.exportMarkdownBytes(handle));
  }

  public getState(handle: number): Docx4DocumentState {
    const len = this.exports.docx4_get_state_json(handle);
    const bytes = this.readOutputBytes(handle, len, "docx4_get_state_json");
    return JSON.parse(textDecoder.decode(bytes)) as Docx4DocumentState;
  }

  public readParagraphRange(handle: number, start: number, count: number): Docx4ParagraphRecord[] {
    if (!Number.isSafeInteger(start) || start < 0) {
      throw new RangeError(`start must be a non-negative integer, got ${String(start)}`);
    }
    if (!Number.isSafeInteger(count) || count < 0) {
      throw new RangeError(`count must be a non-negative integer, got ${String(count)}`);
    }
    const len = this.exports.docx4_read_paragraphs_json(handle, start, count);
    const bytes = this.readOutputBytes(handle, len, "docx4_read_paragraphs_json");
    return JSON.parse(textDecoder.decode(bytes)) as Docx4ParagraphRecord[];
  }

  public applyCopilotEdits(handle: number, edits: readonly Docx4CopilotEdit[]): number {
    return this.execCommand(handle, { op: "apply_copilot_edits", edits });
  }

  public markSaved(handle: number): number {
    return this.execCommand(handle, { op: "mark_saved" });
  }
}

export class Docx4Session {
  public readonly bridge: Docx4WasmBridge;
  public readonly handle: number;
  private closed = false;

  public constructor(bridge: Docx4WasmBridge, handle: number) {
    this.bridge = bridge;
    this.handle = handle;
  }

  public get isClosed(): boolean {
    return this.closed;
  }

  private assertOpen(): void {
    if (this.closed) {
      throw new Error(`Docx4Session(${this.handle}) is already closed`);
    }
  }

  public pageCount(): number {
    this.assertOpen();
    return this.bridge.pageCount(this.handle);
  }

  public renderPageRgba(pageIndex: number, dpi?: number): Docx4RenderedPage {
    this.assertOpen();
    return this.bridge.renderPageRgba(this.handle, pageIndex, dpi ?? 150);
  }

  public execCommand(command: Docx4Command | Record<string, unknown>): number {
    this.assertOpen();
    return this.bridge.execCommand(this.handle, command);
  }

  public insertText(text: string, paragraph?: number, offset?: number): number {
    return this.execCommand({ op: "insert_text", text, paragraph, offset });
  }

  public appendParagraph(text: string, style?: string): number {
    return this.execCommand({ op: "append_paragraph", text, style });
  }

  public replaceParagraph(index: number, text: string): number {
    return this.execCommand({ op: "replace_paragraph", index, text });
  }

  public deleteParagraph(index: number): number {
    return this.execCommand({ op: "delete_paragraph", index });
  }

  public setBold(enabled: boolean, paragraph?: number): number {
    return this.execCommand({ op: "set_bold", enabled, paragraph });
  }

  public setItalic(enabled: boolean, paragraph?: number): number {
    return this.execCommand({ op: "set_italic", enabled, paragraph });
  }

  public setFontSize(sizePt: number, paragraph?: number): number {
    return this.execCommand({ op: "set_font_size", sizePt, paragraph });
  }

  public setCaret(paragraph: number, offset: number): number {
    return this.execCommand({ op: "set_caret", paragraph, offset });
  }

  public applyCopilotEdits(edits: readonly Docx4CopilotEdit[]): number {
    this.assertOpen();
    return this.bridge.applyCopilotEdits(this.handle, edits);
  }

  public markSaved(): number {
    this.assertOpen();
    return this.bridge.markSaved(this.handle);
  }

  public undo(): boolean {
    this.assertOpen();
    return this.bridge.undo(this.handle);
  }

  public redo(): boolean {
    this.assertOpen();
    return this.bridge.redo(this.handle);
  }

  public exportDocx(): Uint8Array {
    this.assertOpen();
    return this.bridge.exportDocx(this.handle);
  }

  public exportPdf(): Uint8Array {
    this.assertOpen();
    return this.bridge.exportPdf(this.handle);
  }

  public exportHtml(): string {
    this.assertOpen();
    return this.bridge.exportHtml(this.handle);
  }

  public exportMarkdown(): string {
    this.assertOpen();
    return this.bridge.exportMarkdown(this.handle);
  }

  public getState(): Docx4DocumentState {
    this.assertOpen();
    return this.bridge.getState(this.handle);
  }

  public readParagraphRange(start: number, count: number): Docx4ParagraphRecord[] {
    this.assertOpen();
    return this.bridge.readParagraphRange(this.handle, start, count);
  }

  public close(): void {
    if (!this.closed) {
      this.closed = true;
      this.bridge.closeSession(this.handle);
    }
  }
}
