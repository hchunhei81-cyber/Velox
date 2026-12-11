import gsap from "gsap";
import { ScrollTrigger } from "gsap/ScrollTrigger";
import Lenis from "lenis";

gsap.registerPlugin(ScrollTrigger);

/**
 * Initializes Lenis inertial scrolling, syncs it with GSAP ScrollTrigger,
 * and choreographs the 5 DOM sections to exact 3D camera & CompilerCore morph states.
 */
export function initScrollChoreography(scene, { reducedMotion = false } = {}) {
  const progressBar = document.querySelector(".scroll-progress-bar");
  const navLinks = [...document.querySelectorAll(".main-nav .nav-link[href^='#']")];

  if (reducedMotion) {
    setupStaticNavSpy(navLinks);
    return {
      destroy() {},
    };
  }

  // Smooth inertial scrolling via Lenis
  const lenis = new Lenis({
    duration: 1.15,
    easing: (t) => Math.min(1, 1.001 - Math.pow(2, -10 * t)),
    orientation: "vertical",
    smoothWheel: true,
  });

  lenis.on("scroll", ScrollTrigger.update);

  // Unified GSAP ticker drives Lenis + WebGL scene rendering in lockstep
  const onTick = (time) => {
    lenis.raf(time * 1000);
    if (scene) {
      scene.renderFrame();
    }
  };

  gsap.ticker.add(onTick);
  gsap.ticker.lagSmoothing(0);

  // Smooth anchor scrolling for in-page navigation links
  const anchorListeners = [];
  document.querySelectorAll('a[href^="#"]').forEach((anchor) => {
    const handler = (e) => {
      const id = anchor.getAttribute("href");
      if (!id || id === "#") return;
      const target = document.querySelector(id);
      if (!target) return;
      e.preventDefault();
      lenis.scrollTo(target, { offset: -64 });
    };
    anchor.addEventListener("click", handler);
    anchorListeners.push([anchor, handler]);
  });

  // Scroll progress hairline indicator in fixed header
  if (progressBar) {
    gsap.to(progressBar, {
      scaleX: 1,
      ease: "none",
      scrollTrigger: {
        trigger: document.body,
        start: "top top",
        end: "bottom bottom",
        scrub: 0.3,
      },
    });
  }

  // Section-by-section 3D camera & CompilerCore morph choreography (scrub: 1.5)
  if (scene) {
    const cam = scene.cameraRig;
    const core = scene.core.state;
    const isNarrow = window.matchMedia("(max-width: 900px)").matches;

    // S2: Principles — elevated architectural vantage, 3 gimbal rings fan into 3 planes
    const principlesEl = document.getElementById("principles");
    if (principlesEl) {
      const tlPrinciples = gsap.timeline({
        scrollTrigger: {
          trigger: principlesEl,
          start: "top bottom",
          end: "center center",
          scrub: 1.5,
        },
      });

      tlPrinciples
        .to(cam, {
          posX: 0.0,
          posY: 2.1,
          posZ: 6.8,
          lookX: 0.0,
          lookY: -0.35,
          lookZ: 0.0,
          ease: "none",
        }, 0)
        .to(core, {
          morph: 0.3,
          ringSpread: 1.0,
          cageExplode: 0.25,
          pipelineAlign: 0.0,
          coreX: 0.0,
          coreY: isNarrow ? 0.2 : 0.55,
          ease: "none",
        }, 0);
    }

    // S3: Features — intimate close-up between flanking cards, drafting cage explodes
    const featuresEl = document.getElementById("features");
    if (featuresEl) {
      const tlFeatures = gsap.timeline({
        scrollTrigger: {
          trigger: featuresEl,
          start: "top bottom",
          end: "bottom center",
          scrub: 1.5,
        },
      });

      tlFeatures
        .to(cam, {
          posX: isNarrow ? 0.0 : -0.35,
          posY: 0.1,
          posZ: 5.1,
          lookX: 0.0,
          lookY: 0.0,
          lookZ: 0.0,
          ease: "none",
        }, 0)
        .to(core, {
          morph: 0.72,
          ringSpread: 0.55,
          cageExplode: 1.0,
          pipelineAlign: 0.2,
          coreX: 0.0,
          coreY: 0.0,
          ease: "none",
        }, 0);
    }

    // S4: Quickstart — core glides left, rings lock coaxially into native compilation pipeline
    const quickstartEl = document.getElementById("quickstart");
    if (quickstartEl) {
      const tlQuickstart = gsap.timeline({
        scrollTrigger: {
          trigger: quickstartEl,
          start: "top bottom",
          end: "center center",
          scrub: 1.5,
        },
      });

      tlQuickstart
        .to(cam, {
          posX: isNarrow ? 0.0 : 1.65,
          posY: -0.2,
          posZ: 5.4,
          lookX: isNarrow ? 0.0 : -0.6,
          lookY: 0.0,
          lookZ: 0.0,
          ease: "none",
        }, 0)
        .to(core, {
          morph: 1.0,
          ringSpread: 0.0,
          cageExplode: 0.1,
          pipelineAlign: 1.0,
          coreX: isNarrow ? 0.0 : -1.45,
          coreY: 0.0,
          ease: "none",
        }, 0);
    }

    // S5: CTA — heroic low-angle upward gaze, serene self-hosting equilibrium
    const ctaEl = document.getElementById("cta");
    if (ctaEl) {
      const tlCta = gsap.timeline({
        scrollTrigger: {
          trigger: ctaEl,
          start: "top bottom",
          end: "bottom bottom",
          scrub: 1.5,
        },
      });

      tlCta
        .to(cam, {
          posX: isNarrow ? 0.0 : -1.2,
          posY: -1.15,
          posZ: 6.4,
          lookX: isNarrow ? 0.0 : 0.45,
          lookY: 0.25,
          lookZ: 0.0,
          ease: "none",
        }, 0)
        .to(core, {
          morph: 0.18,
          ringSpread: 0.35,
          cageExplode: 0.05,
          pipelineAlign: 0.0,
          coreX: isNarrow ? 0.0 : 1.15,
          coreY: 0.35,
          ease: "none",
        }, 0);
    }
  }

  // Active nav link synchronization via ScrollTrigger
  ["home", "features", "quickstart"].forEach((id) => {
    const el = document.getElementById(id);
    if (!el) return;
    ScrollTrigger.create({
      trigger: el,
      start: "top 48%",
      end: "bottom 48%",
      onEnter: () => setActiveNav(navLinks, `#${id}`),
      onEnterBack: () => setActiveNav(navLinks, `#${id}`),
    });
  });

  // Refresh triggers on resize
  const onResizeRefresh = () => ScrollTrigger.refresh();
  window.addEventListener("resize", onResizeRefresh, { passive: true });

  return {
    lenis,
    destroy() {
      window.removeEventListener("resize", onResizeRefresh);
      anchorListeners.forEach(([el, fn]) => el.removeEventListener("click", fn));
      gsap.ticker.remove(onTick);
      ScrollTrigger.getAll().forEach((st) => st.kill());
      lenis.destroy();
    },
  };
}

function setActiveNav(navLinks, hash) {
  navLinks.forEach((link) => {
    link.classList.toggle("active", link.getAttribute("href") === hash);
  });
}

function setupStaticNavSpy(navLinks) {
  if (!("IntersectionObserver" in window)) return;
  const observer = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          setActiveNav(navLinks, `#${entry.target.id}`);
        }
      });
    },
    { rootMargin: "-25% 0px -65% 0px" }
  );
  ["home", "features", "quickstart"].forEach((id) => {
    const el = document.getElementById(id);
    if (el) observer.observe(el);
  });
}
