/**
 * Interactive 3D Minecraft skin renderer using Modrinth App's GLTF player models
 * (`classic-player.gltf` / `slim-player.gltf`), radial spotlight shader, damage flash shader,
 * and baked skeletal animations (`idle`, `idle_sub_1..3`, `interact`).
 *
 * Adapted from Modrinth App (`modrinth/code`, packages/ui & packages/assets),
 * Copyright (C) Rinth, Inc., licensed under GNU General Public License v3.0 only (GPL-3.0-only).
 * Modified for React/TypeScript integration in MCUG Launcher (GPL-3.0-only).
 */

import * as THREE from "three";
import { GLTFLoader, type GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { clone as cloneSkeleton } from "three/examples/jsm/utils/SkeletonUtils.js";
import classicModelUrl from "../assets/models/classic-player.gltf?url";
import slimModelUrl from "../assets/models/slim-player.gltf?url";

type DamageFlashMaterial = THREE.MeshStandardMaterial & {
  userData: THREE.MeshStandardMaterial["userData"] & {
    damageFlashShader?: { uniforms: Record<string, { value: unknown }> };
    damageFlashShaderInstalled?: boolean;
  };
};

export type PlayerVariant = "classic" | "slim";

export interface ModrinthSkinRendererOptions {
  topPadding?: number;
  onHeadTopChange?: (headTopPx: number) => void;
}

const INITIAL_ROTATION = Math.PI + 0.38;
const MODAL_FOV = 35;
const MODAL_PADDING = { top: 0.1, right: 0.1, bottom: 0.18, left: 0.1 };
const MIN_PIXEL_RATIO = 1;
const MAX_PIXEL_RATIO = 1.5;

const SKIN_LAYER_DEPTH_BIAS = -1;
const SKIN_UV_INSET = 0.0005;
const DAMAGE_FLASH_COLOR = new THREE.Color(0xbd2f2f);
const DAMAGE_FLASH_SHADER_KEY = "skin-preview-damage-flash-uv-clamp";

const BASE_ANIMATION = "idle";
const RANDOM_ANIMATIONS = ["idle_sub_1", "idle_sub_2", "idle_sub_3"] as const;
const INTERACT_ANIMATION_NAME = "interact";
const RANDOM_ANIMATION_INTERVAL_MS = 8000;
const TRANSITION_DURATION = 0.2;

const INTERACT_VISIBLE_DURATION_SECONDS = 0.5;
const CLICK_IMPULSE_MAX_ENERGY = 5;
const CLICK_IMPULSE_ENERGY_PER_CLICK = 1;
const CLICK_IMPULSE_DECAY_PER_SECOND = 2;
const CLICK_IMPULSE_BASE_SPEED = 18;
const CLICK_IMPULSE_SPEED_BOOST = 7;
const CLICK_IMPULSE_OFFSET_X = 0.035;
const CLICK_IMPULSE_ROTATION_Z = 0.055;
const CLICK_IMPULSE_SCALE_X = 0.018;
const CLICK_IMPULSE_SCALE_Y = 0.025;
const DAMAGE_FLASH_DURATION_SECONDS = 0.2;
const DAMAGE_FLASH_REPEAT_DELAY_SECONDS = 0.5;
const DAMAGE_FLASH_MAX_INTENSITY = 0.7;

const gltfLoader = new GLTFLoader();
const gltfCache = new Map<string, Promise<GLTF>>();

function loadCachedGltf(url: string): Promise<GLTF> {
  const existing = gltfCache.get(url);
  if (existing) return existing;
  const pending = gltfLoader.loadAsync(url).catch((error) => {
    gltfCache.delete(url);
    throw error;
  });
  gltfCache.set(url, pending);
  return pending;
}

function createRadialSpotlightShader() {
  return {
    uniforms: {
      innerColor: { value: new THREE.Color(0x000000) },
      outerColor: { value: new THREE.Color(0xffffff) },
      innerOpacity: { value: 0.3 },
      outerOpacity: { value: 0.0 },
      falloffPower: { value: 1.2 },
      shadowRadius: { value: 7 },
    },
    vertexShader: `
      varying vec2 vUv;
      void main() {
        vUv = uv;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }
    `,
    fragmentShader: `
      uniform vec3 innerColor;
      uniform vec3 outerColor;
      uniform float innerOpacity;
      uniform float outerOpacity;
      uniform float falloffPower;
      uniform float shadowRadius;
      varying vec2 vUv;
      void main() {
        vec2 center = vec2(0.5, 0.5);
        float dist = distance(vUv, center) * 2.0;
        float shadowFalloff = 1.0 - smoothstep(0.0, shadowRadius, dist);
        float spotlightFalloff = 1.0 - smoothstep(0.0, 1.0, pow(dist, falloffPower));
        vec3 color = mix(outerColor, innerColor, shadowFalloff);
        float opacity = mix(outerOpacity, innerOpacity * shadowFalloff, spotlightFalloff);
        gl_FragColor = vec4(color, opacity);
      }
    `,
    transparent: true,
    depthWrite: false,
    depthTest: true,
  };
}

function installDamageFlashShader(material: THREE.MeshStandardMaterial, intensity: number): void {
  const damageMaterial = material as DamageFlashMaterial;
  if (damageMaterial.userData.damageFlashShaderInstalled) return;

  const previousOnBeforeCompile = material.onBeforeCompile.bind(material);
  const previousCustomProgramCacheKey = material.customProgramCacheKey.bind(material);

  material.onBeforeCompile = (shader, renderer) => {
    previousOnBeforeCompile(shader, renderer);
    shader.uniforms.uDamageFlashIntensity = { value: intensity };
    shader.uniforms.uDamageFlashColor = { value: DAMAGE_FLASH_COLOR };
    shader.vertexShader = shader.vertexShader.replace(
      "#include <common>",
      "#include <common>\nattribute vec4 aUvBounds;\nvarying vec4 vSkinUvBounds;",
    );
    shader.vertexShader = shader.vertexShader.replace(
      "#include <uv_vertex>",
      "#include <uv_vertex>\nvSkinUvBounds = aUvBounds;",
    );
    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <common>",
      "#include <common>\nuniform float uDamageFlashIntensity;\nuniform vec3 uDamageFlashColor;\nvarying vec4 vSkinUvBounds;",
    );
    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <map_fragment>",
      `#ifdef USE_MAP
        vec2 clampedMapUv = clamp(vMapUv, vSkinUvBounds.xy, vSkinUvBounds.zw);
        vec4 sampledDiffuseColor = texture2D(map, clampedMapUv);
        diffuseColor *= sampledDiffuseColor;
      #endif`,
    );
    shader.fragmentShader = shader.fragmentShader.replace(
      "#include <dithering_fragment>",
      "gl_FragColor.rgb = mix(gl_FragColor.rgb, uDamageFlashColor, uDamageFlashIntensity * gl_FragColor.a);\n#include <dithering_fragment>",
    );
    damageMaterial.userData.damageFlashShader = shader;
  };

  material.customProgramCacheKey = () =>
    `${previousCustomProgramCacheKey()}|${DAMAGE_FLASH_SHADER_KEY}`;
  damageMaterial.userData.damageFlashShaderInstalled = true;
  material.needsUpdate = true;
}

function syncDamageFlashShader(root: THREE.Object3D | null, intensity: number): void {
  if (!root) return;
  root.traverse((object) => {
    const mesh = object as THREE.Mesh;
    if (!mesh.isMesh || !mesh.material) return;
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const material of materials) {
      if (!(material instanceof THREE.MeshStandardMaterial) || material.name === "cape") continue;
      installDamageFlashShader(material, intensity);
      const shader = (material as DamageFlashMaterial).userData.damageFlashShader;
      if (shader) {
        shader.uniforms.uDamageFlashIntensity.value = intensity;
      }
    }
  });
}

/**
 * 按三角形连通分量（即立方体的每个独立面）将顶点 UV 朝面中心微缩极小距离，
 * 避免 64×64 皮肤图集在抗锯齿与浮点误差下跨像素边界采样导致的外层 1px 悬浮细线。
 */
function insetGeometryUvs(geometry: THREE.BufferGeometry, inset = SKIN_UV_INSET): void {
  const uv = geometry.getAttribute("uv");
  if (!uv || uv.count === 0) return;

  const count = uv.count;
  const parent = new Int32Array(count);
  for (let i = 0; i < count; i += 1) parent[i] = i;

  const find = (x: number): number => {
    let r = x;
    while (parent[r] !== r) r = parent[r];
    let cur = x;
    while (parent[cur] !== r) {
      const next = parent[cur];
      parent[cur] = r;
      cur = next;
    }
    return r;
  };
  const union = (a: number, b: number) => {
    const ra = find(a);
    const rb = find(b);
    if (ra !== rb) parent[rb] = ra;
  };

  const index = geometry.getIndex();
  if (index) {
    const arr = index.array;
    for (let i = 0; i + 2 < arr.length; i += 3) {
      union(arr[i], arr[i + 1]);
      union(arr[i + 1], arr[i + 2]);
    }
  } else {
    for (let i = 0; i + 2 < count; i += 3) {
      union(i, i + 1);
      union(i + 1, i + 2);
    }
  }

  const bounds = new Map<
    number,
    { minU: number; maxU: number; minV: number; maxV: number }
  >();
  for (let i = 0; i < count; i += 1) {
    const root = find(i);
    const u = uv.getX(i);
    const v = uv.getY(i);
    const b = bounds.get(root);
    if (b) {
      if (u < b.minU) b.minU = u;
      if (u > b.maxU) b.maxU = u;
      if (v < b.minV) b.minV = v;
      if (v > b.maxV) b.maxV = v;
    } else {
      bounds.set(root, { minU: u, maxU: u, minV: v, maxV: v });
    }
  }

  const uvBoundsArray = new Float32Array(count * 4);
  for (let i = 0; i < count; i += 1) {
    const b = bounds.get(find(i));
    if (!b) {
      uvBoundsArray[i * 4] = 0;
      uvBoundsArray[i * 4 + 1] = 0;
      uvBoundsArray[i * 4 + 2] = 1;
      uvBoundsArray[i * 4 + 3] = 1;
      continue;
    }
    const spanU = b.maxU - b.minU;
    const spanV = b.maxV - b.minV;
    if (spanU < 1e-5 && spanV < 1e-5) {
      uvBoundsArray[i * 4] = b.minU;
      uvBoundsArray[i * 4 + 1] = b.minV;
      uvBoundsArray[i * 4 + 2] = b.maxU;
      uvBoundsArray[i * 4 + 3] = b.maxV;
      continue;
    }

    const centerU = (b.minU + b.maxU) * 0.5;
    const centerV = (b.minV + b.maxV) * 0.5;
    const stepU = spanU >= 1e-5 ? Math.min(inset, spanU * 0.1) : 0;
    const stepV = spanV >= 1e-5 ? Math.min(inset, spanV * 0.1) : 0;

    const u = uv.getX(i);
    const v = uv.getY(i);
    const nextU = u < centerU ? u + stepU : u > centerU ? u - stepU : u;
    const nextV = v < centerV ? v + stepV : v > centerV ? v - stepV : v;
    uv.setXY(i, nextU, nextV);

    uvBoundsArray[i * 4] = b.minU + stepU;
    uvBoundsArray[i * 4 + 1] = b.minV + stepV;
    uvBoundsArray[i * 4 + 2] = b.maxU - stepU;
    uvBoundsArray[i * 4 + 3] = b.maxV - stepV;
  }
  uv.needsUpdate = true;
  geometry.setAttribute("aUvBounds", new THREE.BufferAttribute(uvBoundsArray, 4));
}

function configureSkinPreviewMesh(mesh: THREE.Mesh): void {
  const isSkinLayer = mesh.name.endsWith("_Layer");
  mesh.renderOrder = 0;
  const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
  for (const material of materials) {
    if (!(material instanceof THREE.MeshStandardMaterial) || material.name === "cape") continue;
    material.transparent = isSkinLayer;
    material.alphaTest = 0.1;
    material.depthTest = true;
    material.depthWrite = true;
    material.polygonOffset = isSkinLayer;
    material.polygonOffsetFactor = isSkinLayer ? SKIN_LAYER_DEPTH_BIAS : 0;
    material.polygonOffsetUnits = isSkinLayer ? SKIN_LAYER_DEPTH_BIAS : 0;
    material.needsUpdate = true;
  }
}

function applySkinTexture(model: THREE.Object3D, texture: THREE.Texture): void {
  model.traverse((child) => {
    const mesh = child as THREE.Mesh;
    if (!mesh.isMesh || !mesh.material) return;
    const isSkinLayer = mesh.name.endsWith("_Layer");
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const mat of materials) {
      if (!(mat instanceof THREE.MeshStandardMaterial) || mat.name === "cape") continue;
      mat.map = texture;
      mat.alphaTest = 0.1;
      mat.flatShading = true;
      mat.side = isSkinLayer ? THREE.DoubleSide : THREE.FrontSide;
      mat.toneMapped = false;
      mat.transparent = isSkinLayer;
      mat.metalness = 0;
      mat.roughness = 1;
      mat.color.set(0xffffff);
      mat.depthTest = true;
      mat.depthWrite = true;
      mat.needsUpdate = true;
    }
  });
}

function applyCapeTexture(
  model: THREE.Object3D,
  texture: THREE.Texture | null,
  transparentTexture: THREE.Texture,
): void {
  model.traverse((child) => {
    const mesh = child as THREE.Mesh;
    if (!mesh.isMesh || !mesh.material) return;
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const mat of materials) {
      if (!(mat instanceof THREE.MeshStandardMaterial) || mat.name !== "cape") continue;
      mat.map = texture || transparentTexture;
      mat.alphaTest = 0.1;
      mat.flatShading = true;
      mat.side = THREE.DoubleSide;
      mat.toneMapped = false;
      mat.transparent = !texture;
      mat.metalness = 0;
      mat.roughness = 1;
      mat.color.set(0xffffff);
      mat.depthTest = true;
      mat.depthWrite = true;
      mat.visible = Boolean(texture);
      mat.needsUpdate = true;
    }
  });
}

function createTransparentTexture(): THREE.Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = 1;
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.magFilter = THREE.NearestFilter;
  texture.minFilter = THREE.NearestFilter;
  texture.needsUpdate = true;
  return texture;
}

function loadImageElement(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("Failed to load texture image"));
    img.src = src;
  });
}

/** 检测 64×64 皮肤是否为纤细（Alex / Slim）手臂模型，同时兼容旧版 64×32 皮肤。 */
async function loadSkinTextureAndVariant(
  src: string,
): Promise<{ texture: THREE.Texture; variant: PlayerVariant }> {
  const img = await loadImageElement(src);
  const w = img.naturalWidth || 64;
  const h = img.naturalHeight || 64;

  let variant: PlayerVariant = "classic";
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = w === h * 2 ? w : h;
  const ctx = canvas.getContext("2d");

  if (ctx) {
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(img, 0, 0);

    if (w === h * 2) {
      // 旧版 64×32 皮肤：将右腿和右臂复制到左腿和左臂区域以适配 64×64 UV
      const u = w / 64;
      ctx.drawImage(img, 0, 16 * u, 16 * u, 16 * u, 16 * u, 48 * u, 16 * u, 16 * u);
      ctx.drawImage(img, 40 * u, 16 * u, 16 * u, 16 * u, 32 * u, 48 * u, 16 * u, 16 * u);
    } else if (w >= 64 && h >= 64) {
      const scale = w / 64;
      const sample = ctx.getImageData(
        Math.floor(54 * scale),
        Math.floor(20 * scale),
        Math.max(1, Math.floor(2 * scale)),
        Math.max(1, Math.floor(12 * scale)),
      ).data;
      let allTransparent = true;
      for (let i = 3; i < sample.length; i += 4) {
        if (sample[i] > 16) {
          allTransparent = false;
          break;
        }
      }
      if (allTransparent) variant = "slim";
    }
  }

  const texture = new THREE.CanvasTexture(ctx ? canvas : img);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.generateMipmaps = false;
  texture.magFilter = THREE.NearestFilter;
  texture.minFilter = THREE.NearestFilter;
  texture.needsUpdate = true;

  return { texture, variant };
}

async function loadCapeTexture(src: string): Promise<THREE.Texture> {
  const texture = await new THREE.TextureLoader().loadAsync(src);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.generateMipmaps = false;
  texture.magFilter = THREE.NearestFilter;
  texture.minFilter = THREE.NearestFilter;
  return texture;
}

function getVisibleMeshBox(root: THREE.Object3D, excludeCape = false): THREE.Box3 | null {
  root.updateWorldMatrix(true, true);
  const result = new THREE.Box3();
  const meshBox = new THREE.Box3();
  let found = false;

  root.traverse((object) => {
    const mesh = object as THREE.Mesh;
    if (!mesh.isMesh || !mesh.geometry || !mesh.visible) return;
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    if (materials.length && materials.every((m) => !m.visible)) return;
    if (excludeCape && materials.every((m) => m.name === "cape")) return;
    if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
    if (!mesh.geometry.boundingBox) return;
    meshBox.copy(mesh.geometry.boundingBox).applyMatrix4(mesh.matrixWorld);
    result.union(meshBox);
    found = true;
  });

  return found && !result.isEmpty() ? result : null;
}

function disposeModelResources(root: THREE.Object3D): void {
  const resources = new Set<THREE.BufferGeometry | THREE.Material>();
  root.traverse((object) => {
    const mesh = object as THREE.Mesh;
    if (!mesh.isMesh) return;
    if (mesh.geometry) resources.add(mesh.geometry);
    if (!mesh.material) return;
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const mat of materials) resources.add(mat);
  });
  resources.forEach((res) => res.dispose());
}

export class ModrinthSkinRenderer {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly root = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(MODAL_FOV, 1, 0.1, 100);
  private readonly modelGroup = new THREE.Group();
  private readonly modelOffsetGroup = new THREE.Group();
  private readonly spotlight: THREE.Mesh;
  private readonly transparentTexture: THREE.Texture;
  private readonly clock = new THREE.Clock();

  private loadedModel: THREE.Object3D | null = null;
  private loadedVariant: PlayerVariant | null = null;
  private skinTexture: THREE.Texture | null = null;
  private capeTexture: THREE.Texture | null = null;
  private mixer: THREE.AnimationMixer | null = null;
  private actions: Record<string, THREE.AnimationAction> = {};
  private currentAnimation = "";
  private lastRandomAnimation = "";
  private randomTimer: number | null = null;
  private finishedListeners: Array<(e: { action: THREE.AnimationAction }) => void> = [];

  private modelRotation = INITIAL_ROTATION;
  private zoomFactor = 1;
  private autoRotate = false;
  private paused = false;

  private clickImpulseEnergy = 0;
  private clickImpulsePhase = 0;
  private clickImpulseOffsetX = 0;
  private clickImpulseRotationZ = 0;
  private clickImpulseScaleX = 1;
  private clickImpulseScaleY = 1;
  private damageFlashRemaining = 0;
  private damageFlashCooldown = 0;
  private damageFlashIntensity = 0;

  private modelSize: [number, number, number] = [1, 2, 1];
  private canvasSize = { width: 448, height: 352 };
  private frameHandle: number | null = null;
  private resizeObserver: ResizeObserver | null = null;
  private disposed = false;
  private skinLoadSeq = 0;
  private capeLoadSeq = 0;
  private readonly topPadding: number;
  private readonly onHeadTopChange?: (headTopPx: number) => void;
  private lastHeadTopPx: number | null = null;

  constructor(canvas: HTMLCanvasElement, options?: ModrinthSkinRendererOptions) {
    this.topPadding = options?.topPadding ?? MODAL_PADDING.top;
    this.onHeadTopChange = options?.onHeadTopChange;
    this.renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true });
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.renderer.toneMapping = THREE.NoToneMapping;
    this.renderer.toneMappingExposure = 10;

    this.transparentTexture = createTransparentTexture();

    this.spotlight = new THREE.Mesh(
      new THREE.CircleGeometry(1, 128),
      new THREE.ShaderMaterial(createRadialSpotlightShader()),
    );
    this.spotlight.rotation.x = -Math.PI / 2;

    const directionalLight = new THREE.DirectionalLight(0xffffff, 1.2);
    directionalLight.position.set(-3, 4, -2);

    this.modelGroup.add(this.modelOffsetGroup);
    this.root.add(
      this.modelGroup,
      this.spotlight,
      this.camera,
      new THREE.AmbientLight(0xffffff, 2),
      directionalLight,
    );

    const rect = canvas.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      this.canvasSize = { width: rect.width, height: rect.height };
    }

    this.resizeObserver = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) {
        this.canvasSize = { width, height };
        this.syncFraming();
      }
    });
    this.resizeObserver.observe(canvas);

    this.clock.start();
    this.startLoop();

    // 后台预热 classic / slim 两套 GLTF 模型，切换手臂模型时无需等待异步加载
    void loadCachedGltf(classicModelUrl).catch(() => {});
    void loadCachedGltf(slimModelUrl).catch(() => {});
  }

  async setSkin(src: string): Promise<void> {
    const seq = ++this.skinLoadSeq;
    const { texture, variant } = await loadSkinTextureAndVariant(src);
    if (this.disposed || seq !== this.skinLoadSeq) {
      texture.dispose();
      return;
    }

    const oldTexture = this.skinTexture;
    this.skinTexture = texture;

    if (this.loadedVariant !== variant || !this.loadedModel) {
      await this.loadModelVariant(variant, seq);
      if (this.disposed || seq !== this.skinLoadSeq) {
        oldTexture?.dispose();
        return;
      }
    }

    if (this.loadedModel) {
      applySkinTexture(this.loadedModel, texture);
      syncDamageFlashShader(this.loadedModel, this.damageFlashIntensity);
      this.renderer.render(this.root, this.camera);
    }
    oldTexture?.dispose();
  }

  async setCape(src: string | null): Promise<void> {
    const seq = ++this.capeLoadSeq;
    let nextTexture: THREE.Texture | null = null;
    if (src) {
      try {
        nextTexture = await loadCapeTexture(src);
      } catch {
        nextTexture = null;
      }
    }
    if (this.disposed || seq !== this.capeLoadSeq) {
      nextTexture?.dispose();
      return;
    }

    const oldCape = this.capeTexture;
    this.capeTexture = nextTexture;
    if (this.loadedModel) {
      applyCapeTexture(this.loadedModel, nextTexture, this.transparentTexture);
    }
    oldCape?.dispose();
  }

  rotateBy(deltaX: number): void {
    this.modelRotation += deltaX * 0.01;
  }

  zoomBy(deltaY: number): void {
    const next = this.zoomFactor * (deltaY > 0 ? 0.94 : 1.06);
    this.zoomFactor = THREE.MathUtils.clamp(next, 0.72, 1.55);
    this.syncFraming();
  }

  resetCamera(): void {
    this.modelRotation = INITIAL_ROTATION;
    this.zoomFactor = 1;
    this.syncFraming();
  }

  setAutoRotate(enabled: boolean): void {
    this.autoRotate = enabled;
  }

  setPaused(paused: boolean): void {
    this.paused = paused;
  }

  playClickInteraction(): void {
    if (this.paused) return;
    this.clickImpulseEnergy = Math.min(
      CLICK_IMPULSE_MAX_ENERGY,
      this.clickImpulseEnergy + CLICK_IMPULSE_ENERGY_PER_CLICK,
    );
    if (
      this.clickImpulseEnergy >= CLICK_IMPULSE_MAX_ENERGY &&
      this.damageFlashCooldown <= 0
    ) {
      this.damageFlashRemaining = DAMAGE_FLASH_DURATION_SECONDS;
      this.damageFlashCooldown =
        DAMAGE_FLASH_DURATION_SECONDS + DAMAGE_FLASH_REPEAT_DELAY_SECONDS;
      this.damageFlashIntensity = DAMAGE_FLASH_MAX_INTENSITY;
    }
    if (this.actions[INTERACT_ANIMATION_NAME]) {
      this.playOneShot(INTERACT_ANIMATION_NAME);
    }
  }

  dispose(): void {
    this.disposed = true;
    if (this.frameHandle !== null) {
      window.cancelAnimationFrame(this.frameHandle);
      this.frameHandle = null;
    }
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    this.cleanupAnimations();
    if (this.loadedModel) {
      this.modelOffsetGroup.remove(this.loadedModel);
      disposeModelResources(this.loadedModel);
      this.loadedModel = null;
    }
    this.skinTexture?.dispose();
    this.capeTexture?.dispose();
    this.transparentTexture.dispose();
    this.spotlight.geometry.dispose();
    (this.spotlight.material as THREE.Material).dispose();
    this.renderer.dispose();
  }

  private async loadModelVariant(variant: PlayerVariant, seq: number): Promise<void> {
    const url = variant === "slim" ? slimModelUrl : classicModelUrl;
    const gltf = await loadCachedGltf(url);
    if (this.disposed || seq !== this.skinLoadSeq) return;

    this.cleanupAnimations();
    if (this.loadedModel) {
      this.modelOffsetGroup.remove(this.loadedModel);
      disposeModelResources(this.loadedModel);
      this.loadedModel = null;
    }

    const cloned = cloneSkeleton(gltf.scene);
    cloned.traverse((object) => {
      const mesh = object as THREE.Mesh;
      if (!mesh.isMesh || !mesh.material) return;
      if (mesh.geometry) {
        mesh.geometry = mesh.geometry.clone();
        insetGeometryUvs(mesh.geometry);
      }
      mesh.material = Array.isArray(mesh.material)
        ? mesh.material.map((m) => m.clone())
        : mesh.material.clone();
      configureSkinPreviewMesh(mesh);
    });

    this.loadedModel = cloned;
    this.loadedVariant = variant;
    this.modelOffsetGroup.add(cloned);

    if (this.skinTexture) {
      applySkinTexture(cloned, this.skinTexture);
    }
    applyCapeTexture(cloned, this.capeTexture, this.transparentTexture);
    syncDamageFlashShader(cloned, this.damageFlashIntensity);

    this.initAnimations(cloned, gltf.animations);
    this.updateModelBounds(cloned);
    this.syncFraming();
  }

  private initAnimations(root: THREE.Object3D, clips: THREE.AnimationClip[]): void {
    if (!clips || clips.length === 0) return;
    this.mixer = new THREE.AnimationMixer(root);
    this.actions = {};

    for (const rawClip of clips) {
      const clip = rawClip.clone();
      if (clip.name === INTERACT_ANIMATION_NAME) {
        clip.duration = INTERACT_VISIBLE_DURATION_SECONDS;
      }
      const action = this.mixer.clipAction(clip);
      action.setLoop(THREE.LoopOnce, 1);
      action.clampWhenFinished = true;
      this.actions[clip.name] = action;
    }

    const base = this.actions[BASE_ANIMATION];
    if (base) {
      base.setLoop(THREE.LoopRepeat, Infinity);
      base.reset();
      base.setEffectiveWeight(1);
      base.play();
      this.mixer.update(0);
      this.currentAnimation = BASE_ANIMATION;
      this.scheduleRandomSubAnimation();
    }
  }

  private playOneShot(name: string): void {
    const mixer = this.mixer;
    const action = this.actions[name];
    if (!mixer || !action) return;
    if (this.currentAnimation === name && action.isRunning()) return;

    this.clearRandomTimer();

    for (const [otherName, otherAction] of Object.entries(this.actions)) {
      if (otherName !== name && otherAction.isRunning()) {
        otherAction.fadeOut(TRANSITION_DURATION);
      }
    }

    action.reset();
    action.setLoop(THREE.LoopOnce, 1);
    action.clampWhenFinished = true;
    action.fadeIn(TRANSITION_DURATION);
    action.play();
    this.currentAnimation = name;

    const onFinished = (event: { action: THREE.AnimationAction }) => {
      if (event.action !== action) return;
      mixer.removeEventListener("finished", onFinished);
      this.finishedListeners = this.finishedListeners.filter((l) => l !== onFinished);
      if (this.currentAnimation === name && this.actions[BASE_ANIMATION]) {
        action.fadeOut(TRANSITION_DURATION);
        const base = this.actions[BASE_ANIMATION];
        base.reset();
        base.setLoop(THREE.LoopRepeat, Infinity);
        base.fadeIn(TRANSITION_DURATION);
        base.play();
        this.currentAnimation = BASE_ANIMATION;
        this.scheduleRandomSubAnimation();
      }
    };
    mixer.addEventListener("finished", onFinished);
    this.finishedListeners.push(onFinished);
  }

  private scheduleRandomSubAnimation(): void {
    this.clearRandomTimer();
    const available = RANDOM_ANIMATIONS.filter((name) => Boolean(this.actions[name]));
    if (available.length === 0) return;

    this.randomTimer = window.setTimeout(() => {
      this.randomTimer = null;
      if (this.disposed || this.paused) {
        this.scheduleRandomSubAnimation();
        return;
      }
      if (this.currentAnimation !== BASE_ANIMATION) return;
      const pool = available.filter((n) => n !== this.lastRandomAnimation);
      const list = pool.length > 0 ? pool : available;
      const pick = list[Math.floor(Math.random() * list.length)];
      this.lastRandomAnimation = pick;
      this.playOneShot(pick);
    }, RANDOM_ANIMATION_INTERVAL_MS);
  }

  private clearRandomTimer(): void {
    if (this.randomTimer !== null) {
      window.clearTimeout(this.randomTimer);
      this.randomTimer = null;
    }
  }

  private cleanupAnimations(): void {
    this.clearRandomTimer();
    if (this.mixer) {
      for (const listener of this.finishedListeners) {
        this.mixer.removeEventListener("finished", listener);
      }
      this.finishedListeners = [];
      this.mixer.stopAllAction();
      if (this.loadedModel) {
        this.mixer.uncacheRoot(this.loadedModel);
      }
    }
    this.mixer = null;
    this.actions = {};
    this.currentAnimation = "";
  }

  private updateModelBounds(root: THREE.Object3D): void {
    // 计算包围盒前必须先归零 modelOffsetGroup 与 modelGroup 的变换，
    // 否则切换 classic / slim 模型时旧偏移会叠加进 matrixWorld，导致模型上浮或错位。
    const savedPos = this.modelGroup.position.clone();
    const savedRot = this.modelGroup.rotation.clone();
    const savedScale = this.modelGroup.scale.clone();

    this.modelGroup.position.set(0, 0, 0);
    this.modelGroup.rotation.set(0, 0, 0);
    this.modelGroup.scale.set(1, 1, 1);
    this.modelOffsetGroup.position.set(0, 0, 0);
    this.modelGroup.updateMatrixWorld(true);

    const box = getVisibleMeshBox(root, true) ?? getVisibleMeshBox(root, false);

    this.modelGroup.position.copy(savedPos);
    this.modelGroup.rotation.copy(savedRot);
    this.modelGroup.scale.copy(savedScale);

    if (!box) return;
    const center = new THREE.Vector3();
    box.getCenter(center);
    this.modelSize = [
      Math.max(box.max.x - box.min.x, 0.001),
      Math.max(box.max.y - box.min.y, 0.001),
      Math.max(box.max.z - box.min.z, 0.001),
    ];
    this.modelOffsetGroup.position.set(-center.x, -center.y, -center.z);
    this.modelGroup.updateMatrixWorld(true);
  }

  private syncFraming(): void {
    const width = Math.max(this.canvasSize.width, 1);
    const height = Math.max(this.canvasSize.height, 1);
    const aspect = width / height;

    const usableWidth = Math.max(width * (1 - MODAL_PADDING.left - MODAL_PADDING.right), 1);
    const usableHeight = Math.max(height * (1 - this.topPadding - MODAL_PADDING.bottom), 1);

    const [sizeX, sizeY, sizeZ] = this.modelSize;
    const halfWidth = Math.sqrt((sizeX / 2) ** 2 + (sizeZ / 2) ** 2);
    const halfHeight = sizeY / 2;

    const verticalFov = THREE.MathUtils.degToRad(MODAL_FOV);
    const horizontalFov = 2 * Math.atan(Math.tan(verticalFov / 2) * aspect);

    const paddedHalfWidth = halfWidth * (width / usableWidth);
    const paddedHalfHeight = halfHeight * (height / usableHeight);

    const distance =
      Math.max(
        paddedHalfHeight / Math.tan(verticalFov / 2),
        paddedHalfWidth / Math.tan(horizontalFov / 2),
      ) / this.zoomFactor;

    const visibleHalfHeight = distance * Math.tan(verticalFov / 2);
    const targetY = -(MODAL_PADDING.bottom - this.topPadding) * visibleHalfHeight;

    this.camera.fov = MODAL_FOV;
    this.camera.aspect = aspect;
    this.camera.position.set(0, targetY, -distance);
    this.camera.lookAt(0, targetY, 0);
    this.camera.updateProjectionMatrix();
    this.camera.updateMatrixWorld();

    if (this.onHeadTopChange) {
      const headTop = new THREE.Vector3(0, halfHeight, 0).project(this.camera);
      const headTopPx = Math.round((1 - headTop.y) * 0.5 * height);
      if (this.lastHeadTopPx !== headTopPx) {
        this.lastHeadTopPx = headTopPx;
        this.onHeadTopChange(headTopPx);
      }
    }

    const radius = Math.max(sizeX, sizeZ, 1) * 0.8;
    this.spotlight.position.set(0, -sizeY / 2 - 0.02, 0);
    this.spotlight.scale.set(radius, radius, radius);
  }

  private updateFrame(): void {
    const delta = Math.min(this.clock.getDelta(), 0.1);

    if (!this.paused) {
      if (this.mixer) {
        this.mixer.update(delta);
      }
      if (this.autoRotate) {
        this.modelRotation += delta * 0.55;
      }

      // 点击冲量
      const energy = Math.max(0, this.clickImpulseEnergy - CLICK_IMPULSE_DECAY_PER_SECOND * delta);
      this.clickImpulseEnergy = energy;
      if (energy <= 0) {
        this.clickImpulseOffsetX = 0;
        this.clickImpulseRotationZ = 0;
        this.clickImpulseScaleX = 1;
        this.clickImpulseScaleY = 1;
      } else {
        const intensity = energy / CLICK_IMPULSE_MAX_ENERGY;
        this.clickImpulsePhase +=
          delta * (CLICK_IMPULSE_BASE_SPEED + energy * CLICK_IMPULSE_SPEED_BOOST);
        const shake = Math.sin(this.clickImpulsePhase) * intensity;
        const squash = Math.abs(Math.sin(this.clickImpulsePhase * 1.7)) * intensity;
        this.clickImpulseOffsetX = shake * CLICK_IMPULSE_OFFSET_X;
        this.clickImpulseRotationZ = shake * CLICK_IMPULSE_ROTATION_Z;
        this.clickImpulseScaleX = 1 + squash * CLICK_IMPULSE_SCALE_X;
        this.clickImpulseScaleY = 1 - squash * CLICK_IMPULSE_SCALE_Y;
      }

      // 受击泛红衰减
      this.damageFlashCooldown = Math.max(0, this.damageFlashCooldown - delta);
      if (this.damageFlashRemaining > 0) {
        this.damageFlashRemaining = Math.max(0, this.damageFlashRemaining - delta);
        this.damageFlashIntensity =
          DAMAGE_FLASH_MAX_INTENSITY *
          (this.damageFlashRemaining / DAMAGE_FLASH_DURATION_SECONDS);
      } else {
        this.damageFlashIntensity = 0;
      }
      syncDamageFlashShader(this.loadedModel, this.damageFlashIntensity);
    }

    const pixelRatio = THREE.MathUtils.clamp(
      window.devicePixelRatio || 1,
      MIN_PIXEL_RATIO,
      MAX_PIXEL_RATIO,
    );
    if (this.renderer.getPixelRatio() !== pixelRatio) {
      this.renderer.setPixelRatio(pixelRatio);
    }

    const size = new THREE.Vector2();
    this.renderer.getSize(size);
    if (size.x !== this.canvasSize.width || size.y !== this.canvasSize.height) {
      this.renderer.setSize(this.canvasSize.width, this.canvasSize.height, false);
      this.syncFraming();
    }

    this.modelGroup.rotation.set(0, this.modelRotation, this.clickImpulseRotationZ);
    this.modelGroup.position.set(this.clickImpulseOffsetX, 0, 0);
    this.modelGroup.scale.set(this.clickImpulseScaleX, this.clickImpulseScaleY, 1);

    this.renderer.render(this.root, this.camera);
  }

  private startLoop(): void {
    const tick = () => {
      if (this.disposed) return;
      this.updateFrame();
      this.frameHandle = window.requestAnimationFrame(tick);
    };
    this.frameHandle = window.requestAnimationFrame(tick);
  }
}
