/**
 * Host-provided `liquid-rust` GPU (WebGPU/WASM) Liquid Glass client.
 *
 * MCUGL Launcher bundles the compiled `liquid-rust` WebGPU runtime and serves it
 * over the `mcugl-host://` protocol, injecting `window.__MCUGL_LIQUID_GLASS__`
 * into both the official frontend and third-party `.mcuglf` frontpacks.
 */

export type LiquidGlassMaterial = "regular" | "clear" | "clear-bar" | "tinted" | "identity";

/** Descriptor injected by the launcher host into `window.__MCUGL_LIQUID_GLASS__`. */
export interface LiquidGlassRuntimeInfo {
  engine: "liquid-rust" | string;
  version: string;
  backend: "webgpu" | string;
  moduleUrl: string;
  wasmUrl: string;
}

export interface LiquidGlassRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface LiquidGlassAppearance {
  /** 0 = ultra clear, 0.5 = default, 1 = fully tinted. */
  transparency?: number;
  dark?: boolean;
  reduceTransparency?: boolean;
  increaseContrast?: boolean;
  reduceMotion?: boolean;
  /** Whether small glass widgets flip light/dark with underlying content. */
  adaptToContent?: boolean;
}

export interface LiquidGlassAddOptions extends LiquidGlassRect {
  /** Corner radius in CSS pixels. Negative values (default `-1`) produce a capsule. */
  radius?: number;
  material?: LiquidGlassMaterial;
  /** 0xRRGGBB tint color (used when `material === "tinted"`). */
  tint?: number;
  interactive?: boolean;
  lens?: boolean;
  /** Container handle from `addContainer()`, or `-1` for none. */
  container?: number;
  z?: number;
}

export interface LiquidGlassMorphOptions extends LiquidGlassRect {
  radius?: number;
  material?: LiquidGlassMaterial;
  tint?: number;
  z?: number;
}

/** Raw wasm-bindgen `LiquidGlass` instance exposed by the host runtime. */
export interface RawLiquidGlassInstance {
  resize(width: number, height: number, scale: number, background?: ImageBitmap): void;
  updateContent(background: ImageBitmap): void;
  addContainer(spacing: number, z: number): number;
  setContainerSpacing(container: number, spacing: number): void;
  setPhysics(on: boolean): void;
  setGlassOnGlass(on: boolean): void;
  add(
    x: number,
    y: number,
    w: number,
    h: number,
    radius: number,
    material: string,
    tint: number,
    interactive: boolean,
    lens: boolean,
    container: number,
    z: number,
  ): number;
  expandFrom(
    source: number,
    x: number,
    y: number,
    w: number,
    h: number,
    radius: number,
    material: string,
    tint: number,
  ): number;
  collapseInto(id: number, target: number): void;
  morphFrom(
    source: number,
    x: number,
    y: number,
    w: number,
    h: number,
    radius: number,
    material: string,
    tint: number,
    z: number,
  ): number;
  shrinkInto(id: number, target: number): void;
  setFrame(id: number, x: number, y: number, w: number, h: number): void;
  place(id: number, x: number, y: number, w: number, h: number): void;
  setMaterial(id: number, material: string, tint: number, duration: number): void;
  remove(id: number): void;
  clear(): void;
  pointerDown(x: number, y: number): number;
  pointerMove(x: number, y: number): void;
  pointerUp(): void;
  setAppearance(
    transparency: number,
    dark: boolean,
    reduceTransparency: boolean,
    increaseContrast: boolean,
    reduceMotion: boolean,
    adaptToContent: boolean,
  ): void;
  setLightAngle(degrees: number): void;
  frame(dt: number): boolean;
  free?: () => void;
}

export interface LiquidGlassWasmModule {
  default(moduleOrPath?: string | URL | Response | BufferSource | WebAssembly.Module): Promise<unknown>;
  LiquidGlass: {
    create(
      canvas: HTMLCanvasElement,
      background: ImageBitmap,
      scale: number,
    ): Promise<RawLiquidGlassInstance>;
  };
}

export interface LiquidGlassSurfaceOptions {
  canvas: HTMLCanvasElement;
  background: ImageBitmap;
  /** Device pixel ratio; defaults to `window.devicePixelRatio || 1`. */
  scale?: number;
  appearance?: LiquidGlassAppearance;
  physics?: boolean;
  glassOnGlass?: boolean;
  /** Optional runtime override (useful for browser dev/demo outside the desktop host). */
  runtime?: Partial<LiquidGlassRuntimeInfo>;
}

type LiquidGlassGlobalHolder = {
  __MCUGL_LIQUID_GLASS__?: LiquidGlassRuntimeInfo | null;
};

function globalHolder(): LiquidGlassGlobalHolder {
  return globalThis as unknown as LiquidGlassGlobalHolder;
}

/** Returns the host-injected `liquid-rust` runtime descriptor, or `null` if unavailable. */
export function liquidGlassRuntime(): LiquidGlassRuntimeInfo | null {
  const info = globalHolder().__MCUGL_LIQUID_GLASS__;
  if (!info || typeof info.moduleUrl !== "string" || typeof info.wasmUrl !== "string") {
    return null;
  }
  return info;
}

/** Returns true when the current WebView/browser exposes WebGPU (`navigator.gpu`). */
export function isWebGpuAvailable(): boolean {
  return typeof navigator !== "undefined" && "gpu" in navigator && Boolean((navigator as Navigator & { gpu?: unknown }).gpu);
}

/**
 * Returns true when both the host `liquid-rust` runtime and WebGPU are available.
 * Pass `runtime` if loading from a custom URL outside MCUGL Launcher.
 */
export function isLiquidGlassAvailable(runtime?: Partial<LiquidGlassRuntimeInfo>): boolean {
  if (!isWebGpuAvailable()) return false;
  if (runtime?.moduleUrl && runtime?.wasmUrl) return true;
  return liquidGlassRuntime() !== null;
}

const loadedModules = new Map<string, Promise<LiquidGlassWasmModule>>();

/**
 * Dynamically imports and initializes the host-provided `liquid-rust` WASM runtime.
 * Results are cached per `(moduleUrl, wasmUrl)` pair.
 */
export async function loadLiquidGlassEngine(
  runtimeOverride?: Partial<LiquidGlassRuntimeInfo>,
): Promise<LiquidGlassWasmModule> {
  if (!isWebGpuAvailable()) {
    throw new Error("WebGPU is not available in this browser/WebView environment.");
  }
  const host = liquidGlassRuntime();
  const moduleUrl = runtimeOverride?.moduleUrl ?? host?.moduleUrl;
  const wasmUrl = runtimeOverride?.wasmUrl ?? host?.wasmUrl;
  if (!moduleUrl || !wasmUrl) {
    throw new Error(
      "MCUGL Liquid Glass host runtime is not available: open this frontend inside MCUGL Launcher or pass runtime URLs.",
    );
  }

  const cacheKey = `${moduleUrl}|${wasmUrl}`;
  const existing = loadedModules.get(cacheKey);
  if (existing) return existing;

  const loading = (async () => {
    // Use Function-wrapped dynamic import so bundlers (Vite/Rollup) do not attempt to statically resolve host URLs.
    const dynamicImport = new Function("url", "return import(url);") as (
      url: string,
    ) => Promise<LiquidGlassWasmModule>;
    const mod = await dynamicImport(moduleUrl);
    if (typeof mod.default !== "function" || !mod.LiquidGlass) {
      throw new Error(`Invalid liquid-rust runtime module loaded from ${moduleUrl}`);
    }
    await mod.default(wasmUrl);
    return mod;
  })();

  loadedModules.set(cacheKey, loading);
  try {
    return await loading;
  } catch (error) {
    loadedModules.delete(cacheKey);
    throw error;
  }
}

/**
 * Managed `liquid-rust` GPU surface with on-demand `requestAnimationFrame` scheduling.
 * Stops requesting animation frames automatically once all springs settle.
 */
export class LiquidGlassSurface {
  private readonly raw: RawLiquidGlassInstance;
  private rafId: number | null = null;
  private lastTime = 0;
  private disposed = false;
  private appearanceState: Required<LiquidGlassAppearance> = {
    transparency: 0.5,
    dark: false,
    reduceTransparency: false,
    increaseContrast: false,
    reduceMotion: false,
    adaptToContent: true,
  };

  constructor(raw: RawLiquidGlassInstance) {
    this.raw = raw;
  }

  get isDisposed(): boolean {
    return this.disposed;
  }

  /** Schedules a GPU render frame (coalesced via `requestAnimationFrame`). */
  requestRender(): void {
    if (this.disposed || this.rafId !== null) return;
    if (typeof window === "undefined" || typeof window.requestAnimationFrame !== "function") {
      this.raw.frame(1 / 60);
      return;
    }
    this.lastTime = performance.now();
    this.rafId = window.requestAnimationFrame(this.tick);
  }

  private readonly tick = (now: number): void => {
    this.rafId = null;
    if (this.disposed) return;
    const rawDt = (now - this.lastTime) / 1000;
    const dt = Number.isFinite(rawDt) ? Math.min(Math.max(rawDt, 0), 0.1) : 1 / 60;
    this.lastTime = now;
    const animating = this.raw.frame(dt);
    if (animating && !this.disposed) {
      this.rafId = window.requestAnimationFrame(this.tick);
    }
  };

  resize(width: number, height: number, scale: number, background?: ImageBitmap): void {
    if (this.disposed) return;
    this.raw.resize(Math.max(1, Math.round(width)), Math.max(1, Math.round(height)), scale, background);
    this.requestRender();
  }

  updateContent(background: ImageBitmap): void {
    if (this.disposed) return;
    this.raw.updateContent(background);
    this.requestRender();
  }

  addContainer(spacing: number, z = 0): number {
    if (this.disposed) return -1;
    const id = this.raw.addContainer(spacing, z);
    this.requestRender();
    return id;
  }

  setContainerSpacing(container: number, spacing: number): void {
    if (this.disposed) return;
    this.raw.setContainerSpacing(container, spacing);
    this.requestRender();
  }

  setPhysics(on: boolean): void {
    if (this.disposed) return;
    this.raw.setPhysics(on);
    this.requestRender();
  }

  setGlassOnGlass(on: boolean): void {
    if (this.disposed) return;
    this.raw.setGlassOnGlass(on);
    this.requestRender();
  }

  add(options: LiquidGlassAddOptions): number {
    if (this.disposed) return -1;
    const id = this.raw.add(
      options.x,
      options.y,
      options.width,
      options.height,
      options.radius ?? -1,
      options.material ?? "regular",
      options.tint ?? 0x007aff,
      options.interactive ?? false,
      options.lens ?? false,
      options.container ?? -1,
      options.z ?? 0,
    );
    this.requestRender();
    return id;
  }

  expandFrom(source: number, options: LiquidGlassMorphOptions): number {
    if (this.disposed) return -1;
    const id = this.raw.expandFrom(
      source,
      options.x,
      options.y,
      options.width,
      options.height,
      options.radius ?? -1,
      options.material ?? "regular",
      options.tint ?? 0x007aff,
    );
    this.requestRender();
    return id;
  }

  collapseInto(id: number, target: number): void {
    if (this.disposed) return;
    this.raw.collapseInto(id, target);
    this.requestRender();
  }

  morphFrom(source: number, options: LiquidGlassMorphOptions): number {
    if (this.disposed) return -1;
    const id = this.raw.morphFrom(
      source,
      options.x,
      options.y,
      options.width,
      options.height,
      options.radius ?? -1,
      options.material ?? "regular",
      options.tint ?? 0x007aff,
      options.z ?? 1,
    );
    this.requestRender();
    return id;
  }

  shrinkInto(id: number, target: number): void {
    if (this.disposed) return;
    this.raw.shrinkInto(id, target);
    this.requestRender();
  }

  setFrame(id: number, rect: LiquidGlassRect): void {
    if (this.disposed) return;
    this.raw.setFrame(id, rect.x, rect.y, rect.width, rect.height);
    this.requestRender();
  }

  place(id: number, rect: LiquidGlassRect): void {
    if (this.disposed) return;
    this.raw.place(id, rect.x, rect.y, rect.width, rect.height);
    this.requestRender();
  }

  setMaterial(id: number, material: LiquidGlassMaterial, tint = 0x007aff, duration = 0): void {
    if (this.disposed) return;
    this.raw.setMaterial(id, material, tint, duration);
    this.requestRender();
  }

  remove(id: number): void {
    if (this.disposed) return;
    this.raw.remove(id);
    this.requestRender();
  }

  clear(): void {
    if (this.disposed) return;
    this.raw.clear();
    this.requestRender();
  }

  pointerDown(x: number, y: number): number {
    if (this.disposed) return -1;
    const hit = this.raw.pointerDown(x, y);
    this.requestRender();
    return hit;
  }

  pointerMove(x: number, y: number): void {
    if (this.disposed) return;
    this.raw.pointerMove(x, y);
    this.requestRender();
  }

  pointerUp(): void {
    if (this.disposed) return;
    this.raw.pointerUp();
    this.requestRender();
  }

  setAppearance(patch: LiquidGlassAppearance): void {
    if (this.disposed) return;
    this.appearanceState = { ...this.appearanceState, ...patch };
    const a = this.appearanceState;
    this.raw.setAppearance(
      a.transparency,
      a.dark,
      a.reduceTransparency,
      a.increaseContrast,
      a.reduceMotion,
      a.adaptToContent,
    );
    this.requestRender();
  }

  setLightAngle(degrees: number): void {
    if (this.disposed) return;
    this.raw.setLightAngle(degrees);
    this.requestRender();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    if (this.rafId !== null && typeof window !== "undefined") {
      window.cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    this.raw.free?.();
  }
}

/** Creates a managed `liquid-rust` GPU surface attached to `canvas`. */
export async function createLiquidGlassSurface(
  options: LiquidGlassSurfaceOptions,
): Promise<LiquidGlassSurface> {
  const mod = await loadLiquidGlassEngine(options.runtime);
  const scale =
    options.scale ??
    (typeof window !== "undefined" && Number.isFinite(window.devicePixelRatio)
      ? window.devicePixelRatio
      : 1);
  const raw = await mod.LiquidGlass.create(options.canvas, options.background, scale);
  const surface = new LiquidGlassSurface(raw);
  if (options.physics !== undefined) surface.setPhysics(options.physics);
  if (options.glassOnGlass !== undefined) surface.setGlassOnGlass(options.glassOnGlass);
  if (options.appearance) surface.setAppearance(options.appearance);
  surface.requestRender();
  return surface;
}

export type LiquidGlassBackgroundSource =
  | { kind: "image"; url: string }
  | { kind: "solid"; color: string };

/**
 * Helper that rasterizes an image URL (with CSS `background-size: cover` framing)
 * or a solid CSS color into a device-pixel `ImageBitmap` ready for `liquid-rust`.
 */
export async function renderBackgroundToBitmap(
  source: LiquidGlassBackgroundSource,
  width: number,
  height: number,
): Promise<ImageBitmap> {
  const targetW = Math.max(1, Math.round(width));
  const targetH = Math.max(1, Math.round(height));
  const offscreen = document.createElement("canvas");
  offscreen.width = targetW;
  offscreen.height = targetH;
  const ctx = offscreen.getContext("2d");
  if (!ctx) {
    throw new Error("2D canvas context is unavailable for background rasterization.");
  }

  if (source.kind === "solid") {
    ctx.fillStyle = source.color;
    ctx.fillRect(0, 0, targetW, targetH);
    return createImageBitmap(offscreen);
  }

  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image();
    el.crossOrigin = "anonymous";
    el.onload = () => resolve(el);
    el.onerror = () => reject(new Error(`Failed to load background image: ${source.url}`));
    el.src = source.url;
  });

  const iw = img.naturalWidth || img.width || targetW;
  const ih = img.naturalHeight || img.height || targetH;
  const scale = Math.max(targetW / iw, targetH / ih);
  const drawW = iw * scale;
  const drawH = ih * scale;
  const dx = (targetW - drawW) / 2;
  const dy = (targetH - drawH) / 2;
  ctx.drawImage(img, dx, dy, drawW, drawH);
  return createImageBitmap(offscreen);
}
