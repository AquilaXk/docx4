// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * React adapter for `@consorsoffice/docx4-wasm` using `createElement` + hooks
 * (zero JSX transform or runtime React bundle dependency).
 */

import { Docx4Session, Docx4WasmBridge } from "../bridge";
import type { Docx4DocumentState, WasmBytesSource } from "../bridge";
import { Canvas2dPageRenderer } from "../canvas2d";
import type { PageViewportMetrics } from "../canvas2d";
import { WebGpuPageRenderer } from "../webgpu";

export interface ReactLikeApi {
  createElement(
    type: string | ((props: Record<string, unknown>) => unknown),
    props?: Record<string, unknown> | null,
    ...children: unknown[]
  ): unknown;
  useRef<T>(initialValue: T): { current: T };
  useEffect(effect: () => void | (() => void), deps?: readonly unknown[]): void;
  useState<T>(initialValue: T): [T, (next: T) => void];
}

export interface Docx4ReactViewerProps {
  wasmSource?: WasmBytesSource;
  bridge?: Docx4WasmBridge;
  documentBytes?: Uint8Array | ArrayBuffer | null;
  pageIndex?: number;
  dpi?: number;
  zoom?: number;
  renderer?: "canvas2d" | "webgpu";
  className?: string;
  onReady?: (controller: Docx4ReactController) => void;
  onStateChange?: (state: Docx4DocumentState) => void;
  onError?: (error: Error) => void;
}

export class Docx4ReactController {
  public readonly bridge: Docx4WasmBridge;
  private readonly renderer: Canvas2dPageRenderer | WebGpuPageRenderer;
  private session: Docx4Session | null = null;
  private pageIndex = 0;
  private dpi = 150;

  public constructor(
    bridge: Docx4WasmBridge,
    renderer: Canvas2dPageRenderer | WebGpuPageRenderer,
    dpi?: number,
  ) {
    this.bridge = bridge;
    this.renderer = renderer;
    this.dpi = dpi ?? 150;
  }

  public get backend(): "canvas2d" | "webgpu" {
    return this.renderer.backend;
  }

  public getSession(): Docx4Session | null {
    return this.session;
  }

  public openBytes(bytes: Uint8Array | ArrayBuffer): Docx4DocumentState {
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = this.bridge.openBytes(bytes);
    this.pageIndex = 0;
    this.renderPage(0);
    return this.session.getState();
  }

  public createBlank(): Docx4DocumentState {
    if (this.session && !this.session.isClosed) {
      this.session.close();
    }
    this.session = this.bridge.createBlank();
    this.pageIndex = 0;
    this.renderPage(0);
    return this.session.getState();
  }

  public renderPage(pageIndex?: number, dpi?: number): PageViewportMetrics | null {
    if (!this.session || this.session.isClosed) {
      return null;
    }
    const total = this.session.pageCount();
    const clamped = Math.max(0, Math.min(total - 1, pageIndex ?? this.pageIndex));
    const resolvedDpi = dpi ?? this.dpi;
    this.pageIndex = clamped;
    this.dpi = resolvedDpi;
    const state = this.session.getState();
    const frame = this.session.renderPageRgba(clamped, resolvedDpi);
    return this.renderer.present(frame, state.caret);
  }

  public setZoom(zoom: number): void {
    this.renderer.setZoom(zoom);
  }

  public undo(): boolean {
    if (!this.session) return false;
    const ok = this.session.undo();
    if (ok) this.renderPage();
    return ok;
  }

  public redo(): boolean {
    if (!this.session) return false;
    const ok = this.session.redo();
    if (ok) this.renderPage();
    return ok;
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
    this.renderer.dispose();
  }
}

export function createDocx4ViewerComponent(
  react: ReactLikeApi,
): (props: Docx4ReactViewerProps) => unknown {
  return function Docx4Viewer(props: Docx4ReactViewerProps): unknown {
    const canvasRef = react.useRef<HTMLCanvasElement | null>(null);
    const controllerRef = react.useRef<Docx4ReactController | null>(null);
    const [status, setStatus] = react.useState<string>("initializing");

    react.useEffect(() => {
      let cancelled = false;

      async function boot(): Promise<void> {
        const canvas = canvasRef.current;
        if (!canvas) return;
        try {
          const bridge = props.bridge ?? (await Docx4WasmBridge.load(props.wasmSource));
          if (cancelled) return;
          const renderer =
            props.renderer === "webgpu"
              ? await WebGpuPageRenderer.create(canvas, { zoom: props.zoom ?? 1 })
              : new Canvas2dPageRenderer(canvas, { zoom: props.zoom ?? 1 });
          if (cancelled) {
            renderer.dispose();
            return;
          }
          const controller = new Docx4ReactController(bridge, renderer, props.dpi ?? 150);
          controllerRef.current = controller;
          setStatus(`ready:${renderer.backend}`);
          props.onReady?.(controller);

          const state = props.documentBytes
            ? controller.openBytes(props.documentBytes)
            : controller.createBlank();
          props.onStateChange?.(state);
        } catch (err) {
          const error = err instanceof Error ? err : new Error(String(err));
          setStatus(`error:${error.message}`);
          props.onError?.(error);
        }
      }

      void boot();
      return () => {
        cancelled = true;
        controllerRef.current?.dispose();
        controllerRef.current = null;
      };
    }, [props.bridge, props.wasmSource, props.renderer]);

    react.useEffect(() => {
      const controller = controllerRef.current;
      if (!controller) return;
      if (props.documentBytes) {
        const state = controller.openBytes(props.documentBytes);
        props.onStateChange?.(state);
      }
    }, [props.documentBytes]);

    react.useEffect(() => {
      const controller = controllerRef.current;
      if (!controller) return;
      if (typeof props.zoom === "number") {
        controller.setZoom(props.zoom);
      }
      controller.renderPage(props.pageIndex ?? 0, props.dpi ?? 150);
    }, [props.pageIndex, props.dpi, props.zoom]);

    return react.createElement(
      "div",
      {
        className: props.className ?? "docx4-react-viewer",
        "data-docx4-status": status,
      },
      react.createElement("canvas", {
        ref: canvasRef,
        className: "docx4-page-canvas",
      }),
    );
  };
}
