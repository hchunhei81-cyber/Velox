// Lightweight Lenis smooth scroll enhancer for tutorial.html (preserves tutorial.js & reduced-motion)

async function initTutorialScroll() {
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  try {
    const { default: Lenis } = await import("lenis");
    const lenis = new Lenis({
      duration: 1.05,
      easing: (t) => Math.min(1, 1.001 - Math.pow(2, -10 * t)),
      smoothWheel: true,
    });

    let rafId = 0;
    const raf = (time) => {
      lenis.raf(time);
      rafId = window.requestAnimationFrame(raf);
    };
    rafId = window.requestAnimationFrame(raf);

    // Smoothly scroll TOC & hash links through Lenis
    document.querySelectorAll('a[href^="#"]').forEach((link) => {
      link.addEventListener("click", (e) => {
        const hash = link.getAttribute("href");
        if (!hash || hash === "#") return;
        const target = document.querySelector(hash);
        if (!target) return;
        e.preventDefault();
        lenis.scrollTo(target, { offset: -80 });
      });
    });

    // Enhance back-to-top button through Lenis
    const backTop = document.getElementById("backTop");
    if (backTop) {
      backTop.addEventListener("click", (e) => {
        e.stopImmediatePropagation();
        lenis.scrollTo(0);
      }, true);
    }

    window.addEventListener("pagehide", () => {
      window.cancelAnimationFrame(rafId);
      lenis.destroy();
    }, { once: true });
  } catch (err) {
    console.warn("[Velox Tutorial] Smooth scroll fallback active:", err);
  }
}

initTutorialScroll();
