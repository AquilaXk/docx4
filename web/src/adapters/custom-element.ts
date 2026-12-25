// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Custom Element (`<docx4-viewer>`) adapter backed by Docx4WasmBridge + Canvas2D/WebGPU.
 */

import { Docx4Session, Docx4WasmBridge } from "../bridge";
import type { Docx4DocumentState, WasmBytesSource } from "../bridge";
import { Canvas2dPageRenderer } from "../canvas2d";
import type { PageViewportMetrics } from "../canvas2d";
import { WebGpuPageRenderer } from "../webgpu";

const BaseHTMLElement: typeof HTMLElement =
  typeof HTMLElement !== "undefined"
    ? HTMLElement
    : (class {} as unknown as typeof HTMLElement);

export class Docx4ViewerElement extends BaseHTMLElement {
  public static readonly observedAttributes = ["dpi", "zoom", "renderer", "page"] as const;

  private bridge: Docx4WasmBridge | null = null;
  private session: Docx4Session | null = null;
  private renderer: Canvas2dPageRenderer | WebGpuPageRenderer | null = null;
  private canvas: HTMLCanvasElement | null = null;
  private dpi = 150;
  private zoom = 1.0;
  private pageIndex = 0;
  private preferredRenderer: "canvas2d" | "webgpu" = "canvas2d";

  public connectedCallback(): void {
    if (!this.canvas && typeof document !== "undefined") {
      const root = this.shadowRoot ?? this.attachShadow({ mode: "open" });
      const canvas = document.createElement("canvas");
      canvas.setAttribute("part", "page-canvas");
      canvas.style.display = "block";
      canvas.style.backgroundColor = "#ffffff";
      root.appendChild(canvas);
      this.canvas = canvas;
    }
  }

  public disconnectedCallback(): void {
    this.dispose();
  }

  public attributeChangedCallback(name: string, _oldValue: string | null, newValue: string | null): void {
    if (newValue === null) return;
    if (name === "dpi") {
      const parsed = Number(newValue);
      if (Number.isFinite(parsed) && parsed >= 36 && parsed <= 600) {
        this.dpi = parsed;
        this.renderCurrentPage();
      }
    } else if (name === "zoom") {
      const parsed = Number(newValue);
      if (Number.isFinite(parsed) && parsed > 0) {
        this.zoom = parsed;
        this.renderer?.setZoom(parsed);
      }
    } else if (name === "page") {
      const parsed = Number.parseInt(newValue, 10);
      if (Number.isSafeInteger(parsed) && parsed >= 0) {
        this.pageIndex = parsed;
        this.renderCurrentPage();
      }
    } else if (name === "renderer" && (newValue === "canvas2d" || newValue === "webgpu")) {
      this.preferredRenderer = newValue;
    }
  }

  public async initialize(wasmSource?: WasmBytesSource, existingBridge?: Docx4WasmBridge): Promise<void> {
    if (!this.canvas) {
      this.connectedCallback();
    }
    if (!this.canvas) {
      throw new Error("Docx4ViewerElement requires a DOM environment with HTMLCanvasElement");
    }
    this.bridge = existingBridge ?? (await Docx4WasmBridge.load(wasmSource));
    this.renderer =
      this.preferredRenderer === "webgpu"
        ? await WebGpuPageRenderer.create(this.canvas, { zoom: this.zoom })
        : new Canvas2dPageRenderer(this.canvas, { zoom: this.zoom });
  }

  public openBytes(bytes: Uint8Array | ArrayBuffer): Docx4DocumentState {
    if (!this.bridge) {
      throw new Error("Docx4ViewerElement.initialize() must be called before openBytes()");
    }
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = this.bridge.openBytes(bytes);
    this.pageIndex = 0;
    this.renderCurrentPage();
    return this.session.getState();
  }

  public createBlank(): Docx4DocumentState {
    if (!this.bridge) {
      throw new Error("Docx4ViewerElement.initialize() must be called before createBlank()");
    }
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = this.bridge.createBlank();
    this.pageIndex = 0;
    this.renderCurrentPage();
    return this.session.getState();
  }

  public renderCurrentPage(): PageViewportMetrics | null {
    if (!this.session || this.session.isClosed || !this.renderer) {
      return null;
    }
    const total = this.session.pageCount();
    const clamped = Math.max(0, Math.min(total - 1, this.pageIndex));
    this.pageIndex = clamped;
    const state = this.session.getState();
    const frame = this.session.renderPageRgba(clamped, this.dpi);
    return this.renderer.present(frame, state.caret);
  }

  public getSession(): Docx4Session | null {
    return this.session;
  }

  public exportDocx(): Uint8Array {
    if (!this.session) throw new Error("No active document session");
    return this.session.exportDocx();
  }

  public exportPdf(): Uint8Array {
    if (!this.session) throw new Error("No active document session");
    return this.session.exportPdf();
  }

  public dispose(): void {
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = null;
    this.renderer?.dispose();
    this.renderer = null;
  }
}

export function defineDocx4ViewerElement(tagName?: string): boolean {
  const name = tagName ?? "docx4-viewer";
  if (typeof customElements === "undefined") {
    return false;
  }
  if (!customElements.get(name)) {
    customElements.define(name, Docx4ViewerElement);
    return true;
  }
  return false;
}
