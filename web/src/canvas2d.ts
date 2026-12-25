// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Concrete Canvas2D zero-copy RGBA8 page renderer with DPR scaling and caret overlay.
 */

import type { Docx4CaretState, Docx4RenderedPage } from "./bridge";

export interface Canvas2dRenderOptions {
  /** Display zoom multiplier (1.0 = 100%). */
  zoom?: number;
  /** Override device pixel ratio (defaults to window.devicePixelRatio or 1). */
  dpr?: number;
  /** Caret stroke color when drawCaret is called. */
  caretColor?: string;
}

export interface PageViewportMetrics {
  pixelWidth: number;
  pixelHeight: number;
  cssWidth: number;
  cssHeight: number;
  dpr: number;
  zoom: number;
  dpi: number;
}

export class Canvas2dPageRenderer {
  public readonly canvas: HTMLCanvasElement;
  public readonly ctx: CanvasRenderingContext2D;
  public readonly backend = "canvas2d" as const;
  private zoom: number;
  private dpr: number;
  private caretColor: string;
  private lastViewport: PageViewportMetrics | null = null;
  private fallbackImageData: ImageData | null = null;

  public constructor(canvas: HTMLCanvasElement, options?: Canvas2dRenderOptions) {
    const ctx = canvas.getContext("2d", { alpha: true });
    if (!ctx) {
      throw new Error("Canvas2dPageRenderer: failed to acquire 2D rendering context");
    }
    this.canvas = canvas;
    this.ctx = ctx;
    this.zoom = options?.zoom ?? 1.0;
    const defaultDpr =
      typeof globalThis !== "undefined" &&
      "devicePixelRatio" in globalThis &&
      typeof globalThis.devicePixelRatio === "number" &&
      globalThis.devicePixelRatio > 0
        ? globalThis.devicePixelRatio
        : 1;
    this.dpr = options?.dpr ?? defaultDpr;
    this.caretColor = options?.caretColor ?? "#1d4ed8";
  }

  public setZoom(zoom: number): void {
    if (!Number.isFinite(zoom) || zoom <= 0) {
      throw new RangeError(`Invalid zoom factor: ${String(zoom)}`);
    }
    this.zoom = zoom;
    if (this.lastViewport) {
      this.applyCssDimensions(this.lastViewport.pixelWidth, this.lastViewport.pixelHeight);
    }
  }

  public getViewport(): PageViewportMetrics | null {
    return this.lastViewport;
  }

  private applyCssDimensions(pixelWidth: number, pixelHeight: number): { cssWidth: number; cssHeight: number } {
    const cssWidth = Math.max(1, Math.round((pixelWidth / this.dpr) * this.zoom));
    const cssHeight = Math.max(1, Math.round((pixelHeight / this.dpr) * this.zoom));
    if (this.canvas.style) {
      this.canvas.style.width = `${cssWidth}px`;
      this.canvas.style.height = `${cssHeight}px`;
    }
    return { cssWidth, cssHeight };
  }

  public present(frame: Docx4RenderedPage, caret?: Docx4CaretState | null): PageViewportMetrics {
    if (this.canvas.width !== frame.width) {
      this.canvas.width = frame.width;
    }
    if (this.canvas.height !== frame.height) {
      this.canvas.height = frame.height;
    }

    const { cssWidth, cssHeight } = this.applyCssDimensions(frame.width, frame.height);

    // Zero-copy ImageData directly over WebAssembly linear memory when backed by ArrayBuffer.
    let imageData: ImageData;
    if (
      typeof ImageData !== "undefined" &&
      !(typeof SharedArrayBuffer !== "undefined" && frame.rgba.buffer instanceof SharedArrayBuffer)
    ) {
      try {
        imageData = new ImageData(
          frame.rgba as Uint8ClampedArray<ArrayBuffer>,
          frame.width,
          frame.height,
        );
      } catch {
        imageData = this.copyIntoReusableImageData(frame);
      }
    } else {
      imageData = this.copyIntoReusableImageData(frame);
    }

    this.ctx.putImageData(imageData, 0, 0);

    if (caret && caret.page === frame.pageIndex) {
      this.drawCaret(caret, frame.dpi);
    }

    this.lastViewport = {
      pixelWidth: frame.width,
      pixelHeight: frame.height,
      cssWidth,
      cssHeight,
      dpr: this.dpr,
      zoom: this.zoom,
      dpi: frame.dpi,
    };
    return this.lastViewport;
  }

  private copyIntoReusableImageData(frame: Docx4RenderedPage): ImageData {
    if (
      !this.fallbackImageData ||
      this.fallbackImageData.width !== frame.width ||
      this.fallbackImageData.height !== frame.height
    ) {
      this.fallbackImageData = this.ctx.createImageData(frame.width, frame.height);
    }
    this.fallbackImageData.data.set(frame.rgba);
    return this.fallbackImageData;
  }

  public drawCaret(caret: Docx4CaretState, dpi: number, color?: string): void {
    const scale = dpi / 72;
    const x = Math.round(caret.x * scale);
    const y = Math.round(caret.y * scale);
    const h = Math.max(8, Math.round(caret.height * scale));
    const width = Math.max(2, Math.round(scale));
    this.ctx.save();
    this.ctx.fillStyle = color ?? this.caretColor;
    this.ctx.fillRect(x, y, width, h);
    this.ctx.restore();
  }

  public clear(): void {
    this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }

  public dispose(): void {
    this.fallbackImageData = null;
    this.lastViewport = null;
  }
}
