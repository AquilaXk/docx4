// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Vue 3 `defineComponent`-compatible adapter for `@consorsoffice/docx4-wasm`.
 */

import { Docx4Session, Docx4WasmBridge } from "../bridge";
import type { Docx4DocumentState, WasmBytesSource } from "../bridge";
import { Canvas2dPageRenderer } from "../canvas2d";
import { WebGpuPageRenderer } from "../webgpu";

export interface VueRef<T> {
  value: T;
}

export interface VueLikeApi {
  ref<T>(value: T): VueRef<T>;
  onMounted(fn: () => void | Promise<void>): void;
  onBeforeUnmount(fn: () => void): void;
  watch<T>(source: () => T, cb: (value: T) => void): void;
  h(type: string, props?: Record<string, unknown> | null, children?: unknown): unknown;
}

export interface Docx4VueProps {
  wasmSource?: WasmBytesSource;
  bridge?: Docx4WasmBridge;
  documentBytes?: Uint8Array | ArrayBuffer | null;
  pageIndex?: number;
  dpi?: number;
  zoom?: number;
  renderer?: "canvas2d" | "webgpu";
}

export interface Docx4VueContext {
  emit(event: "ready" | "state-change" | "error", payload: unknown): void;
  expose?(exposed: Record<string, unknown>): void;
}

export interface Docx4VueComponentDefinition {
  name: string;
  props: readonly string[];
  emits: readonly string[];
  setup(props: Docx4VueProps, ctx: Docx4VueContext): () => unknown;
}

export function createDocx4VueComponent(vue: VueLikeApi): Docx4VueComponentDefinition {
  return {
    name: "Docx4Viewer",
    props: ["wasmSource", "bridge", "documentBytes", "pageIndex", "dpi", "zoom", "renderer"],
    emits: ["ready", "state-change", "error"],
    setup(props: Docx4VueProps, ctx: Docx4VueContext): () => unknown {
      const canvasEl = vue.ref<HTMLCanvasElement | null>(null);
      const status = vue.ref<string>("initializing");
      let bridge: Docx4WasmBridge | null = null;
      let session: Docx4Session | null = null;
      let renderer: Canvas2dPageRenderer | WebGpuPageRenderer | null = null;

      const renderCurrent = (): void => {
        if (!session || session.isClosed || !renderer) return;
        const page = Math.max(0, Math.min(session.pageCount() - 1, props.pageIndex ?? 0));
        const dpi = props.dpi ?? 150;
        const state = session.getState();
        const frame = session.renderPageRgba(page, dpi);
        renderer.present(frame, state.caret);
      };

      const loadBytes = (bytes: Uint8Array | ArrayBuffer): Docx4DocumentState => {
        if (!bridge) throw new Error("Docx4WasmBridge not initialized");
        if (session && !session.isClosed) {
          session.close();
        }
        session = bridge.openBytes(bytes);
        renderCurrent();
        const state = session.getState();
        ctx.emit("state-change", state);
        return state;
      };

      const createBlank = (): Docx4DocumentState => {
        if (!bridge) throw new Error("Docx4WasmBridge not initialized");
        if (session && !session.isClosed) {
          session.close();
        }
        session = bridge.createBlank();
        renderCurrent();
        const state = session.getState();
        ctx.emit("state-change", state);
        return state;
      };

      ctx.expose?.({
        loadBytes,
        createBlank,
        renderCurrent,
        getSession: () => session,
      });

      vue.onMounted(async () => {
        const canvas = canvasEl.value;
        if (!canvas) return;
        try {
          bridge = props.bridge ?? (await Docx4WasmBridge.load(props.wasmSource));
          renderer =
            props.renderer === "webgpu"
              ? await WebGpuPageRenderer.create(canvas, { zoom: props.zoom ?? 1 })
              : new Canvas2dPageRenderer(canvas, { zoom: props.zoom ?? 1 });
          status.value = `ready:${renderer.backend}`;
          ctx.emit("ready", { backend: renderer.backend, bridge });
          if (props.documentBytes) {
            loadBytes(props.documentBytes);
          } else {
            createBlank();
          }
        } catch (err) {
          const error = err instanceof Error ? err : new Error(String(err));
          status.value = `error:${error.message}`;
          ctx.emit("error", error);
        }
      });

      vue.watch(
        () => props.documentBytes,
        (nextBytes) => {
          if (nextBytes && bridge) {
            loadBytes(nextBytes);
          }
        },
      );

      vue.watch(
        () => [props.pageIndex, props.dpi, props.zoom] as const,
        ([, , nextZoom]) => {
          if (renderer && typeof nextZoom === "number") {
            renderer.setZoom(nextZoom);
          }
          renderCurrent();
        },
      );

      vue.onBeforeUnmount(() => {
        if (session && !session.isClosed) {
          session.close();
        }
        session = null;
        renderer?.dispose();
        renderer = null;
      });

      return () =>
        vue.h(
          "div",
          {
            class: "docx4-vue-viewer",
            "data-docx4-status": status.value,
          },
          [
            vue.h("canvas", {
              ref: canvasEl,
              class: "docx4-page-canvas",
            }),
          ],
        );
    },
  };
}
