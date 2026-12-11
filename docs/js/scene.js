import * as THREE from "three";
import { EffectComposer } from "three/addons/postprocessing/EffectComposer.js";
import { RenderPass } from "three/addons/postprocessing/RenderPass.js";
import { UnrealBloomPass } from "three/addons/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/addons/postprocessing/OutputPass.js";
import { CompilerCore } from "./objects/compiler-core.js";

const CONSOLE_GROUND_HEX = 0x111318;
const FOG_DENSITY = 0.048;

export class VeloxScene {
  constructor(canvas, { reducedMotion = false } = {}) {
    this.canvas = canvas;
    this.reducedMotion = reducedMotion;
    this.isMobile = window.matchMedia("(max-width: 768px)").matches ||
      (navigator.hardwareConcurrency && navigator.hardwareConcurrency <= 4);

    this.isDisposed = false;
    this.isContextLost = false;
    this.isPaused = false;
    this.clock = new THREE.Clock();

    // Camera choreography proxy mutated by GSAP ScrollTrigger
    this.cameraRig = {
      posX: 0.0,
      posY: 0.35,
      posZ: 6.2,
      lookX: 0.0,
      lookY: 0.0,
      lookZ: 0.0,
    };

    // Mouse parallax state (exponential lerp damping)
    this.targetPointer = new THREE.Vector2(0, 0);
    this.currentPointer = new THREE.Vector2(0, 0);
    this._lookTarget = new THREE.Vector3();

    this._initRenderer();
    this._initSceneAndLights();
    this._initPostProcessing();
    this._bindEvents();

    // Render initial frame immediately (essential for reduced-motion static render)
    this.renderFrame(0.016);
  }

  _initRenderer() {
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.renderer = new THREE.WebGLRenderer({
      canvas: this.canvas,
      antialias: !this.isMobile,
      alpha: false,
      powerPreference: "high-performance",
    });

    this.renderer.setPixelRatio(this.dpr);
    this.renderer.setSize(window.innerWidth, window.innerHeight, false);
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.04;
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
  }

  _initSceneAndLights() {
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(CONSOLE_GROUND_HEX);
    this.scene.fog = new THREE.FogExp2(CONSOLE_GROUND_HEX, FOG_DENSITY);

    this.camera = new THREE.PerspectiveCamera(
      40,
      window.innerWidth / Math.max(window.innerHeight, 1),
      0.1,
      50
    );
    this.camera.position.set(this.cameraRig.posX, this.cameraRig.posY, this.cameraRig.posZ);

    // 3-point + Console instrument lighting (cool instrument blue + warm operator amber)
    const hemiLight = new THREE.HemisphereLight(0xdbe6f6, 0x161922, 0.95);
    this.scene.add(hemiLight);

    const keyLight = new THREE.DirectionalLight(0xf2f5fa, 1.9);
    keyLight.position.set(5, 7, 6);
    this.scene.add(keyLight);

    const coolRim = new THREE.DirectionalLight(0x74b2f0, 2.2);
    coolRim.position.set(-6, 3, -4);
    this.scene.add(coolRim);

    const amberRim = new THREE.PointLight(0xe5b35a, 3.8, 16);
    amberRim.position.set(4, -2.8, -3);
    this.scene.add(amberRim);

    this.core = new CompilerCore({
      isMobile: this.isMobile,
      pixelRatio: this.dpr,
      fogColor: CONSOLE_GROUND_HEX,
      fogDensity: FOG_DENSITY,
    });
    this.scene.add(this.core.root);
  }

  _initPostProcessing() {
    if (this.isMobile) {
      this.composer = null;
      return;
    }

    const width = window.innerWidth;
    const height = Math.max(window.innerHeight, 1);

    this.composer = new EffectComposer(this.renderer);
    this.composer.setPixelRatio(this.dpr);
    this.composer.setSize(width, height);

    const renderPass = new RenderPass(this.scene, this.camera);
    this.composer.addPass(renderPass);

    // High threshold (0.92) keeps Console graphite razor-sharp with subtle metallic speculars only
    this.bloomPass = new UnrealBloomPass(
      new THREE.Vector2(width, height),
      0.14,
      0.36,
      0.92
    );
    this.composer.addPass(this.bloomPass);

    const outputPass = new OutputPass();
    this.composer.addPass(outputPass);
  }

  _bindEvents() {
    this._onPointerMove = (e) => {
      if (this.reducedMotion || this.isMobile) return;
      const nx = (e.clientX / window.innerWidth) * 2 - 1;
      const ny = -(e.clientY / window.innerHeight) * 2 + 1;
      this.targetPointer.set(nx, ny);
    };

    this._onPointerLeave = () => {
      this.targetPointer.set(0, 0);
    };

    this._resizeTimer = null;
    this._onResize = () => {
      window.clearTimeout(this._resizeTimer);
      this._resizeTimer = window.setTimeout(() => this.resize(), 80);
    };

    this._onVisibility = () => {
      this.isPaused = document.hidden;
      if (!document.hidden) {
        this.clock.getDelta();
      }
    };

    this._onContextLost = (e) => {
      e.preventDefault();
      this.isContextLost = true;
    };

    this._onContextRestored = () => {
      this.isContextLost = false;
      this.resize();
      this.renderFrame(0.016);
    };

    window.addEventListener("pointermove", this._onPointerMove, { passive: true });
    document.addEventListener("pointerleave", this._onPointerLeave, { passive: true });
    window.addEventListener("resize", this._onResize, { passive: true });
    document.addEventListener("visibilitychange", this._onVisibility);
    this.canvas.addEventListener("webglcontextlost", this._onContextLost, false);
    this.canvas.addEventListener("webglcontextrestored", this._onContextRestored, false);
  }

  resize() {
    if (this.isDisposed) return;
    const width = window.innerWidth;
    const height = Math.max(window.innerHeight, 1);

    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.camera.aspect = width / height;
    this.camera.updateProjectionMatrix();

    this.renderer.setPixelRatio(this.dpr);
    this.renderer.setSize(width, height, false);
    this.core.setPixelRatio(this.dpr);

    if (this.composer) {
      this.composer.setPixelRatio(this.dpr);
      this.composer.setSize(width, height);
    }

    if (this.reducedMotion) {
      this.renderFrame(0.016);
    }
  }

  renderFrame(forcedDelta) {
    if (this.isDisposed || this.isContextLost || this.isPaused) return;

    const delta = typeof forcedDelta === "number" ? forcedDelta : Math.min(this.clock.getDelta(), 0.05);
    const elapsed = this.clock.elapsedTime;

    // Frame-rate-independent exponential lerp damping for pointer parallax
    const damp = 1 - Math.exp(-5.5 * delta);
    this.currentPointer.x += (this.targetPointer.x - this.currentPointer.x) * damp;
    this.currentPointer.y += (this.targetPointer.y - this.currentPointer.y) * damp;

    // Combine ScrollTrigger camera coordinates with subtle parallax offset
    const parallaxScale = this.reducedMotion || this.isMobile ? 0 : 0.34;
    this.camera.position.set(
      this.cameraRig.posX + this.currentPointer.x * parallaxScale,
      this.cameraRig.posY + this.currentPointer.y * parallaxScale * 0.7,
      this.cameraRig.posZ
    );

    this._lookTarget.set(this.cameraRig.lookX, this.cameraRig.lookY, this.cameraRig.lookZ);
    this.camera.lookAt(this._lookTarget);

    this.core.update(elapsed, delta, this.currentPointer, this.reducedMotion);

    if (this.composer) {
      this.composer.render();
    } else {
      this.renderer.render(this.scene, this.camera);
    }
  }

  dispose() {
    if (this.isDisposed) return;
    this.isDisposed = true;

    window.clearTimeout(this._resizeTimer);
    window.removeEventListener("pointermove", this._onPointerMove);
    document.removeEventListener("pointerleave", this._onPointerLeave);
    window.removeEventListener("resize", this._onResize);
    document.removeEventListener("visibilitychange", this._onVisibility);
    this.canvas.removeEventListener("webglcontextlost", this._onContextLost);
    this.canvas.removeEventListener("webglcontextrestored", this._onContextRestored);

    this.core.dispose();
    if (this.composer) this.composer.dispose();
    this.renderer.dispose();
  }
}
