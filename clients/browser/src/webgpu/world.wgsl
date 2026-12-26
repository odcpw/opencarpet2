// Appended to air.wgsl for outdoor rendering. The input colour pyramid
// and depth are from the same player frame. Keep the WebGL row convention.
struct Optics {
  rect: vec4f,
  up: vec4f,
  sunDensity: vec4f,
  fillShadow: vec4f,
  directGain: vec4f,
  // Measured positions from GLSL float(i)/5. in both six-tap loops.
  // Rounding here can move a nearest sample across a silhouette.
  steps: array<vec4f,2>,
  spellLens: vec4f,
  spellPressure: f32,
  blastEast: vec4f,
  blastSouth: vec3f,
  arcPath: array<vec4f,4>,
  funnel: array<vec4f,2>,
}
@group(0) @binding(10) var blastMap: texture_2d<f32>;
@group(0) @binding(4) var<uniform> optics: Optics;
@group(0) @binding(5) var scene: texture_2d<f32>;
@group(0) @binding(6) var depth: texture_depth_2d;
@group(0) @binding(7) var intervals: texture_2d<f32>;
@group(0) @binding(8) var linear: sampler;
@group(0) @binding(9) var point: sampler;

fn local(uv: vec2f) -> vec2f {
  return (uv - optics.rect.xy) / optics.rect.zw;
}

// Average a quadratic density profile over the part of a ray below
// the inversion. Rays grazing the layer have a finite horizontal limit.
fn valleyMass(start: f32, end: f32) -> f32 {
  let a = max(0., 1. - start / 68.);
  let b = max(0., 1. - end / 68.);
  let inside = min(1., max(a, b) * 68. / max(.001, abs(end - start)));
  return inside * (a*a + a*b + b*b) / 3.;
}

fn aerial(uv: vec2f, eye: vec3f, color: vec3f) -> vec3f {
  let len = max(length(eye), .0001);
  let ray = eye / len;
  let rising = dot(ray, optics.up.xyz);
  var distance = min(len, 510.);
  if (rising < -.0001 && optics.up.w > .24) {
    distance = min(distance, (optics.up.w - .24) / -rising);
  }
  let path = min(distance, 80.);
  let dy = rising * path;
  let x = max(.001, abs(dy) / 31.);
  // Integrate a second, shallow layer along the same ray. Reusing the
  // exponential at the lower endpoint makes its scale height 31 / 4.
  // A high flight should see mist below the ridges, while the foreground stays clear.
  let lower = exp(-max(0., optics.up.w + min(0., dy)) / 31.);
  let decay = exp(-x);
  let mass = lower * ((1. - decay) / x);
  let bankMass = mass * lower * lower * lower * .25 * (1. + decay) * (1. + decay * decay);
  let day = smoothstep(.5, 1., optics.fillShadow.w);
  let openAir = optics.sunDensity.w * path * mass * mix(1.06, .68, day);
  let lowAir = bankMass * path * mix(.0046, .0020, day) * smoothstep(6., 58., path);
  // Beyond the shadow map, leave a thin luminous band over open water.
  // A distant ridge ends the ray early. Never continue the ray through it.
  let height = max(0., optics.up.w + rising * min(distance, 240.));
  let beyond = smoothstep(80., 240., distance) * (1. - smoothstep(0., 28., height));
  let opacity = 1. - exp(-openAir - lowAir);
  let lengths = clamp(vec4f(path) - vec4f(0,9,23,46), vec4f(0), vec4f(9,14,23,34));
  let air = textureSampleLevel(intervals, linear, local(uv), 0.);
  let lit = 1. - dot(air, lengths) / max(.001, path);
  let mu = dot(ray, optics.sunDensity.xyz);
  let inv = inverseSqrt(max(.12, 1.4096 - 1.28 * mu));
  let phase = .5904 * inv * inv * inv;
  // Let the key light colour the haze on the sunward side, leaving
  // the opposite horizon in cooler skylight. Keep the bright core soft.
  let forward = smoothstep(.38, .99, mu);
  let skylight = optics.fillShadow.xyz * mix(vec3f(.90, 1.07, 1.16), vec3f(.81, .94, 1.05), day);
  let shaft = lit * (.35 + .24 * forward + .207 * phase);
  let radiance = skylight + optics.directGain.xyz * shaft;
  let lowGlow = optics.directGain.xyz * (lowAir * (.21 + .42 * forward) * lit);
  let bright = smoothstep(.43, 1., max(color.r, max(color.g, color.b)));
  let veil = (skylight * .58 + optics.directGain.xyz * (.18 + .35 * forward)) - color;
  // At altitude the first 80 units of the ray can miss the valley
  // altogether. Integrate the unshadowed tail only up to the surface.
  let altitude = smoothstep(12., 62., optics.up.w);
  let tail = max(0., distance - 80.);
  let massFar = valleyMass(optics.up.w + dy, optics.up.w + rising * distance);
  let mist = tail * massFar * mix(.0058, .0034, day);
  let source = skylight + optics.directGain.xyz * (.29 + .40 * forward);
  let valley = (source - color) * (mist / (1. + mist));
  let farAir = mix(veil * beyond * mix(.24, .115, day), valley, altitude);
  return color + ((radiance - color) * opacity + lowGlow + farAir) * (1. - .76 * bright);
}

fn sunlit(pos: vec3f) -> f32 {
  let q = (camera.eyeToLight * vec4f(pos,1.)).xyz * .5 + .5;
  let border = max(abs(q.x - .5), abs(q.y - .5));
  if (border >= .499 || q.z <= 0. || q.z >= 1.) { return 1.; }
  var s = 0.;
  var axis = vec2f(.91,.414);
  for (var i = 0; i < 6; i++) {
    let t = optics.steps[i / 4][i % 4];
    let d = axis * ((.82 + 7.2 * t*t) / 2048.);
    let z = q.z - (.00019 + .016 * t*t);
    s += textureSampleCompareLevel(light, comparison, q.xy+d, z)
       + textureSampleCompareLevel(light, comparison, q.xy-d, z);
    axis = mat2x2f(.362,.932,-.932,.362) * axis;
  }
  return mix(s / 12., 1., smoothstep(.33,.499,border));
}

fn depthAt(uv: vec2f) -> f32 {
  return textureSampleLevel(depth,point,uv,0);
}

fn eyePoint(uv: vec2f, z: f32) -> vec3f {
  let p = camera.lensInverse * vec4f(local(uv)*2.-1., z*2.-1., 1.);
  return p.xyz / p.w;
}

fn horizon(uv: vec2f, pos: vec3f, reach: f32) -> f32 {
  let delta = eyePoint(uv, depthAt(uv)) - pos;
  let d2 = dot(delta, delta);
  return delta.z * inverseSqrt(.00006 + d2) * (1. - smoothstep(.05, reach*reach, d2));
}

// Approximate short-range diffuse transfer from the pre-bloom colour
// pyramid. Reject distant surfaces across silhouettes and fade out taps
// leaving the viewport instead of stretching the last visible texel.
fn reflected(uv: vec2f, p: vec3f, lod: f32) -> vec3f {
  let q = abs(local(uv) - .5);
  let edge = 1. - smoothstep(.47, .5, max(q.x, q.y));
  let delta = eyePoint(uv, depthAt(uv)) - p;
  let weight = edge * (1. - smoothstep(.18, 3.24, dot(delta,delta)));
  let source = textureSampleLevel(scene, linear, uv, lod).rgb;
  return clamp(source, vec3f(0.), vec3f(1.)) * weight;
}

fn visibility(uv: vec2f, color: vec3f) -> vec3f {
  // Match the GL horizon pairs on the depth grid. Rounding each tap
  // independently produces periodic false occlusion when upscaling.
  let size = vec2f(textureDimensions(depth));
  let pixel = 1. / size;
  let center = (floor(uv * size) + .5) * pixel;
  let z = depthAt(center);
  let p = eyePoint(uv,z);
  if (z >= .99999 || -p.z >= 110.) { return aerial(uv,p,color); }
  let base = eyePoint(center,z);
  let radius = clamp(.26 * optics.rect.w / (-p.z * pixel.y), 2., 15.);
  var blocked = 0.;
  var contact = 0.;
  var axis = vec2f(.941,.338);
  for (var i = 0; i < 6; i++) {
    let t = optics.steps[i / 4][i % 4];
    let d = round(axis * (1.45 + radius * t*t)) * pixel;
    let reach = .39 + 1.8*t;
    let pair = horizon(center+d,base,reach) + horizon(center-d,base,reach);
    // A concentrated, nearby occluder should ground the object without
    // darkening the open side of a silhouette. Reuse opposing depth taps.
    let obstruction = clamp(pair - .112, 0., 1.);
    blocked += obstruction;
    contact += obstruction * (1.-t) * (1.-t);
    axis = mat2x2f(.362,.932,-.932,.362) * axis;
  }
  let protect = smoothstep(.68,1.1,max(color.r,max(color.g,color.b)));
  let ao = (blocked * .114 + .054 * contact * (1. - smoothstep(8.,36.,-p.z))) * (1. - smoothstep(32.,110.,-p.z));
  let nearby = 1. - smoothstep(54.,91.,-p.z);
  let light = sunlit(p);
  let key = mix(vec3f(.655,.753,.90), vec3f(1.19,1.108,1.022), light);
  let lighting = (1. - ao * vec3f(.95,.84,.73)) * mix(vec3f(1.), key, optics.fillShadow.w * nearby);
  // Open shadows receive sky fill. Use existing horizon pairs to keep
  // tight contacts dark, and exclude luminous windows and spell cores.
  let dark = 1. - smoothstep(.04, .38, dot(color, vec3f(.25,.62,.13)));
  let openness = max(0., 1. - 1.6 * ao);
  let bounce = optics.fillShadow.xyz * (.115 * nearby * dark * openness * (.93 - .48 * light));
  var indirect = bounce;
  if (-p.z < 54. && dark > 0.) {
    let span = clamp(.37 * optics.rect.w / (-p.z * pixel.y), 3., 22.);
    let lod = min(2.4, log2(span) - .8);
    let d = vec2f(.87, .49) * span;
    let u = d * pixel;
    let v = vec2f(-d.y,d.x) * pixel;
    let sum = reflected(uv+u,p,lod) + reflected(uv-u,p,lod)
            + reflected(uv+v,p,lod) + reflected(uv-v,p,lod);
    let receive = dark * openness * (1. - smoothstep(20.,54.,-p.z));
    indirect += max(vec3f(0.), sum * .25 - color) * (.21 * receive);
  }
  return aerial(uv,p,color * mix(lighting, vec3f(1.), protect) + indirect);
}

fn glow(uv: vec2f, level: f32) -> vec3f {
  let blur = max(vec3f(0.), textureSampleLevel(scene,linear,uv,level).rgb);
  return blur * smoothstep(.51,1.12,max(blur.r,max(blur.g,blur.b)));
}

// Offscreen comparisons use GL row order. Only flip at presentation.
override present: bool = false;
@vertex fn worldPlane(@builtin(vertex_index) index: u32) -> Screen {
  let corners = array(vec2f(0,1), vec2f(0,0), vec2f(1,1),
                      vec2f(0,0), vec2f(1,0), vec2f(1,1));
  let uv = corners[index];
  return Screen(vec4f(uv.x*2.-1., select(1.-uv.y*2., uv.y*2.-1., present), 0., 1.), uv);
}

@fragment fn composite(in: Screen) -> @location(0) vec4f {
  var uv = in.ndc;
  var scatter=0.;
  if(optics.funnel[0].w>0.){
    let p=eyePoint(uv,depthAt(uv));
    let a=optics.funnel[0].xyz;
    let v=optics.funnel[1].xyz-a;
    let ray=normalize(p);
    let axis=v-ray*dot(v,ray);
    let t=clamp(-dot(axis,a)/max(.0001,dot(axis,axis)),0.,1.);
    let q=a+t*v;
    let z=dot(q,ray);
    if(z>.45 && z<length(p)+.1){
      let d=(ray*z-q).xy;
      let r=length(ray*z-q)/(1.4+3.7*t*t);
      let k=(1.-smoothstep(.35,2.3,r))*optics.funnel[0].w;
      let wave=sin(41.*t+optics.funnel[1].w*9.+r*3.);
      uv+=vec2f(-d.y,d.x)/max(.9,length(d))*k*(.0027+.0019*wave);
    }
  }
  if (optics.arcPath[0].w+optics.arcPath[2].w>0.) {
    let scenePoint=eyePoint(uv,depthAt(uv));
    let ray=normalize(scenePoint);
    for(var i=0;i<4;i+=2){
      let a=optics.arcPath[i];
      let b=optics.arcPath[i+1];
      if(a.w<=0.){continue;}
      let v=b.xyz-a.xyz;
      let axis=v-ray*dot(v,ray);
      let t=clamp(-dot(axis,a.xyz)/max(dot(axis,axis),.0001),0.,1.);
      let q=a.xyz+v*t;
      let distanceAlong=dot(q,ray);
      if(distanceAlong<.75 || distanceAlong>length(scenePoint)+.15){continue;}
      let delta=ray*distanceAlong-q;
      let r=length(delta);
      let noise=sin(t*48.+b.w*37.+r*6.);
      let shock=1.-smoothstep(.0,1.05,abs(length(ray*max(0.,dot(ray,b.xyz))-b.xyz)-b.w*22.));
      let wave=(1.-smoothstep(.14,1.67,r))*noise+.84*shock;
      uv+=delta.xy/max(.51,r)*wave*(.0036*a.w);
      scatter+=a.w*(.11*exp2(-.13*r*r)+.034*exp2(-.008*r*r));
    }
  }
  if (optics.spellLens.w>0.) {
    let p=eyePoint(uv,depthAt(uv));
    var d=p-optics.spellLens.xyz;
    let pressure=optics.spellPressure;
    var delay=0.;
    var strength=1.;
    if (pressure>0.) {
      d=p*clamp(dot(p,optics.spellLens.xyz)/max(.0001,dot(p,p)),0.,1.)-optics.spellLens.xyz;
      let pos=(vec2f(dot(d,optics.blastEast.xyz),dot(d,optics.blastSouth))+32.5)/65.;
      let path=textureSampleLevel(blastMap,linear,vec2f(pos.x,(pos.y+optics.blastEast.w)/3.),0.).rg;
      delay=path.r*(255./8.);
      strength=path.g;
    }
    let edge=length(d)+delay-optics.spellLens.w;
    let wave=(1.-smoothstep(0.,1.25+pressure,abs(edge)))*clamp(edge*3.,-1.,1.);
    uv+=d.xy/max(1.,length(d))*(.003+.011*pressure)*wave*strength;
  }
  var c = max(vec3f(0.), textureSampleLevel(scene,linear,uv,0.).rgb);
  let small = textureSampleLevel(scene,linear,uv,1.32).rgb;
  // Narrow glints, latticework and roof tiles can move by a fraction
  // of a pixel per frame. Avoid amplifying peaks at those edges while
  // retaining the original sharpening on low-contrast texture.
  let detail = c - small;
  let contrast = fwidth(dot(c,vec3f(.25,.62,.13)));
  let peak = max(abs(detail.r),max(abs(detail.g),abs(detail.b)));
  let risk = smoothstep(.065,.32,contrast) * smoothstep(.04,.15,peak);
  c += clamp(detail,vec3f(-.13),vec3f(.13)) * (.255 * (1. - risk));
  c = visibility(uv,c);
  c+=scatter*vec3f(.27,.51,1.);
  let scale = log2(f32(textureDimensions(scene).y)/720.);
  let bloom = glow(uv,2.68+scale)*.143 + glow(uv,4.74+scale)*.096;
  // Scatter a little more window light onto nearby stone at night.
  let glowGain = mix(1.38, 1., smoothstep(.5, 1., optics.fillShadow.w));
  c = (max(vec3f(0.),c) + glowGain*bloom*(1.-min(c,vec3f(1.)))) * optics.directGain.w;
  let luma = dot(c,vec3f(.25,.62,.13));
  // Deepen the midtones without burying moonlit rock or tinting white glints.
  let mid = smoothstep(.03, .35, luma) * (1. - smoothstep(.65, 1., luma));
  c += mid * ((c - vec3f(luma)) * .14 + c * (.15 * (luma - .5)));
  let radius = uv - .5;
  c *= 1. + .105*smoothstep(.04,.47,luma) - .139*dot(radius,radius);
  c += vec3f(.004,.008,.013)*(1.-smoothstep(.0,.29,luma));
  c = max(c, vec3f(0.));
  let high = max(vec3f(0.),c-.79);
  return vec4f(min(c,vec3f(.79))+high/(1.+3.65*high),1.);
}
