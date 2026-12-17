import * as THREE from 'three';
import type { Terrain } from './arena-wasm';
import { route } from './gates';

// The carpet is a woven diamond field with two narrow contrasting borders.
export function weaveCarpet() {
  const data = new Uint8Array(128 * 192 * 4);
  for (let y = 0; y < 192; y++)
    for (let x = 0; x < 128; x++) {
      const edge = Math.min(x, 127 - x, y, 191 - y);
      const d = Math.abs(x - 63.5) + Math.abs(((y + 32) % 64) - 31.5);
      const ring = (Math.abs(x - 63.5) + Math.abs(y - 95.5) * 0.73) % 24;
      const trim = edge === 2 || edge === 10 || edge === 13;
      const c = trim
        ? 0xf4cb82
        : edge < 10
          ? (x + y) % 8 < 3
            ? 0xb68049
            : 0x122a3d
          : d % 16 < 1.4 || ring < 2
            ? 0xdaac60
            : ring < 5
              ? 0x214354
              : 0x8b2924;
      const i = (y * 128 + x) * 4;
      for (let k = 0; k < 3; k++) data[i + k] = ((c >> (16 - k * 8)) & 255) * (1 - 0.09 * ((x ^ y) & 1));
      data[i + 3] = 255;
    }
  const tex = new THREE.DataTexture(data, 128, 192);
  tex.magFilter = THREE.LinearFilter;
  tex.minFilter = THREE.LinearMipmapLinearFilter;
  tex.generateMipmaps = true;
  tex.needsUpdate = true;
  return tex;
}

const grain = `
  float grit(vec2 p) {
    vec3 p3=fract(vec3(p.xyx)*vec3(.1031,.11369,.13787));
    p3+=dot(p3,p3.yzx+19.19);
    return fract((p3.x+p3.y)*p3.z);
  }
  float noise2(vec2 p) {
    vec2 i=floor(p),a=fract(p);a=a*a*(3.-2.*a);
    return mix(mix(grit(i),grit(i+vec2(1,0)),a.x),
               mix(grit(i+vec2(0,1)),grit(i+1.),a.x),a.y);
  }
`;

// Height-field occlusion is evaluated once, with the same toroidal neighbours
// as the simulation. The shader only samples this lookup and a few octaves.
function occlusion(terrain: Terrain) {
  const pixels = new Uint8Array(256 * 256);
  for (let y = 0; y < 256; y++)
    for (let x = 0; x < 256; x++) {
      const h = terrain.heights[x + y * 256]!;
      let shade = 0;
      for (let d = 1; d <= 32; d += d < 8 ? 1 : 3) {
        const other = terrain.heights[((y - Math.round(0.48 * d)) & 255) * 256 + ((x + d) & 255)]!;
        shade = Math.max(shade, (other - h) / d);
      }
      pixels[y * 256 + x] = 255 - Math.min(140, Math.max(0, (shade - 0.36) * 180));
    }
  const tex = new THREE.DataTexture(pixels, 256, 256, THREE.RedFormat);
  tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
  tex.magFilter = tex.minFilter = THREE.LinearFilter;
  tex.needsUpdate = true;
  return tex;
}

export function islands(
  scene: THREE.Scene,
  sky: THREE.Group,
  terrain: Terrain,
  id: number,
  time: { value: number },
) {
  const theme = route(id),
    night = theme.biome === 1,
    fire = theme.biome >= 2;
  const haze = new THREE.Color(theme.mist);
  scene.fog = new THREE.Fog(haze, 50, 115);
  scene.background = haze;
  const sun = new THREE.Vector3(1, night ? 0.39 : 0.24, -0.48).normalize();
  const uniforms = {
    time,
    haze: { value: haze },
    zenith: { value: new THREE.Color(theme.sky) },
    sun: { value: sun },
    sea: { value: new THREE.Color(theme.sea) },
    rock: { value: new THREE.Color(theme.stone) },
    sand: { value: new THREE.Color(theme.earth) },
    occlusion: { value: occlusion(terrain) },
  };
  if (theme.biome !== 3) {
    const skyMat = new THREE.ShaderMaterial({
      side: THREE.BackSide,
      depthWrite: false,
      uniforms,
      vertexShader: `varying vec3 direction;void main(){direction=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
      fragmentShader: `varying vec3 direction; uniform vec3 haze,zenith,sun;uniform float time;
      ${grain}
      void main(){
        vec3 d=normalize(direction);
        float h=max(d.y,0.);
        float l=max(0.,dot(d,sun));
        vec3 col=mix(haze,zenith,pow(smoothstep(.0,.65,h),.48));
        vec2 q=d.xz/(.12+h)*1.2+vec2(time*.008,0.);
        float wisps=noise2(q)*.55+noise2(q*3.1)*.27+noise2(q*7.7)*.18;
        vec3 light=vec3(${night ? '0.78,0.91,1.' : '1.,.74,.4'});
        float cloud=smoothstep(.5,.86,wisps)*smoothstep(.02,.16,h);
        col=mix(col,light*.83+haze*.3,cloud*${night ? '.13' : '.82'});
        col+=light*(pow(l,9.)*.19+pow(l,128.)*.54+smoothstep(.9987,.99886,l)*2.)*smoothstep(.01,.08,h);
        gl_FragColor=vec4(col,1.);
        #include <colorspace_fragment>
      }`,
    });
    const dome = new THREE.Mesh(new THREE.SphereGeometry(160, 48, 24), skyMat);
    dome.renderOrder = -2;
    sky.add(dome);
  }
  return new THREE.ShaderMaterial({
    uniforms,
    vertexShader: `varying vec3 at,n;
      void main(){at=(modelMatrix*vec4(position,1.)).xyz;n=normal;
        gl_Position=projectionMatrix*viewMatrix*vec4(at,1.);}`,
    fragmentShader: `varying vec3 at,n;uniform vec3 haze,sand,rock,sea,zenith,sun;
      uniform float time;uniform sampler2D occlusion;
      ${grain}
      void main(){
        vec3 eye=normalize(cameraPosition-at);
        float dist=distance(at,cameraPosition);
        vec2 uv=mod(at.xz,256.);
        vec3 normal=normalize(n);
        float shade=texture2D(occlusion,(uv+.5)/256.).r;
        float chips=noise2(uv*1.6)+noise2(uv*8.)*.5;
        float stripe=sin(at.y*6.+chips*1.7+noise2(uv*.33)*2.);
        float steep=smoothstep(.12,.69,1.-normal.y+chips*.09);
        vec3 dry=mix(sand,rock,steep);
        dry*=.78+chips*.22+stripe*.08*steep;
        ${id === 1 ? 'dry=mix(dry,vec3(.13,.22,.08),smoothstep(.39,.75,noise2(uv*.25))*smoothstep(5.,9.,at.y)*normal.y);' : ''}
        float lambert=max(dot(normal,normalize(sun+vec3(0,.35,0))),0.);
        vec3 col=dry*(vec3(.36,.4,.48)*mix(.55,1.,shade)+lambert*shade*vec3(1.,.88,.73));
        #ifdef CEILING
          float mantle=noise2(uv*.33)+noise2(uv*1.7)*.42+chips*.21;
          col=rock*(.37+mantle*.65)+vec3(.48,.092,.009)*smoothstep(1.15,1.51,mantle);
        #else
          if(at.y<4.28) {
            float ripple=noise2(uv*1.55+vec2(.22,.13)*time);
            float wave=noise2(uv*.65-vec2(.1,.18)*time);
            float shore=smoothstep(4.01,4.28,at.y);
            ${
              fire
                ? `
            float crust=smoothstep(.46,.82,ripple*.48+wave*.63);
            vec3 liquid=mix(vec3(2.2,.52,.014),vec3(.29,.015,.003),crust);
            liquid+=vec3(1.,.56,.045)*smoothstep(.81,1.,wave);
            `
                : `
            vec3 wn=normalize(vec3((ripple-.5)*.24,1.,(wave-.5)*.23));
            float fresnel=pow(1.-max(0.,dot(wn,eye)),4.);
            float shine=pow(max(dot(reflect(-sun,wn),eye),0.),175.);
            vec3 liquid=mix(sea*(.64+wave*.45+ripple*.28),haze,.67*fresnel)+vec3(1.,.88,.65)*shine;
            liquid+=vec3(.43,.48,.39)*smoothstep(.08,.19,at.y-4.+ripple*.12);
            `
            }
            col=mix(liquid,col,shore);
          }
          ${fire ? 'col+=vec3(.32,.046,.003)*exp(-max(0.,at.y-4.)*.6);' : ''}
        #endif
        col=mix(col,haze,smoothstep(22.,112.,dist)*.99);
        gl_FragColor=vec4(col,1.);
        #include <colorspace_fragment>
      }`,
  });
}

// One trunk and a cluster of spreading branches per coastal tree. Keep rocks
// and trees local to each chunk so their wraps and frustum culling agree.
export function scatter(chunk: THREE.Mesh, terrain: Terrain, id: number, x: number, y: number) {
  let seed = (x * 171 + y * 917 + id * 37 + 1) >>> 0;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const count = 27;
  const rocks = new THREE.InstancedMesh(stone, material, count);
  const crowns = new THREE.InstancedMesh(foliage, material, count * 4);
  const trunks = new THREE.InstancedMesh(wood, material, count);
  const obj = new THREE.Object3D();
  rocks.count = crowns.count = trunks.count = 0;
  const place = (
    pool: THREE.InstancedMesh,
    x: number,
    y: number,
    z: number,
    w: number,
    h: number,
    color: number,
  ) => {
    obj.position.set(x, y, z);
    obj.scale.set(w, h, w * (0.7 + next() * 0.6));
    obj.rotation.set(next() * 0.18, next() * 6, next() * 0.12);
    obj.updateMatrix();
    pool.setMatrixAt(pool.count, obj.matrix);
    pool.setColorAt(pool.count++, new THREE.Color(color).multiplyScalar(0.61 + next() * 0.41));
  };
  for (let i = 0; i < count; i++) {
    const u = Math.floor(next() * 32),
      v = Math.floor(next() * 32),
      idx = (v + y) * 256 + x + u;
    const h = terrain.heights[idx]!;
    const slope =
      Math.abs(h - terrain.heights[(idx + 1) % 65536]!) +
      Math.abs(h - terrain.heights[(idx + 256) % 65536]!);
    if (h < 4.6 || slope > 1.55 || (Math.abs(h - 7) < 0.25 && next() > 0.08)) continue;
    const w = 0.28 + next() ** 2 * 1.3;
    const tree = id <= 3 && h < 14 && next() < (id === 1 ? 0.67 : 0.27);
    // Bake contact and afternoon shadows into the same wraparound light map.
    // All chunks are populated before the texture's first upload.
    const mask = (chunk.material as THREE.ShaderMaterial).uniforms.occlusion!.value.image.data;
    const length = tree ? w * 3 + 1 : w * (id >= 4 ? 2.6 : 1.2);
    const radius = tree ? w + 0.48 : w + 0.21;
    for (let dy = -3; dy <= 7; dy++)
      for (let dx = -10; dx <= 3; dx++) {
        const t = Math.max(0, Math.min(length, (-dx + 0.48 * dy) / 1.23));
        const d = Math.hypot(dx + t, dy - 0.48 * t) / radius;
        const factor = Math.min(1, d * d * 0.62 + 0.38 + t * 0.035);
        const hit = ((v + y + dy) & 255) * 256 + ((u + x + dx) & 255);
        mask[hit] = Math.min(mask[hit], 255 * factor);
      }
    if (tree) {
      const t = w * 1.9 + 0.8;
      place(trunks, u - 16, h + t * 0.4, v - 16, 0.105 * t, t, 0x69462c);
      for (let j = 0; j < 4; j++) {
        place(
          crowns,
          u - 16 + (next() - 0.5) * t * 0.81,
          h + t * (0.84 + next() * 0.17),
          v - 16 + (next() - 0.5) * t * 0.81,
          t * (0.37 + 0.26 * next()),
          t * 0.22,
          id === 3 ? 0x31565f : 0x647534,
        );
      }
    } else place(rocks, u - 16, h - 0.16, v - 16, w, w * (id >= 4 ? 2.45 : 0.74), route(id).stone);
  }
  for (const mesh of [rocks, crowns, trunks]) if (mesh.count) chunk.add(mesh);
}
const stone = new THREE.DodecahedronGeometry(1);
const foliage = new THREE.IcosahedronGeometry(1, 1);
const material = new THREE.MeshStandardMaterial({ roughness: 0.92, flatShading: true });
const wood = new THREE.CylinderGeometry(0.54, 1, 1, 6);

export function sunGate() {
  const group = new THREE.Group();
  const gilt = new THREE.MeshBasicMaterial({ color: 0xffb738 });
  const ring = new THREE.Mesh(new THREE.TorusGeometry(5.6, 0.15, 8, 72), gilt);
  group.add(ring);
  const thin = new THREE.Mesh(new THREE.TorusGeometry(6, 0.04, 6, 72), gilt);
  group.add(thin);
  const gem = new THREE.OctahedronGeometry(0.46);
  for (let i = 0; i < 12; i++) {
    const at = (i * Math.PI) / 6,
      crystal = new THREE.Mesh(gem, gilt);
    crystal.position.set(Math.cos(at) * 6.1, Math.sin(at) * 6.1, 0);
    group.add(crystal);
  }
  const veil = new THREE.Mesh(
    new THREE.CircleGeometry(5.5, 64),
    new THREE.MeshBasicMaterial({
      color: 0xe6a934,
      transparent: true,
      opacity: 0.085,
      depthWrite: false,
      side: THREE.DoubleSide,
      blending: THREE.AdditiveBlending,
    }),
  );
  group.add(veil);
  return group;
}
