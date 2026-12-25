// SPDX-License-Identifier: MIT OR Apache-2.0
/**
 * Concrete WebGPU RGBA8 textured-quad page renderer with automatic Canvas2D fallback.
 */

import type { Docx4CaretState, Docx4RenderedPage } from "./bridge";
import { Canvas2dPageRenderer } from "./canvas2d";
import type { Canvas2dRenderOptions, PageViewportMetrics } from "./canvas2d";

export interface WebGpuNavigatorLike {
  gpu?: {
    requestAdapter(): Promise<WebGpuAdapterLike | null>;
    getPreferredCanvasFormat(): string;
  };
}

export interface WebGpuAdapterLike {
  requestDevice(): Promise<WebGpuDeviceLike>;
}

export interface WebGpuTextureLike {
  createView(): unknown;
  destroy(): void;
}

export interface WebGpuDeviceLike {
  queue: {
    writeTexture(
      destination: { texture: WebGpuTextureLike },
      data: BufferSource,
      dataLayout: { offset?: number; bytesPerRow: number; rowsPerImage?: number },
      size: { width: number; height: number; depthOrArrayLayers?: number },
    ): void;
    submit(commandBuffers: unknown[]): void;
  };
  createShaderModule(desc: { code: string }): unknown;
  createSampler(desc: Record<string, unknown>): unknown;
  createTexture(desc: Record<string, unknown>): WebGpuTextureLike;
  createRenderPipeline(desc: Record<string, unknown>): {
    getBindGroupLayout(index: number): unknown;
  };
  createBindGroup(desc: Record<string, unknown>): unknown;
  createCommandEncoder(): {
    beginRenderPass(desc: Record<string, unknown>): {
      setPipeline(pipeline: unknown): void;
      setBindGroup(index: number, bindGroup: unknown): void;
      draw(vertexCount: number, instanceCount?: number, firstVertex?: number, firstInstance?: number): void;
      end(): void;
    };
    finish(): unknown;
  };
  destroy?(): void;
}

export interface WebGpuCanvasContextLike {
  configure(config: {
    device: WebGpuDeviceLike;
    format: string;
    alphaMode?: "opaque" | "premultiplied";
  }): void;
  getCurrentTexture(): WebGpuTextureLike;
}

export const DOCX4_WEBGPU_WGSL: string = /* wgsl */ `
struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
  var positions = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>(-1.0,  1.0),
    vec2<f32>(-1.0,  1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
  );
  var uvs = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(1.0, 0.0),
  );
  var out: VsOut;
  out.pos = vec4<f32>(positions[vid], 0.0, 1.0);
  out.uv = uvs[vid];
  return out;
}

@group(0) @binding(0) var page_sampler: sampler;
@group(0) @binding(1) var page_tex: texture_2d<f32>;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  return textureSample(page_tex, page_sampler, in.uv);
}
`;

const GPU_TEXTURE_USAGE_TEXTURE_BINDING = 0x04;
const GPU_TEXTURE_USAGE_COPY_DST = 0x02;

function alignBytesPerRow(unalignedBytesPerRow: number): number {
  return Math.ceil(unalignedBytesPerRow / 256) * 256;
}

export interface WebGpuRenderOptions extends Canvas2dRenderOptions {
  /** When true (default), falls back to Canvas2dPageRenderer if WebGPU is unavailable. */
  allowCanvas2dFallback?: boolean;
}

export class WebGpuPageRenderer {
  public readonly canvas: HTMLCanvasElement;
  public readonly backend: "webgpu" | "canvas2d";
  private readonly device: WebGpuDeviceLike | null;
  private readonly gpuContext: WebGpuCanvasContextLike | null;
  private readonly pipeline: { getBindGroupLayout(index: number): unknown } | null;
  private readonly sampler: unknown;
  private readonly fallback: Canvas2dPageRenderer | null;
  private texture: WebGpuTextureLike | null = null;
  private bindGroup: unknown = null;
  private texWidth = 0;
  private texHeight = 0;
  private uploadScratch: Uint8Array | null = null;
  private zoom: number;
  private dpr: number;
  private lastViewport: PageViewportMetrics | null = null;

  private constructor(
    canvas: HTMLCanvasElement,
    backend: "webgpu" | "canvas2d",
    device: WebGpuDeviceLike | null,
    gpuContext: WebGpuCanvasContextLike | null,
    pipeline: { getBindGroupLayout(index: number): unknown } | null,
    sampler: unknown,
    fallback: Canvas2dPageRenderer | null,
    options?: WebGpuRenderOptions,
  ) {
    this.canvas = canvas;
    this.backend = backend;
    this.device = device;
    this.gpuContext = gpuContext;
    this.pipeline = pipeline;
    this.sampler = sampler;
    this.fallback = fallback;
    this.zoom = options?.zoom ?? 1.0;
    const defaultDpr =
      typeof globalThis !== "undefined" &&
      "devicePixelRatio" in globalThis &&
      typeof globalThis.devicePixelRatio === "number" &&
      globalThis.devicePixelRatio > 0
        ? globalThis.devicePixelRatio
        : 1;
    this.dpr = options?.dpr ?? defaultDpr;
  }

  public static async create(
    canvas: HTMLCanvasElement,
    options?: WebGpuRenderOptions,
  ): Promise<WebGpuPageRenderer> {
    const allowFallback = options?.allowCanvas2dFallback ?? true;
    const nav = (globalThis as { navigator?: WebGpuNavigatorLike }).navigator;
    if (nav?.gpu) {
      try {
        const adapter = await nav.gpu.requestAdapter();
        if (adapter) {
          const device = await adapter.requestDevice();
          const gpuContext = canvas.getContext("webgpu") as unknown as WebGpuCanvasContextLike | null;
          if (gpuContext) {
            const format = nav.gpu.getPreferredCanvasFormat();
            gpuContext.configure({ device, format, alphaMode: "premultiplied" });
            const shaderModule = device.createShaderModule({ code: DOCX4_WEBGPU_WGSL });
            const pipeline = device.createRenderPipeline({
              layout: "auto",
              vertex: { module: shaderModule, entryPoint: "vs_main" },
              fragment: {
                module: shaderModule,
                entryPoint: "fs_main",
                targets: [{ format }],
              },
              primitive: { topology: "triangle-list" },
            });
            const sampler = device.createSampler({
              magFilter: "linear",
              minFilter: "linear",
              addressModeU: "clamp-to-edge",
              addressModeV: "clamp-to-edge",
            });
            return new WebGpuPageRenderer(
              canvas,
              "webgpu",
              device,
              gpuContext,
              pipeline,
              sampler,
              null,
              options,
            );
          }
        }
      } catch {
        if (!allowFallback) {
          throw new Error("WebGpuPageRenderer: failed to initialize WebGPU device/pipeline");
        }
      }
    }

    if (!allowFallback) {
      throw new Error("WebGpuPageRenderer: WebGPU is unavailable in this environment");
    }
    const fallback = new Canvas2dPageRenderer(canvas, options);
    return new WebGpuPageRenderer(canvas, "canvas2d", null, null, null, null, fallback, options);
  }

  public setZoom(zoom: number): void {
    if (!Number.isFinite(zoom) || zoom <= 0) {
      throw new RangeError(`Invalid zoom factor: ${String(zoom)}`);
    }
    this.zoom = zoom;
    if (this.fallback) {
      this.fallback.setZoom(zoom);
      this.lastViewport = this.fallback.getViewport();
      return;
    }
    if (this.lastViewport && this.canvas.style) {
      const cssWidth = Math.max(1, Math.round((this.lastViewport.pixelWidth / this.dpr) * this.zoom));
      const cssHeight = Math.max(1, Math.round((this.lastViewport.pixelHeight / this.dpr) * this.zoom));
      this.canvas.style.width = `${cssWidth}px`;
      this.canvas.style.height = `${cssHeight}px`;
      this.lastViewport = { ...this.lastViewport, cssWidth, cssHeight, zoom: this.zoom };
    }
  }

  public getViewport(): PageViewportMetrics | null {
    return this.fallback ? this.fallback.getViewport() : this.lastViewport;
  }

  private ensureTexture(width: number, height: number): void {
    if (!this.device || !this.pipeline) {
      return;
    }
    if (this.texture && this.texWidth === width && this.texHeight === height) {
      return;
    }
    if (this.texture) {
      this.texture.destroy();
    }
    this.texture = this.device.createTexture({
      size: { width, height, depthOrArrayLayers: 1 },
      format: "rgba8unorm",
      usage: GPU_TEXTURE_USAGE_TEXTURE_BINDING | GPU_TEXTURE_USAGE_COPY_DST,
    });
    this.bindGroup = this.device.createBindGroup({
      layout: this.pipeline.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: this.sampler },
        { binding: 1, resource: this.texture.createView() },
      ],
    });
    this.texWidth = width;
    this.texHeight = height;
  }

  public present(frame: Docx4RenderedPage, caret?: Docx4CaretState | null): PageViewportMetrics {
    if (this.fallback) {
      this.lastViewport = this.fallback.present(frame, caret);
      return this.lastViewport;
    }
    if (!this.device || !this.gpuContext || !this.pipeline) {
      throw new Error("WebGpuPageRenderer is not initialized");
    }

    if (this.canvas.width !== frame.width) {
      this.canvas.width = frame.width;
    }
    if (this.canvas.height !== frame.height) {
      this.canvas.height = frame.height;
    }
    const cssWidth = Math.max(1, Math.round((frame.width / this.dpr) * this.zoom));
    const cssHeight = Math.max(1, Math.round((frame.height / this.dpr) * this.zoom));
    if (this.canvas.style) {
      this.canvas.style.width = `${cssWidth}px`;
      this.canvas.style.height = `${cssHeight}px`;
    }

    this.ensureTexture(frame.width, frame.height);
    const unalignedRow = frame.width * 4;
    const alignedRow = alignBytesPerRow(unalignedRow);

    if (alignedRow === unalignedRow) {
      this.device.queue.writeTexture(
        { texture: this.texture as WebGpuTextureLike },
        frame.rgba as Uint8ClampedArray<ArrayBuffer>,
        { offset: 0, bytesPerRow: alignedRow, rowsPerImage: frame.height },
        { width: frame.width, height: frame.height, depthOrArrayLayers: 1 },
      );
    } else {
      const needed = alignedRow * frame.height;
      if (!this.uploadScratch || this.uploadScratch.byteLength < needed) {
        this.uploadScratch = new Uint8Array(needed);
      }
      for (let y = 0; y < frame.height; y += 1) {
        const srcOff = y * unalignedRow;
        this.uploadScratch.set(frame.rgba.subarray(srcOff, srcOff + unalignedRow), y * alignedRow);
      }
      this.device.queue.writeTexture(
        { texture: this.texture as WebGpuTextureLike },
        this.uploadScratch.subarray(0, needed) as Uint8Array<ArrayBuffer>,
        { offset: 0, bytesPerRow: alignedRow, rowsPerImage: frame.height },
        { width: frame.width, height: frame.height, depthOrArrayLayers: 1 },
      );
    }

    const encoder = this.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: this.gpuContext.getCurrentTexture().createView(),
          loadOp: "clear",
          storeOp: "store",
          clearValue: { r: 1, g: 1, b: 1, a: 1 },
        },
      ],
    });
    pass.setPipeline(this.pipeline);
    pass.setBindGroup(0, this.bindGroup);
    pass.draw(6, 1, 0, 0);
    pass.end();
    this.device.queue.submit([encoder.finish()]);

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

  public dispose(): void {
    if (this.texture) {
      this.texture.destroy();
      this.texture = null;
    }
    if (this.fallback) {
      this.fallback.dispose();
    }
    this.bindGroup = null;
    this.uploadScratch = null;
    this.lastViewport = null;
  }
}
