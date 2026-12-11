import * as THREE from "three";
import {
  monolithVertexShader,
  monolithFragmentShader,
  particleVertexShader,
  particleFragmentShader,
} from "../shaders/core-shaders.js";

/**
 * Procedural Velox Staged Compiler Core ("V-Prism Lattice")
 * - Inner custom-GLSL monolith (organic .vx source -> quantized native crystal)
 * - 3 machined olive-bronze gimbal rings (Simple / Safe / Fast & type-checking lock)
 * - Isometric Hairline drafting cage (EdgesGeometry architectural strokes)
 * - Internal AST node struts revealed on explode
 * - GPU-driven token dust field
 */
export class CompilerCore {
  constructor({ isMobile = false, pixelRatio = 1, fogColor = 0x111318, fogDensity = 0.048 } = {}) {
    this.isMobile = isMobile;
    this.root = new THREE.Group();
    this.assembly = new THREE.Group();
    this.root.add(this.assembly);

    this.state = {
      morph: 0,
      ringSpread: 0.15,
      cageExplode: 0,
      pipelineAlign: 0,
      coreX: 0.15,
      coreY: 0.15,
      rotSpeed: 1,
    };

    this._buildMonolith(fogColor, fogDensity);
    this._buildGimbalRings();
    this._buildDraftingCage();
    this._buildAstStruts();
    this._buildParticles(pixelRatio);
  }

  _buildMonolith(fogColor, fogDensity) {
    const detail = this.isMobile ? 2 : 4;
    const geometry = new THREE.IcosahedronGeometry(0.96, detail);

    this.monolithMaterial = new THREE.ShaderMaterial({
      vertexShader: monolithVertexShader,
      fragmentShader: monolithFragmentShader,
      uniforms: {
        uTime: { value: 0 },
        uMorph: { value: 0 },
        uExplode: { value: 0 },
        uPipelineAlign: { value: 0 },
        uPointer: { value: new THREE.Vector2(0, 0) },
        uBaseColor: { value: new THREE.Color(0x1b1f27) },
        uOliveColor: { value: new THREE.Color(0x74b2f0) },
        uClayColor: { value: new THREE.Color(0xe5b35a) },
        uFogColor: { value: new THREE.Color(fogColor) },
        uFogDensity: { value: fogDensity },
      },
    });

    this.monolith = new THREE.Mesh(geometry, this.monolithMaterial);
    this.assembly.add(this.monolith);
  }

  _buildGimbalRings() {
    this.ringGroup = new THREE.Group();
    this.rings = [];

    const ringSpecs = [
      { radius: 1.44, tube: 0.032, color: 0x2d3340, tilt: [0.42, 0.15, 0.2], speed: 0.28 },
      { radius: 1.66, tube: 0.024, color: 0x628ec4, tilt: [-0.65, 0.4, -0.3], speed: -0.22 },
      { radius: 1.88, tube: 0.018, color: 0xdca84f, tilt: [1.05, -0.35, 0.55], speed: 0.17 },
    ];

    const radialSegments = this.isMobile ? 8 : 16;
    const tubularSegments = this.isMobile ? 48 : 96;

    ringSpecs.forEach((spec, idx) => {
      const geo = new THREE.TorusGeometry(spec.radius, spec.tube, radialSegments, tubularSegments);
      const mat = new THREE.MeshPhysicalMaterial({
        color: spec.color,
        metalness: 0.76,
        roughness: 0.24,
        clearcoat: 0.55,
        clearcoatRoughness: 0.2,
      });

      const mesh = new THREE.Mesh(geo, mat);
      mesh.rotation.set(spec.tilt[0], spec.tilt[1], spec.tilt[2]);
      mesh.userData = {
        index: idx,
        baseTilt: new THREE.Euler(spec.tilt[0], spec.tilt[1], spec.tilt[2]),
        speed: spec.speed,
      };
      this.rings.push(mesh);
      this.ringGroup.add(mesh);
    });

    this.assembly.add(this.ringGroup);
  }

  _buildDraftingCage() {
    this.cageGroup = new THREE.Group();

    // Hairline-inspired isometric octahedral wireframe cage
    const outerGeo = new THREE.OctahedronGeometry(2.05, 1);
    const edges = new THREE.EdgesGeometry(outerGeo, 14);
    outerGeo.dispose();

    const lineMat = new THREE.LineBasicMaterial({
      color: 0x74b2f0,
      transparent: true,
      opacity: 0.34,
    });

    this.cageWire = new THREE.LineSegments(edges, lineMat);
    this.cageGroup.add(this.cageWire);

    // Secondary inner precision diamond frame in operator amber
    const innerGeo = new THREE.OctahedronGeometry(1.32, 0);
    const innerEdges = new THREE.EdgesGeometry(innerGeo, 10);
    innerGeo.dispose();

    const innerMat = new THREE.LineBasicMaterial({
      color: 0xe5b35a,
      transparent: true,
      opacity: 0.46,
    });

    this.innerWire = new THREE.LineSegments(innerEdges, innerMat);
    this.cageGroup.add(this.innerWire);

    this.assembly.add(this.cageGroup);
  }

  _buildAstStruts() {
    // 6 architectural anchor nodes + radial struts revealed during #features explode
    this.astGroup = new THREE.Group();
    this.astNodes = [];

    const dirs = [
      new THREE.Vector3(1, 0, 0),
      new THREE.Vector3(-1, 0, 0),
      new THREE.Vector3(0, 1, 0),
      new THREE.Vector3(0, -1, 0),
      new THREE.Vector3(0, 0, 1),
      new THREE.Vector3(0, 0, -1),
    ];

    const nodeGeo = new THREE.OctahedronGeometry(0.085, 0);
    const nodeMat = new THREE.MeshPhysicalMaterial({
      color: 0xe5b35a,
      metalness: 0.55,
      roughness: 0.24,
      clearcoat: 0.45,
    });
    const strutMat = new THREE.LineBasicMaterial({
      color: 0x74b2f0,
      transparent: true,
      opacity: 0.48,
    });

    dirs.forEach((dir) => {
      const node = new THREE.Mesh(nodeGeo, nodeMat);
      node.userData = { dir: dir.clone() };
      node.position.copy(dir).multiplyScalar(1.35);
      this.astNodes.push(node);
      this.astGroup.add(node);

      const lineGeo = new THREE.BufferGeometry().setFromPoints([
        dir.clone().multiplyScalar(0.95),
        dir.clone().multiplyScalar(1.85),
      ]);
      const strut = new THREE.Line(lineGeo, strutMat);
      this.astGroup.add(strut);
    });

    this.assembly.add(this.astGroup);
  }

  _buildParticles(pixelRatio) {
    const count = this.isMobile ? 220 : 560;
    const positions = new Float32Array(count * 3);
    const scales = new Float32Array(count);
    const phases = new Float32Array(count);

    for (let i = 0; i < count; i++) {
      const radius = 2.1 + Math.random() * 3.6;
      const theta = Math.random() * Math.PI * 2;
      const phi = Math.acos(2 * Math.random() - 1);

      positions[i * 3] = radius * Math.sin(phi) * Math.cos(theta);
      positions[i * 3 + 1] = radius * Math.cos(phi) * 0.72;
      positions[i * 3 + 2] = radius * Math.sin(phi) * Math.sin(theta);

      scales[i] = 0.65 + Math.random() * 1.45;
      phases[i] = Math.random() * Math.PI * 2;
    }

    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    geometry.setAttribute("aScale", new THREE.BufferAttribute(scales, 1));
    geometry.setAttribute("aPhase", new THREE.BufferAttribute(phases, 1));

    this.particleMaterial = new THREE.ShaderMaterial({
      vertexShader: particleVertexShader,
      fragmentShader: particleFragmentShader,
      transparent: true,
      depthWrite: false,
      uniforms: {
        uTime: { value: 0 },
        uExplode: { value: 0 },
        uPixelRatio: { value: pixelRatio },
        uColorA: { value: new THREE.Color(0x74b2f0) },
        uColorB: { value: new THREE.Color(0xe5b35a) },
      },
    });

    this.particles = new THREE.Points(geometry, this.particleMaterial);
    this.root.add(this.particles);
  }

  setPixelRatio(dpr) {
    if (this.particleMaterial) {
      this.particleMaterial.uniforms.uPixelRatio.value = dpr;
    }
  }

  update(elapsed, delta, pointer, reducedMotion = false) {
    const t = reducedMotion ? 0.6 : elapsed;
    const s = this.state;

    // Position offset in world space (keeps negative space clear for alternating HUD)
    this.root.position.x = s.coreX;
    this.root.position.y = s.coreY + (reducedMotion ? 0 : Math.sin(t * 0.65) * 0.06);

    // Subtle pointer tilt on assembly
    this.assembly.rotation.y = (reducedMotion ? 0.35 : t * 0.14 * s.rotSpeed) + pointer.x * 0.16;
    this.assembly.rotation.x = pointer.y * -0.12;

    // Monolith shader uniforms
    const mUniforms = this.monolithMaterial.uniforms;
    mUniforms.uTime.value = t;
    mUniforms.uMorph.value = s.morph;
    mUniforms.uExplode.value = s.cageExplode;
    mUniforms.uPipelineAlign.value = s.pipelineAlign;
    mUniforms.uPointer.value.set(pointer.x, pointer.y);

    // Gimbal rings: spread into 3 horizontal planes (Principles) or lock coaxially (Quickstart)
    this.rings.forEach((ring, idx) => {
      const { baseTilt, speed } = ring.userData;
      const offsetIndex = idx - 1; // -1, 0, +1

      // Spread along Y in Principles section
      const targetY = offsetIndex * s.ringSpread * 0.58;
      // Coaxial Z depth alignment in Quickstart pipeline section
      const targetZ = offsetIndex * s.pipelineAlign * 0.42;
      ring.position.set(0, targetY, targetZ);

      // Blend rotation from orbital tilt -> horizontal spread -> coaxial pipeline face
      const flatX = Math.PI * 0.5;
      const spreadBlend = s.ringSpread * 0.85;
      const pipeBlend = s.pipelineAlign;

      let rx = THREE.MathUtils.lerp(baseTilt.x, flatX, spreadBlend);
      let ry = THREE.MathUtils.lerp(baseTilt.y, 0, spreadBlend);
      let rz = baseTilt.z + (reducedMotion ? 0 : t * speed * (1 + pipeBlend * 1.4));

      rx = THREE.MathUtils.lerp(rx, 0, pipeBlend);
      ry = THREE.MathUtils.lerp(ry, 0, pipeBlend);

      ring.rotation.set(rx, ry, rz);
      const scale = 1 + s.cageExplode * 0.12 - pipeBlend * idx * 0.08;
      ring.scale.setScalar(scale);
    });

    // Drafting cage explode & counter-rotation
    const cageScale = 1 + s.cageExplode * 0.36;
    this.cageWire.scale.setScalar(cageScale);
    this.cageWire.rotation.y = reducedMotion ? 0.2 : -t * 0.08;
    this.cageWire.rotation.x = reducedMotion ? 0.15 : t * 0.05;
    this.cageWire.material.opacity = 0.26 + s.cageExplode * 0.24;

    this.innerWire.scale.setScalar(1 + s.cageExplode * 0.18);
    this.innerWire.rotation.y = reducedMotion ? -0.3 : t * 0.22;

    // AST nodes expand outward during Features exploded view
    this.astGroup.visible = s.cageExplode > 0.02;
    this.astGroup.scale.setScalar(0.85 + s.cageExplode * 0.42);
    this.astNodes.forEach((node) => {
      node.position.copy(node.userData.dir).multiplyScalar(1.2 + s.cageExplode * 0.72);
    });

    // Particle field uniforms
    this.particleMaterial.uniforms.uTime.value = t;
    this.particleMaterial.uniforms.uExplode.value = s.cageExplode;
  }

  dispose() {
    this.root.traverse((obj) => {
      if (obj.geometry) obj.geometry.dispose();
      if (obj.material) {
        if (Array.isArray(obj.material)) {
          obj.material.forEach((m) => m.dispose());
        } else {
          obj.material.dispose();
        }
      }
    });
  }
}
