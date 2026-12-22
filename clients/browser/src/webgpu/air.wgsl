// Replay of the outdoor four-interval extinction target in living-air.ts.
// Capture rows remain in WebGL readPixels order. The first WebGPU row
// represents the bottom of the original image, including in the light map.
struct Camera {
  lensInverse: mat4x4f,
  eyeToLight: mat4x4f,
}
@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var light: texture_depth_2d;
@group(0) @binding(2) var comparison: sampler_comparison;

@vertex fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
  let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
  return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

// Copy the original sampled float depths without projecting them again.
@group(0) @binding(3) var captured: texture_2d<f32>;
@fragment fn importDepth(@builtin(position) pixel: vec4f) -> @builtin(frag_depth) f32 {
  return textureLoad(captured, vec2i(pixel.xy), 0).r;
}

fn shade(q: vec3f) -> f32 {
  let border = max(abs(q.x - 0.5), abs(q.y - 0.5));
  let fade = 1.0 - smoothstep(0.33, 0.497, border);
  return (1.0 - textureSampleCompareLevel(light, comparison, q.xy, q.z)) * fade;
}

struct Screen {
  @builtin(position) pixel: vec4f,
  @location(0) ndc: vec2f,
}

// Mirror the WebGL quad and interpolate its ray coordinates in hardware.
@vertex fn plane(@builtin(vertex_index) index: u32) -> Screen {
  let vertices = array(vec2f(-1,1), vec2f(-1,-1), vec2f(1,1),
                       vec2f(-1,-1), vec2f(1,-1), vec2f(1,1));
  let ndc = vertices[index];
  return Screen(vec4f(ndc.x, -ndc.y, 0.0, 1.0), ndc);
}

@fragment fn atmosphere(in: Screen) -> @location(0) vec4f {
  let pixel = in.pixel;
  let ndc = in.ndc;
  let dir = normalize((camera.lensInverse * vec4f(ndc, 0.0, 1.0)).xyz);
  let m = camera.eyeToLight;
  // The captured orthographic light transform uses WebGL clip space [-1,1].
  let origin = m[3].xyz * 0.5 + vec3f(0.5, 0.5, 0.49982);
  let stepUV = mat3x3f(m[0].xyz, m[1].xyz, m[2].xyz) * dir * 0.5;
  let phase = fract(52.982 * fract(dot(pixel.xy, vec2f(0.06711, 0.00584))));
  var shadow = vec4f(0.0);
  for (var i = 0; i < 7; i++) {
    let d = vec4f(0,9,23,46) + vec4f(9,14,23,34) * ((f32(i) + phase) / 7.0);
    shadow += vec4f(shade(origin + stepUV * d.x), shade(origin + stepUV * d.y),
                    shade(origin + stepUV * d.z), shade(origin + stepUV * d.w));
  }
  return shadow / 7.0;
}
