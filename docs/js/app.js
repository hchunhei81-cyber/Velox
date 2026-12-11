import { initUI } from "./ui.js";

function supportsWebGL() {
  try {
    const testCanvas = document.createElement("canvas");
    return Boolean(
      window.WebGL2RenderingContext && testCanvas.getContext("webgl2")
    ) || Boolean(testCanvas.getContext("webgl"));
  } catch {
    return false;
  }
}

async function bootstrap() {
  // Always initialize preserved UI controls immediately (never gated by WebGL or CDN)
  initUI();

  const canvas = document.getElementById("webgl-stage");
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  let scene = null;
  let scrollController = null;

  if (canvas && supportsWebGL()) {
    try {
      const { VeloxScene } = await import("./scene.js");
      scene = new VeloxScene(canvas, { reducedMotion });
      document.documentElement.classList.add("has-webgl");
    } catch (err) {
      console.warn("[Velox] WebGL scene fallback active:", err);
      document.documentElement.classList.add("no-webgl");
    }
  } else {
    document.documentElement.classList.add("no-webgl");
  }

  try {
    const { initScrollChoreography } = await import("./scroll.js");
    scrollController = initScrollChoreography(scene, { reducedMotion });
  } catch (err) {
    console.warn("[Velox] Scroll choreography fallback active:", err);
    // If scroll module failed to load but WebGL succeeded, keep a lightweight RAF loop
    if (scene && !reducedMotion) {
      let rafId = 0;
      const tick = () => {
        scene.renderFrame();
        rafId = window.requestAnimationFrame(tick);
      };
      rafId = window.requestAnimationFrame(tick);
      window.addEventListener("pagehide", () => window.cancelAnimationFrame(rafId), { once: true });
    }
  }

  // Clean up GPU buffers, event listeners, Lenis, and ScrollTriggers on page teardown
  window.addEventListener("pagehide", () => {
    if (scrollController) scrollController.destroy();
    if (scene) scene.dispose();
  }, { once: true });
}

bootstrap();
