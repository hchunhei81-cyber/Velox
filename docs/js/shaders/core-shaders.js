// Custom GLSL shaders for the Velox Staged Compiler Core & Token Particle Field

export const monolithVertexShader = /* glsl */ `
  uniform float uTime;
  uniform float uMorph;
  uniform float uExplode;
  uniform vec2 uPointer;

  varying vec3 vNormal;
  varying vec3 vWorldPosition;
  varying vec3 vLocalPosition;
  varying float vDisplacement;

  // Compact 3D simplex noise (Ashima)
  vec3 mod289(vec3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
  vec4 mod289(vec4 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
  vec4 permute(vec4 x) { return mod289(((x * 34.0) + 1.0) * x); }
  vec4 taylorInvSqrt(vec4 r) { return 1.79284291400159 - 0.85373472095314 * r; }

  float snoise(vec3 v) {
    const vec2 C = vec2(1.0 / 6.0, 1.0 / 3.0);
    const vec4 D = vec4(0.0, 0.5, 1.0, 2.0);
    vec3 i  = floor(v + dot(v, C.yyy));
    vec3 x0 = v - i + dot(i, C.xxx);
    vec3 g  = step(x0.yzx, x0.xyz);
    vec3 l  = 1.0 - g;
    vec3 i1 = min(g.xyz, l.zxy);
    vec3 i2 = max(g.xyz, l.zxy);
    vec3 x1 = x0 - i1 + C.xxx;
    vec3 x2 = x0 - i2 + C.yyy;
    vec3 x3 = x0 - D.yyy;
    i = mod289(i);
    vec4 p = permute(permute(permute(
      i.z + vec4(0.0, i1.z, i2.z, 1.0))
      + i.y + vec4(0.0, i1.y, i2.y, 1.0))
      + i.x + vec4(0.0, i1.x, i2.x, 1.0));
    float n_ = 0.142857142857;
    vec3 ns = n_ * D.wyz - D.xzx;
    vec4 j = p - 49.0 * floor(p * ns.z * ns.z);
    vec4 x_ = floor(j * ns.z);
    vec4 y_ = floor(j - 7.0 * x_);
    vec4 x = x_ * ns.x + ns.yyyy;
    vec4 y = y_ * ns.x + ns.yyyy;
    vec4 h = 1.0 - abs(x) - abs(y);
    vec4 b0 = vec4(x.xy, y.xy);
    vec4 b1 = vec4(x.zw, y.zw);
    vec4 s0 = floor(b0) * 2.0 + 1.0;
    vec4 s1 = floor(b1) * 2.0 + 1.0;
    vec4 sh = -step(h, vec4(0.0));
    vec4 a0 = b0.xzyw + s0.xzyw * sh.xxyy;
    vec4 a1 = b1.xzyw + s1.xzyw * sh.zzww;
    vec3 p0 = vec3(a0.xy, h.x);
    vec3 p1 = vec3(a0.zw, h.y);
    vec3 p2 = vec3(a1.xy, h.z);
    vec3 p3 = vec3(a1.zw, h.w);
    vec4 norm = taylorInvSqrt(vec4(dot(p0, p0), dot(p1, p1), dot(p2, p2), dot(p3, p3)));
    p0 *= norm.x; p1 *= norm.y; p2 *= norm.z; p3 *= norm.w;
    vec4 m = max(0.6 - vec4(dot(x0, x0), dot(x1, x1), dot(x2, x2), dot(x3, x3)), 0.0);
    m = m * m;
    return 42.0 * dot(m * m, vec4(dot(p0, x0), dot(p1, x1), dot(p2, x2), dot(p3, x3)));
  }

  void main() {
    vLocalPosition = position;

    // Organic high-level source wave (uMorph -> 0) vs quantized native crystal (uMorph -> 1)
    float n1 = snoise(position * 1.45 + vec3(uTime * 0.24, -uTime * 0.18, uTime * 0.15));
    float quantized = floor(n1 * 5.0 + 0.5) / 5.0;
    float blendedNoise = mix(n1, quantized, smoothstep(0.15, 0.9, uMorph));

    // Octahedral architectural sharpening as compilation advances
    vec3 absPos = abs(position);
    float facetPull = (absPos.x + absPos.y + absPos.z) * 0.24;
    float disp = blendedNoise * mix(0.14, 0.08, uMorph) + facetPull * uMorph * 0.22;

    // Subtle radial breathing when exploded in Features section
    disp += uExplode * 0.06 * sin(position.y * 4.0 + uTime * 1.2);

    vec3 displaced = position + normal * disp;

    // Subtle pointer-reactive micro-shear
    displaced.x += uPointer.x * 0.04 * displaced.y;
    displaced.y += uPointer.y * 0.04 * displaced.x;

    vDisplacement = blendedNoise;
    vNormal = normalize(normalMatrix * normal);

    vec4 worldPos = modelMatrix * vec4(displaced, 1.0);
    vWorldPosition = worldPos.xyz;

    gl_Position = projectionMatrix * viewMatrix * worldPos;
  }
`;

export const monolithFragmentShader = /* glsl */ `
  uniform float uTime;
  uniform float uMorph;
  uniform float uPipelineAlign;
  uniform vec3 uBaseColor;
  uniform vec3 uOliveColor;
  uniform vec3 uClayColor;
  uniform vec3 uFogColor;
  uniform float uFogDensity;

  varying vec3 vNormal;
  varying vec3 vWorldPosition;
  varying vec3 vLocalPosition;
  varying float vDisplacement;

  void main() {
    vec3 viewDir = normalize(cameraPosition - vWorldPosition);
    vec3 normal = normalize(vNormal);

    // Directional architectural lighting
    vec3 keyDir = normalize(vec3(0.65, 0.85, 0.72));
    vec3 fillDir = normalize(vec3(-0.7, -0.2, 0.5));
    float keyLight = max(dot(normal, keyDir), 0.0);
    float fillLight = max(dot(normal, fillDir), 0.0) * 0.35;

    // Specular highlight for brushed anodized graphite feel
    vec3 halfVec = normalize(keyDir + viewDir);
    float spec = pow(max(dot(normal, halfVec), 0.0), 42.0);

    // Analytic Fresnel rim — shifts from botanical olive to terracotta clay during compilation
    float fresnel = pow(1.0 - max(dot(viewDir, normal), 0.0), 2.8);
    vec3 rimTone = mix(uOliveColor, uClayColor, clamp(uPipelineAlign * 0.75 + uMorph * 0.25, 0.0, 1.0));

    // Precision architectural scanlines during compilation pipeline stage
    float scan = sin(vLocalPosition.y * 28.0 - uTime * 3.2) * 0.5 + 0.5;
    float scanMask = smoothstep(0.84, 0.99, scan) * (0.08 + uPipelineAlign * 0.22);

    vec3 color = uBaseColor * (0.48 + keyLight * 0.68 + fillLight);
    color += uOliveColor * (vDisplacement * 0.14 + 0.06);
    color += rimTone * fresnel * 1.15;
    color += vec3(0.98, 0.96, 0.91) * spec * 0.48;
    color += uClayColor * scanMask * 0.75;

    // Exponential squared fog matching scene FogExp2 (#f5f1e8)
    float depth = length(cameraPosition - vWorldPosition);
    float fogFactor = 1.0 - exp(-uFogDensity * uFogDensity * depth * depth);
    color = mix(color, uFogColor, clamp(fogFactor, 0.0, 1.0));

    gl_FragColor = vec4(color, 1.0);
  }
`;

export const particleVertexShader = /* glsl */ `
  uniform float uTime;
  uniform float uExplode;
  uniform float uPixelRatio;

  attribute float aScale;
  attribute float aPhase;

  varying float vAlpha;
  varying float vTone;

  void main() {
    vec3 pos = position;

    // Gentle toroidal orbital drift on GPU
    float angle = uTime * 0.12 + aPhase;
    float cosA = cos(angle);
    float sinA = sin(angle);
    pos.xz = mat2(cosA, -sinA, sinA, cosA) * pos.xz;

    pos.y += sin(uTime * 0.45 + aPhase * 3.0) * 0.12;
    pos *= 1.0 + uExplode * 0.34;

    vec4 mvPosition = modelViewMatrix * vec4(pos, 1.0);
    gl_Position = projectionMatrix * mvPosition;

    float dist = max(1.0, -mvPosition.z);
    gl_PointSize = clamp(aScale * uPixelRatio * (18.0 / dist), 1.5, 6.0);

    // Soft distance fade into warm vellum fog
    vAlpha = smoothstep(14.0, 4.2, dist) * (0.28 + 0.22 * sin(uTime * 0.7 + aPhase));
    vTone = fract(aPhase * 1.618);
  }
`;

export const particleFragmentShader = /* glsl */ `
  uniform vec3 uColorA;
  uniform vec3 uColorB;

  varying float vAlpha;
  varying float vTone;

  void main() {
    vec2 centered = gl_PointCoord - 0.5;
    float d = length(centered);
    if (d > 0.5) discard;

    float softness = smoothstep(0.5, 0.12, d);
    vec3 color = mix(uColorA, uColorB, step(0.68, vTone));
    gl_FragColor = vec4(color, vAlpha * softness);
  }
`;
