// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Full host office shell sandboxed iframe + MessagePort RPC protocol for `docx4`.
 *
 * Implements the `docx4-connect` v1 handshake, transferable <= 64 MiB binary RPCs,
 * `host-fonts-v1` relay, shell shortcuts/commands, Copilot edits, print page rendering,
 * chrome/shell context controls, and `document-change-events-v1`.
 */

import type {
  Docx4CaretState,
  Docx4Command,
  Docx4CopilotEdit,
  Docx4DocumentState,
  Docx4ParagraphRecord,
  Docx4Session,
  Docx4WasmBridge,
} from "../src/bridge";
import { DOCX4_MAX_DOCUMENT_BYTES } from "../src/bridge";
import { createShellFontBridge, syncHostFontsToWasm } from "./host-fonts";
import type { HostFontData, HostFontSnapshot, ShellFontBridge, ShellFontsRequest } from "./host-fonts";

export const EMBED_PROTOCOL_VERSION = 1 as const;
export const EMBED_CONNECT_TYPE = "docx4-connect" as const;
export const EMBED_REQUEST_TYPE = "docx4-request" as const;
export const EMBED_RESPONSE_TYPE = "docx4-response" as const;
export const EMBED_EVENT_TYPE = "docx4-event" as const;
export const MAX_LOAD_FILE_BYTES = DOCX4_MAX_DOCUMENT_BYTES;

export const EMBED_CAPABILITIES = [
  "transferable-array-buffer",
  "docx-export",
  "pdf-export",
  "html-export",
  "markdown-export",
  "notify-saved-v1",
  "automation-v1",
  "chrome-v1",
  "document-state-v1",
  "selection-context-v1",
  "document-agent-command-v1",
  "document-change-events-v1",
  "blank-document-v1",
  "verify-bytes-v1",
  "shell-context-v1",
  "print-pages-v1",
  "host-fonts-v1",
  "drag-over-v1",
  "copilot-v1",
  "caret-rect-v1",
] as const;

export interface EmbedConnectAttempt {
  type: typeof EMBED_CONNECT_TYPE;
  version: number;
  sessionId: string;
  capabilities?: unknown;
}

export interface EmbedConnectMessage {
  type: typeof EMBED_CONNECT_TYPE;
  version: typeof EMBED_PROTOCOL_VERSION;
  sessionId: string;
  capabilities: readonly string[];
}

export interface EmbedRequestAttempt {
  type: typeof EMBED_REQUEST_TYPE;
  version?: unknown;
  sessionId: string;
  id: number;
  method?: unknown;
  params?: unknown;
}

export interface EmbedRequestEnvelope {
  type: typeof EMBED_REQUEST_TYPE;
  version: typeof EMBED_PROTOCOL_VERSION;
  sessionId: string;
  id: number;
  method: string;
  params?: unknown;
}

export interface EmbedProtocolError {
  code: string;
  message: string;
  supportedVersions?: number[];
  recovered?: boolean;
}

export interface EmbedResponseEnvelope {
  type: typeof EMBED_RESPONSE_TYPE;
  version: typeof EMBED_PROTOCOL_VERSION;
  sessionId: string;
  id: number;
  result?: unknown;
  error?: EmbedProtocolError;
}

export interface EmbedEventEnvelope {
  type: typeof EMBED_EVENT_TYPE;
  version: typeof EMBED_PROTOCOL_VERSION;
  sessionId: string;
  event: string;
  payload?: unknown;
}

export interface ChromeState {
  toolbarVisible?: boolean;
  statusbarVisible?: boolean;
  sidebarVisible?: boolean;
  readOnly?: boolean;
}

export interface ShellContextState {
  theme?: "light" | "dark" | "system";
  locale?: string;
  recentDocuments?: readonly { id: string; title: string }[];
}

export interface PrintPageBitmap {
  pageIndex: number;
  width: number;
  height: number;
  dpi: number;
  rgba: ArrayBuffer;
}

export interface ShellShortcutEvent {
  reason: "shell_shortcut";
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}

export interface ShellCommandEvent {
  reason: "shell_command";
  command: string;
  args?: Record<string, unknown>;
}

export interface DocumentChangeEvent {
  reason: "document-change-events-v1";
  revision: number;
  dirty: boolean;
  pageCount: number;
  paragraphCount: number;
  source: string;
}

export interface Docx4EmbedHostHooks {
  onChromeChange?: (chrome: ChromeState) => void;
  onShellContextChange?: (context: ShellContextState) => void;
  onDragOverChange?: (active: boolean) => void;
  onDocumentLoaded?: (state: Docx4DocumentState) => void;
  onDocumentChanged?: (state: Docx4DocumentState, source: string) => void;
  onShellShortcut?: (shortcut: ShellShortcutEvent) => void;
  onShellCommand?: (command: ShellCommandEvent) => void;
}

const USABLE_PARENT_PROTOCOLS: ReadonlySet<string> = new Set(["http:", "https:", "tauri:"]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isConnectAttempt(value: unknown): value is EmbedConnectAttempt {
  return (
    isRecord(value) &&
    value.type === EMBED_CONNECT_TYPE &&
    Number.isSafeInteger(value.version) &&
    typeof value.sessionId === "string" &&
    value.sessionId.length > 0
  );
}

export function isConnectMessage(value: unknown): value is EmbedConnectMessage {
  return (
    isConnectAttempt(value) &&
    value.version === EMBED_PROTOCOL_VERSION &&
    Array.isArray(value.capabilities) &&
    value.capabilities.includes("transferable-array-buffer")
  );
}

export function isRequestAttempt(value: unknown, sessionId: string): value is EmbedRequestAttempt {
  return (
    isRecord(value) &&
    value.type === EMBED_REQUEST_TYPE &&
    value.sessionId === sessionId &&
    Number.isSafeInteger(value.id)
  );
}

export function isRequestEnvelope(value: unknown, sessionId: string): value is EmbedRequestEnvelope {
  return (
    isRequestAttempt(value, sessionId) &&
    value.version === EMBED_PROTOCOL_VERSION &&
    typeof value.method === "string" &&
    value.method.length > 0
  );
}

export function isUsableParentOrigin(origin: string): boolean {
  if (!origin || origin === "null") {
    return false;
  }
  try {
    return USABLE_PARENT_PROTOCOLS.has(new URL(origin).protocol);
  } catch {
    return false;
  }
}

function toOwnedArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy.buffer;
}

function extractBinaryBuffer(params: unknown): ArrayBuffer {
  if (params instanceof ArrayBuffer) {
    return params;
  }
  if (ArrayBuffer.isView(params)) {
    const view = new Uint8Array(params.buffer, params.byteOffset, params.byteLength);
    return toOwnedArrayBuffer(view);
  }
  if (isRecord(params)) {
    const candidate = params.bytes ?? params.buffer ?? params.data;
    if (candidate instanceof ArrayBuffer) {
      return candidate;
    }
    if (ArrayBuffer.isView(candidate)) {
      const view = new Uint8Array(candidate.buffer, candidate.byteOffset, candidate.byteLength);
      return toOwnedArrayBuffer(view);
    }
  }
  throw new EmbedRpcFailure("INVALID_PARAMS", "Expected an ArrayBuffer or { bytes: ArrayBuffer }");
}

class EmbedRpcFailure extends Error {
  public readonly code: string;

  public constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

/**
 * Runs on the studio / iframe side of the host office shell MessagePort.
 */
export class Docx4EmbedHost {
  public readonly bridge: Docx4WasmBridge;
  public readonly sessionId: string;
  public readonly fontBridge: ShellFontBridge;
  private readonly port: MessagePort;
  private readonly hooks: Docx4EmbedHostHooks;
  private session: Docx4Session | null = null;
  private chrome: ChromeState = {
    toolbarVisible: true,
    statusbarVisible: true,
    sidebarVisible: false,
    readOnly: false,
  };
  private shellContext: ShellContextState = { theme: "system", locale: "en-US", recentDocuments: [] };
  private dragOver = false;
  private disposed = false;
  private readonly onMessageBound: (event: MessageEvent) => void;
  private readonly unsubFonts: () => void;

  public constructor(
    bridge: Docx4WasmBridge,
    port: MessagePort,
    sessionId: string,
    hooks?: Docx4EmbedHostHooks,
    fontTimeoutMs?: number,
  ) {
    this.bridge = bridge;
    this.port = port;
    this.sessionId = sessionId;
    this.hooks = hooks ?? {};
    this.fontBridge = createShellFontBridge(fontTimeoutMs);

    this.unsubFonts = this.fontBridge.relay.add((request: ShellFontsRequest) => {
      this.postEvent("shell_fonts", request);
    });

    this.onMessageBound = (event: MessageEvent) => {
      void this.handleRawMessage(event.data);
    };
    this.port.addEventListener("message", this.onMessageBound);
    this.port.start();

    this.postEvent("ready", {
      protocolVersion: EMBED_PROTOCOL_VERSION,
      abiVersion: this.bridge.abiVersion,
      capabilities: [...EMBED_CAPABILITIES],
      maxFileBytes: MAX_LOAD_FILE_BYTES,
    });
  }

  public getActiveSession(): Docx4Session | null {
    return this.session;
  }

  public getChromeState(): ChromeState {
    return { ...this.chrome };
  }

  public getShellContext(): ShellContextState {
    return { ...this.shellContext };
  }

  public isDragOver(): boolean {
    return this.dragOver;
  }

  public emitShellShortcut(shortcut: Omit<ShellShortcutEvent, "reason">): void {
    const payload: ShellShortcutEvent = { reason: "shell_shortcut", ...shortcut };
    this.postEvent("shell_shortcut", payload);
  }

  public emitShellCommand(command: string, args?: Record<string, unknown>): void {
    const payload: ShellCommandEvent = { reason: "shell_command", command, args };
    this.postEvent("shell_command", payload);
  }

  public emitDocumentChange(state: Docx4DocumentState, source: string): void {
    const payload: DocumentChangeEvent = {
      reason: "document-change-events-v1",
      revision: state.revision,
      dirty: state.dirty,
      pageCount: state.pageCount,
      paragraphCount: state.paragraphCount,
      source,
    };
    this.postEvent("document-change", payload);
    this.hooks.onDocumentChanged?.(state, source);
  }

  private postEvent(event: string, payload: unknown): void {
    if (this.disposed) {
      return;
    }
    const envelope: EmbedEventEnvelope = {
      type: EMBED_EVENT_TYPE,
      version: EMBED_PROTOCOL_VERSION,
      sessionId: this.sessionId,
      event,
      payload,
    };
    this.port.postMessage(envelope);
  }

  private postResponse(
    id: number,
    result: unknown,
    error?: EmbedProtocolError,
    transfer?: Transferable[],
  ): void {
    if (this.disposed) {
      return;
    }
    const envelope: EmbedResponseEnvelope = {
      type: EMBED_RESPONSE_TYPE,
      version: EMBED_PROTOCOL_VERSION,
      sessionId: this.sessionId,
      id,
    };
    if (error) {
      envelope.error = error;
    } else {
      envelope.result = result;
    }
    if (transfer && transfer.length > 0) {
      this.port.postMessage(envelope, transfer);
    } else {
      this.port.postMessage(envelope);
    }
  }

  private requireSession(): Docx4Session {
    if (!this.session || this.session.isClosed) {
      throw new EmbedRpcFailure("NO_DOCUMENT", "No active document session");
    }
    return this.session;
  }

  private replaceSession(next: Docx4Session, source: string): Docx4DocumentState {
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = next;
    const state = next.getState();
    this.hooks.onDocumentLoaded?.(state);
    this.emitDocumentChange(state, source);
    return state;
  }

  private async handleRawMessage(raw: unknown): Promise<void> {
    if (!isRequestAttempt(raw, this.sessionId)) {
      return;
    }
    if (!isRequestEnvelope(raw, this.sessionId)) {
      this.postResponse(raw.id, undefined, {
        code: "UNSUPPORTED_VERSION",
        message: `Expected protocol version ${EMBED_PROTOCOL_VERSION} with non-empty method`,
        supportedVersions: [EMBED_PROTOCOL_VERSION],
      });
      return;
    }

    try {
      const { result, transfer } = await this.dispatchMethod(raw.method, raw.params);
      this.postResponse(raw.id, result, undefined, transfer);
    } catch (err) {
      if (err instanceof EmbedRpcFailure) {
        this.postResponse(raw.id, undefined, { code: err.code, message: err.message });
      } else {
        this.postResponse(raw.id, undefined, {
          code: "INTERNAL_ERROR",
          message: err instanceof Error ? err.message : String(err),
        });
      }
    }
  }

  private async dispatchMethod(
    method: string,
    params: unknown,
  ): Promise<{ result: unknown; transfer?: Transferable[] }> {
    switch (method) {
      case "ready": {
        return {
          result: {
            ready: true,
            protocolVersion: EMBED_PROTOCOL_VERSION,
            abiVersion: this.bridge.abiVersion,
            capabilities: [...EMBED_CAPABILITIES],
            maxFileBytes: MAX_LOAD_FILE_BYTES,
          },
        };
      }

      case "loadFile": {
        const buf = extractBinaryBuffer(params);
        if (buf.byteLength === 0) {
          throw new EmbedRpcFailure("EMPTY_FILE", "Document buffer must be non-empty");
        }
        if (buf.byteLength > MAX_LOAD_FILE_BYTES) {
          throw new EmbedRpcFailure(
            "FILE_TOO_LARGE",
            `Document size ${buf.byteLength} exceeds 64 MiB limit (${MAX_LOAD_FILE_BYTES})`,
          );
        }
        const next = this.bridge.openBytes(new Uint8Array(buf));
        const state = this.replaceSession(next, "loadFile");
        return { result: state };
      }

      case "createBlankDocument": {
        const next = this.bridge.createBlank();
        const state = this.replaceSession(next, "createBlankDocument");
        return { result: state };
      }

      case "exportDocx": {
        const s = this.requireSession();
        const bytes = s.exportDocx();
        const buffer = toOwnedArrayBuffer(bytes);
        return {
          result: { bytes: buffer, mimeType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document" },
          transfer: [buffer],
        };
      }

      case "exportPdf": {
        const s = this.requireSession();
        const bytes = s.exportPdf();
        const buffer = toOwnedArrayBuffer(bytes);
        return {
          result: { bytes: buffer, mimeType: "application/pdf" },
          transfer: [buffer],
        };
      }

      case "exportHtml": {
        const s = this.requireSession();
        return { result: { html: s.exportHtml(), mimeType: "text/html; charset=utf-8" } };
      }

      case "exportMarkdown": {
        const s = this.requireSession();
        return { result: { markdown: s.exportMarkdown(), mimeType: "text/markdown; charset=utf-8" } };
      }

      case "verifyBytes": {
        const buf = extractBinaryBuffer(params);
        if (buf.byteLength > MAX_LOAD_FILE_BYTES) {
          return { result: { valid: false, reason: "FILE_TOO_LARGE" } };
        }
        const valid = this.bridge.verifyBytes(new Uint8Array(buf));
        return { result: { valid } };
      }

      case "getDocumentState": {
        const s = this.requireSession();
        return { result: s.getState() };
      }

      case "notifySaved": {
        const s = this.requireSession();
        s.markSaved();
        const state = s.getState();
        this.emitDocumentChange(state, "notifySaved");
        return { result: state };
      }

      case "getPrintPages": {
        const s = this.requireSession();
        const opts = isRecord(params) ? params : {};
        const total = s.pageCount();
        const startPage =
          typeof opts.startPage === "number" && Number.isSafeInteger(opts.startPage) && opts.startPage >= 0
            ? opts.startPage
            : 0;
        const maxCount =
          typeof opts.count === "number" && Number.isSafeInteger(opts.count) && opts.count > 0
            ? opts.count
            : total - startPage;
        const dpi =
          typeof opts.dpi === "number" && Number.isFinite(opts.dpi) ? opts.dpi : 150;

        const endPage = Math.min(total, startPage + maxCount);
        const pages: PrintPageBitmap[] = [];
        const transfer: Transferable[] = [];
        for (let p = startPage; p < endPage; p += 1) {
          const rendered = s.renderPageRgba(p, dpi);
          const rgbaBuf = toOwnedArrayBuffer(rendered.copyRgba());
          pages.push({
            pageIndex: p,
            width: rendered.width,
            height: rendered.height,
            dpi: rendered.dpi,
            rgba: rgbaBuf,
          });
          transfer.push(rgbaBuf);
        }
        return { result: { pageCount: total, pages }, transfer };
      }

      case "chrome.set": {
        if (!isRecord(params)) {
          throw new EmbedRpcFailure("INVALID_PARAMS", "chrome.set requires an object");
        }
        const nextChrome: ChromeState = { ...this.chrome };
        if (typeof params.toolbarVisible === "boolean") nextChrome.toolbarVisible = params.toolbarVisible;
        if (typeof params.statusbarVisible === "boolean") nextChrome.statusbarVisible = params.statusbarVisible;
        if (typeof params.sidebarVisible === "boolean") nextChrome.sidebarVisible = params.sidebarVisible;
        if (typeof params.readOnly === "boolean") nextChrome.readOnly = params.readOnly;
        this.chrome = nextChrome;
        this.hooks.onChromeChange?.(this.getChromeState());
        return { result: this.getChromeState() };
      }

      case "automation.execute": {
        const s = this.requireSession();
        if (!isRecord(params) || typeof params.op !== "string") {
          throw new EmbedRpcFailure("INVALID_PARAMS", "automation.execute requires { op: string, ... }");
        }
        if (params.op === "undo") {
          const undone = s.undo();
          const state = s.getState();
          if (undone) this.emitDocumentChange(state, "automation.undo");
          return { result: { applied: undone, state } };
        }
        if (params.op === "redo") {
          const redone = s.redo();
          const state = s.getState();
          if (redone) this.emitDocumentChange(state, "automation.redo");
          return { result: { applied: redone, state } };
        }
        const revision = s.execCommand(params as Docx4Command);
        const state = s.getState();
        this.emitDocumentChange(state, `automation.${params.op}`);
        return { result: { revision, state } };
      }

      case "setShellContext": {
        if (!isRecord(params)) {
          throw new EmbedRpcFailure("INVALID_PARAMS", "setShellContext requires an object");
        }
        const nextCtx: ShellContextState = { ...this.shellContext };
        if (params.theme === "light" || params.theme === "dark" || params.theme === "system") {
          nextCtx.theme = params.theme;
        }
        if (typeof params.locale === "string") {
          nextCtx.locale = params.locale;
        }
        if (Array.isArray(params.recentDocuments)) {
          nextCtx.recentDocuments = params.recentDocuments.filter(
            (item): item is { id: string; title: string } =>
              isRecord(item) && typeof item.id === "string" && typeof item.title === "string",
          );
        }
        this.shellContext = nextCtx;
        this.hooks.onShellContextChange?.(this.getShellContext());
        return { result: this.getShellContext() };
      }

      case "setDragOver": {
        const active =
          typeof params === "boolean"
            ? params
            : isRecord(params) && typeof params.active === "boolean"
              ? params.active
              : null;
        if (active === null) {
          throw new EmbedRpcFailure("INVALID_PARAMS", "setDragOver requires boolean or { active: boolean }");
        }
        this.dragOver = active;
        this.hooks.onDragOverChange?.(active);
        return { result: { active } };
      }

      case "getCaretRect": {
        const s = this.requireSession();
        const state = s.getState();
        const caret: Docx4CaretState = state.caret;
        return { result: caret };
      }

      case "readParagraphRange": {
        const s = this.requireSession();
        const opts = isRecord(params) ? params : {};
        const start =
          typeof opts.start === "number" && Number.isSafeInteger(opts.start) && opts.start >= 0
            ? opts.start
            : 0;
        const count =
          typeof opts.count === "number" && Number.isSafeInteger(opts.count) && opts.count >= 0
            ? opts.count
            : 50;
        const paragraphs: Docx4ParagraphRecord[] = s.readParagraphRange(start, count);
        return { result: { start, count, paragraphs } };
      }

      case "applyCopilotEdits": {
        const s = this.requireSession();
        const editsRaw = isRecord(params) ? params.edits : params;
        if (!Array.isArray(editsRaw)) {
          throw new EmbedRpcFailure("INVALID_PARAMS", "applyCopilotEdits requires { edits: [...] }");
        }
        const edits = editsRaw as Docx4CopilotEdit[];
        const revision = s.applyCopilotEdits(edits);
        const state = s.getState();
        this.emitDocumentChange(state, "applyCopilotEdits");
        return { result: { revision, state } };
      }

      case "enableHostFonts": {
        const syncOpts = isRecord(params) ? params : {};
        const syncResult = await syncHostFontsToWasm(this.bridge, this.fontBridge.provider, {
          registerBrowserFontFace: syncOpts.registerBrowserFontFace === true,
        });
        return { result: syncResult };
      }

      case "hostFontsReply": {
        return { result: this.fontBridge.reply(params) };
      }

      case "shell_shortcut": {
        if (!isRecord(params) || typeof params.key !== "string") {
          throw new EmbedRpcFailure("INVALID_PARAMS", "shell_shortcut requires { key: string }");
        }
        const payload: ShellShortcutEvent = {
          reason: "shell_shortcut",
          key: params.key,
          ctrlKey: Boolean(params.ctrlKey),
          metaKey: Boolean(params.metaKey),
          shiftKey: Boolean(params.shiftKey),
          altKey: Boolean(params.altKey),
        };
        this.hooks.onShellShortcut?.(payload);
        this.postEvent("shell_shortcut", payload);
        return { result: { handled: true, key: payload.key } };
      }

      case "shell_command": {
        if (!isRecord(params) || typeof params.command !== "string") {
          throw new EmbedRpcFailure("INVALID_PARAMS", "shell_command requires { command: string }");
        }
        const payload: ShellCommandEvent = {
          reason: "shell_command",
          command: params.command,
          args: isRecord(params.args) ? params.args : undefined,
        };
        this.hooks.onShellCommand?.(payload);
        this.postEvent("shell_command", payload);
        return { result: { handled: true, command: payload.command } };
      }

      default:
        throw new EmbedRpcFailure("METHOD_NOT_FOUND", `Unknown embed RPC method: ${method}`);
    }
  }

  public dispose(): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    this.unsubFonts();
    this.port.removeEventListener("message", this.onMessageBound);
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = null;
  }
}

export interface ShellHostFontHandler {
  list(): Promise<HostFontSnapshot> | HostFontSnapshot;
  read(face: string, revision: string): Promise<HostFontData> | HostFontData;
}

/**
 * Shell-side host office shell RPC client over a paired MessagePort.
 */
export class Docx4EmbedClient {
  public readonly sessionId: string;
  private readonly port: MessagePort;
  private readonly pending = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (err: Error) => void }
  >();
  private readonly eventListeners = new Map<string, Set<(payload: unknown) => void>>();
  private nextId = 1;
  private readonly onMessageBound: (event: MessageEvent) => void;

  public constructor(port: MessagePort, sessionId: string) {
    this.port = port;
    this.sessionId = sessionId;
    this.onMessageBound = (event: MessageEvent) => {
      this.handleMessage(event.data);
    };
    this.port.addEventListener("message", this.onMessageBound);
    this.port.start();
  }

  public static createConnectMessage(sessionId: string): EmbedConnectMessage {
    return {
      type: EMBED_CONNECT_TYPE,
      version: EMBED_PROTOCOL_VERSION,
      sessionId,
      capabilities: [...EMBED_CAPABILITIES],
    };
  }

  private handleMessage(raw: unknown): void {
    if (!isRecord(raw) || raw.sessionId !== this.sessionId) {
      return;
    }
    if (raw.type === EMBED_RESPONSE_TYPE && Number.isSafeInteger(raw.id)) {
      const waiter = this.pending.get(raw.id as number);
      if (!waiter) {
        return;
      }
      this.pending.delete(raw.id as number);
      if (isRecord(raw.error) && typeof raw.error.message === "string") {
        const err = new Error(`[${String(raw.error.code ?? "ERROR")}] ${raw.error.message}`);
        (err as { code?: string }).code = String(raw.error.code ?? "ERROR");
        waiter.reject(err);
      } else {
        waiter.resolve(raw.result);
      }
      return;
    }
    if (raw.type === EMBED_EVENT_TYPE && typeof raw.event === "string") {
      const listeners = this.eventListeners.get(raw.event);
      if (listeners) {
        for (const fn of listeners) {
          fn(raw.payload);
        }
      }
      const wildcard = this.eventListeners.get("*");
      if (wildcard) {
        for (const fn of wildcard) {
          fn({ event: raw.event, payload: raw.payload });
        }
      }
    }
  }

  public onEvent(event: string, listener: (payload: unknown) => void): () => void {
    let set = this.eventListeners.get(event);
    if (!set) {
      set = new Set();
      this.eventListeners.set(event, set);
    }
    set.add(listener);
    return () => {
      set?.delete(listener);
    };
  }

  public request<T = unknown>(
    method: string,
    params?: unknown,
    transfer?: Transferable[],
  ): Promise<T> {
    const id = this.nextId++;
    const envelope: EmbedRequestEnvelope = {
      type: EMBED_REQUEST_TYPE,
      version: EMBED_PROTOCOL_VERSION,
      sessionId: this.sessionId,
      id,
      method,
      params,
    };
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: (value) => resolve(value as T),
        reject,
      });
      if (transfer && transfer.length > 0) {
        this.port.postMessage(envelope, transfer);
      } else {
        this.port.postMessage(envelope);
      }
    });
  }

  /**
   * Attaches a shell-side `host-fonts-v1` responder that answers `shell_fonts` events
   * via `hostFontsReply` requests (transferring font `ArrayBuffer` zero-copy).
   */
  public attachHostFontResponder(handler: ShellHostFontHandler): () => void {
    return this.onEvent("shell_fonts", (payload) => {
      if (!isRecord(payload) || !Number.isSafeInteger(payload.requestId)) {
        return;
      }
      const requestId = payload.requestId as number;
      if (payload.op === "list") {
        void Promise.resolve(handler.list())
          .then((list) => this.request("hostFontsReply", { requestId, list }))
          .catch((err) =>
            this.request("hostFontsReply", {
              requestId,
              error: err instanceof Error ? err.message : String(err),
            }),
          );
      } else if (
        payload.op === "read" &&
        typeof payload.face === "string" &&
        typeof payload.revision === "string"
      ) {
        void Promise.resolve(handler.read(payload.face, payload.revision))
          .then((data) =>
            this.request("hostFontsReply", { requestId, data }, [data.bytes]),
          )
          .catch((err) =>
            this.request("hostFontsReply", {
              requestId,
              error: err instanceof Error ? err.message : String(err),
            }),
          );
      }
    });
  }

  public dispose(): void {
    this.port.removeEventListener("message", this.onMessageBound);
    for (const waiter of this.pending.values()) {
      waiter.reject(new Error("Docx4EmbedClient disposed"));
    }
    this.pending.clear();
    this.eventListeners.clear();
  }
}
