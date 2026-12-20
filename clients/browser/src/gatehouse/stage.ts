import * as THREE from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import { makeSurface, marbleHash, torchSites } from './recipe';
import { loadWorkshopArt } from './workshop-art';

const noiseGLSL = `
  float hash21(vec2 p){vec3 a=fract(vec3(p.xyx)*.1031);a+=dot(a,a.yzx+33.33);return fract((a.x+a.y)*a.z);}
  float noise2(vec2 p){vec2 f=fract(p),i=floor(p);f=f*f*(3.-2.*f);
    return mix(mix(hash21(i),hash21(i+vec2(1,0)),f.x),mix(hash21(i+vec2(0,1)),hash21(i+1.),f.x),f.y);}
`;
const tone = '#include <tonemapping_fragment>\n#include <colorspace_fragment>';
const smooth = THREE.MathUtils.smoothstep;

function ground(x: number, z: number): number {
  const near = Math.hypot(x / 14.2, z / 20);
  const shelf = 1 - smooth(near, .78, 2.1);
  const ripples = Math.sin(x * .31 + z * .11) * Math.cos(z * .44) * .55 + Math.sin(z * .87 - x * .40) * .15;
  return -4.2 * (1 - shelf) + ripples * smooth(near, .57, .98);
}

const terrainSpan = 106;

function terrainFloor(segments: number, x: number, z: number): number {
  // Sample the same triangle used to draw the ground so shallow objects stay attached.
  const step = terrainSpan / segments;
  const gx = (x + terrainSpan / 2) / step, gz = (z + terrainSpan / 2) / step;
  const i = Math.floor(gx), j = Math.floor(gz);
  const u = gx - i, v = gz - j;
  const originX = i * step - terrainSpan / 2, originZ = j * step - terrainSpan / 2;
  const east = ground(originX + step, originZ), south = ground(originX, originZ + step);
  if (u + v <= 1) return ground(originX, originZ) * (1 - u - v) + east * u + south * v;
  return ground(originX + step, originZ + step) * (u + v - 1) + east * (1 - v) + south * (1 - u);
}

function makeTerrain(segments: number): THREE.Mesh<THREE.PlaneGeometry, THREE.MeshStandardMaterial> {
  const geometry = new THREE.PlaneGeometry(terrainSpan, terrainSpan, segments, segments).rotateX(-Math.PI / 2);
  const positions = geometry.getAttribute('position');
  const colors = new Float32Array(positions.count * 3);
  const soil = new THREE.Color(0x5c5343), bank = new THREE.Color(0x505845);
  const shade = new THREE.Color();
  for (let i = 0; i < positions.count; i++) {
    const x = positions.getX(i), z = positions.getZ(i), y = ground(x, z);
    positions.setY(i, y);
    shade.copy(soil).lerp(bank, smooth(y, -3, 0)).multiplyScalar(.85 + .25 * marbleHash(i, 9, 12));
    shade.toArray(colors, i * 3);
  }
  geometry.computeVertexNormals();
  geometry.setAttribute('color', new THREE.BufferAttribute(colors, 3));
  const material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: .98 });
  material.userData.terrain = true;
  material.onBeforeCompile = shader => {
    shader.vertexShader = 'varying vec2 soilPoint;\n' + shader.vertexShader.replace('#include <begin_vertex>', '#include <begin_vertex>\nsoilPoint=position.xz;');
    shader.fragmentShader = 'varying vec2 soilPoint;\n' + noiseGLSL + shader.fragmentShader.replace('#include <map_fragment>',
      'diffuseColor.rgb*=.63+.22*noise2(soilPoint*22.)+.20*noise2(soilPoint*4.)+.21*noise2(soilPoint*.35);');
  };
  const mesh = new THREE.Mesh(geometry, material);
  mesh.receiveShadow = true;
  return mesh;
}

const shadeSize = 192, shadeDetail = 6;

function contactShadows(art: THREE.Group): Uint8Array {
  const texture = new Uint8Array(shadeSize * shadeSize);
  const sizeByName: Record<string, number> = { tree: 1.6, rock: 1.12, goat: .68, jar: .60, shrub: .66 };
  for (const model of art.children) {
    const radius = (sizeByName[model.name] ?? .40) * model.scale.x * shadeDetail;
    const x = (model.position.x + model.scale.x * .24) * shadeDetail + shadeSize * .5;
    const z = (model.position.z - model.scale.x * .14) * shadeDetail + shadeSize * .5;
    for (let row = Math.max(0, Math.floor(z - radius)); row < Math.min(shadeSize, z + radius); row++) {
      for (let col = Math.max(0, Math.floor(x - radius)); col < Math.min(shadeSize, x + radius); col++) {
        const level = Math.max(0, 1 - ((col - x) ** 2 + (row - z) ** 2) / radius ** 2);
        const pixel = row * shadeSize + col;
        texture[pixel] = Math.max(texture[pixel]!, Math.round(112 * level * level));
      }
    }
  }
  return texture;
}

function makeSky(): THREE.Mesh {
  return new THREE.Mesh(new THREE.SphereGeometry(217, 36, 20), new THREE.ShaderMaterial({
    side: THREE.BackSide, depthWrite: false,
    vertexShader: `varying vec3 skyDirection;
      void main(){skyDirection=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
    fragmentShader: `varying vec3 skyDirection;
      ${noiseGLSL}
      void main(){
        vec3 d=normalize(skyDirection);float y=max(0.,d.y);
        vec3 color=mix(vec3(.105,.079,.114),vec3(.012,.023,.055),smoothstep(0.,.62,y));
        float sunset=pow(max(0.,dot(normalize(vec3(d.x,0.,d.z)),normalize(vec3(-.73,0.,-.55)))),4.);
        color+=vec3(.29,.103,.040)*exp(-y*10.)*sunset;
        vec2 p=d.xz/(y+.23)*2.3;
        float cloud=.56*noise2(p)+.27*noise2(p*2.2+7.2)+.12*noise2(p*4.4)+.05*noise2(p*9.3);
        float cloudCoverage=smoothstep(.51,.71,cloud)*smoothstep(-.04,.12,d.y);
        vec3 moonDir=normalize(vec3(.47,.24,-.86));
        float moon=dot(d,moonDir);
        color+=vec3(.37,.47,.75)*pow(max(0.,moon),115.)*.25;
        color+=vec3(.77,.84,1.)*smoothstep(.99958,.99970,moon)*1.9*(1.-cloudCoverage*.82);
        color=mix(color,color*.39+vec3(.013,.016,.032),cloudCoverage*.92);
        vec2 starCells=d.xz/max(.08,d.y)*91.;vec2 star=fract(starCells)-.5;
        color+=vec3(.36,.42,.6)*(1.-smoothstep(.01,.12,length(star)))*step(.991,hash21(floor(starCells)))*
          smoothstep(.21,.53,d.y)*(1.-cloudCoverage);
        gl_FragColor=vec4(color,1.);
        ${tone}
      }`,
  }));
}

function makeWater(): THREE.Mesh {
  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(305, 305).rotateX(-Math.PI / 2), new THREE.ShaderMaterial({
    uniforms: { time: { value: 0 } },
    vertexShader: `varying vec3 world;
      void main(){world=(modelMatrix*vec4(position,1.)).xyz;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
    fragmentShader: `varying vec3 world;uniform float time;
      void main(){
        vec3 v=normalize(cameraPosition-world);
        vec2 p=world.xz;
        float phase=dot(p,vec2(.39,.7))-time*.9;
        float small=sin(phase*.8+sin(p.x*.29-time*.35)*2.)+sin(dot(p,vec2(-.54,.9))+time*.5)*.55;
        small*=1.-smoothstep(20.,135.,distance(cameraPosition,world));
        vec3 n=normalize(vec3(small*.040,1.,sin(phase)*.055));
        float fresnel=pow(1.-clamp(dot(n,v),0.,1.),4.);
        float glint=pow(max(dot(reflect(-normalize(vec3(-.68,.28,-.54)),n),v),0.),35.);
        vec3 tint=mix(vec3(.015,.035,.045),vec3(.092,.078,.127),fresnel);
        tint+=vec3(.17,.078,.034)*glint*.7;
        gl_FragColor=vec4(tint,1.);
        ${tone}
      }`,
  }));
  mesh.position.y = -2.8;
  return mesh;
}

function makeRidges(): THREE.Group {
  const group = new THREE.Group();
  for (const [band, radius, color] of [[0, 77, 0x353950], [1, 117, 0x4d4659], [2, 165, 0x645568]] as const) {
    const vertices: number[] = [], indices: number[] = [];
    const count = 200;
    for (let i = 0; i <= count; i++) {
      const angle = 2 * Math.PI * i / count;
      const ridge = 2 + 5.1 * Math.sin(angle * 5 + band) + 2.6 * Math.sin(angle * 11 + band * .7) +
        1.4 * Math.cos(angle * 25 + band) + .8 * Math.sin(angle * 43);
      const peak = Math.max(.5, ridge + 4.7 + band * 3.1);
      const x = Math.cos(angle) * radius, z = Math.sin(angle) * radius;
      vertices.push(x, -4, z, x, peak, z);
      if (i < count) indices.push(i * 2, i * 2 + 1, i * 2 + 3, i * 2, i * 2 + 3, i * 2 + 2);
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(vertices, 3));
    g.setIndex(indices);
    group.add(new THREE.Mesh(g, new THREE.MeshBasicMaterial({ color, side: THREE.DoubleSide, fog: false })));
  }
  return group;
}

function makeRoad(floorAt: (x: number, z: number) => number): THREE.Group {
  const group = new THREE.Group();
  const paving = new THREE.PlaneGeometry(4.9, 31, 6, 72).rotateX(-Math.PI / 2);
  const pavingPoints = paving.getAttribute('position');
  for (let i = 0; i < pavingPoints.count; i++) pavingPoints.setY(i, floorAt(pavingPoints.getX(i), pavingPoints.getZ(i)) + .064);
  paving.computeVertexNormals();
  const road = new THREE.Mesh(paving, makeSurface(0x605b50, 'trim'));
  road.receiveShadow = true;
  group.add(road);
  const rails = new THREE.InstancedMesh(new THREE.BoxGeometry(.24, .30, .70), new THREE.MeshStandardMaterial({ color: 0x625b51, roughness: .92 }), 72);
  const position = new THREE.Matrix4(), tint = new THREE.Color();
  let i = 0;
  for (const s of [-1, 1]) for (let n = 0; n < 36; n++) {
    const z = 3.5 + (n % 18) * .70, direction = n < 18 ? 1 : -1;
    const floor = floorAt(s * 2.44, z * direction);
    rails.setMatrixAt(i, position.makeTranslation(s * 2.44, floor + .11, z * direction));
    rails.setColorAt(i++, tint.setScalar(.76 + .24 * marbleHash(s, n, 5)));
  }
  rails.castShadow = rails.receiveShadow = true;
  group.add(rails);
  return group;
}

function makeRocks(cpu: boolean): THREE.InstancedMesh {
  const total = cpu ? 85 : 155;
  const rock = new THREE.IcosahedronGeometry(1, cpu ? 0 : 1);
  const positions = rock.getAttribute('position');
  for (let i = 0; i < positions.count; i++) {
    const x = positions.getX(i), y = positions.getY(i), z = positions.getZ(i);
    const scale = .79 + marbleHash(Math.round(x * 100), Math.round(y * 100), Math.round(z * 100)) * .31;
    positions.setXYZ(i, x * scale, y * scale, z * scale);
  }
  rock.computeVertexNormals();
  const stones = new THREE.InstancedMesh(rock, new THREE.MeshStandardMaterial({ roughness: .94 }), total);
  const object = new THREE.Object3D(), tint = new THREE.Color();
  let count = 0;
  for (let i = 0; i < 420 && count < total; i++) {
    const x = (marbleHash(i, 19, 4) - .5) * 72, z = (marbleHash(i, 3, 8) - .5) * 70;
    if (Math.abs(x) < 2.75 || (Math.abs(x) < 9 && Math.abs(z) < 4)) continue;
    const floor = ground(x, z);
    if (floor < -3.25) continue;
    const scale = .10 + Math.pow(marbleHash(i, 8, 2), 3) * 1.64;
    object.position.set(x, floor - scale * .04, z);
    object.rotation.set(i * .91, i * 1.618, i * 1.23);
    object.scale.set(scale * 1.15, scale * .58, scale * .85);
    object.updateMatrix();
    stones.setMatrixAt(count, object.matrix);
    stones.setColorAt(count++, tint.setHex(i % 3 === 0 ? 0x706357 : 0x554f4f).multiplyScalar(.7 + .5 * marbleHash(i, 18, 0)));
  }
  stones.count = count;
  stones.castShadow = stones.receiveShadow = true;
  return stones;
}

function haloTexture(): THREE.DataTexture {
  const size = 32, data = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
    const distance = Math.hypot((x + .5) / size - .5, (y + .5) / size - .5) * 2;
    const alpha = Math.max(0, Math.exp(-5.5 * distance * distance) - .007);
    const i = 4 * (y * size + x);
    data.set([255, 255, 255, Math.round(alpha * 255)], i);
  }
  const texture = new THREE.DataTexture(data, size, size);
  texture.magFilter = texture.minFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

export class DuskStage {
  private readonly sky = makeSky();
  private readonly water = makeWater();
  private readonly torchLights: THREE.PointLight[] = [];
  private readonly flames: THREE.Mesh<THREE.PlaneGeometry, THREE.ShaderMaterial>[] = [];
  private readonly glows: THREE.Sprite[] = [];
  readonly flash = new THREE.PointLight(0xffbc72, 0, 13, 2);

  assetCount = 0;
  readonly artwork: Promise<void>;

  constructor(readonly scene: THREE.Scene, cpu: boolean) {
    scene.fog = new THREE.FogExp2(0x575365, .012);
    const segments = cpu ? 47 : 122;
    const terrain = makeTerrain(segments);
    const floorAt = (x: number, z: number) => terrainFloor(segments, x, z);
    this.artwork = loadWorkshopArt(floorAt).then(art => {
      if (!art) return;
      this.assetCount = art.children.length;
      if (cpu) terrain.material.userData.contactShadows = { pixels: contactShadows(art), size: shadeSize, detail: shadeDetail };
      scene.add(art);
    });
    this.sky.renderOrder = -100;
    this.sky.frustumCulled = false;
    scene.add(this.sky, this.water, terrain, makeRidges(), makeRocks(cpu), makeRoad(floorAt));
    scene.add(new THREE.HemisphereLight(0x9baed6, 0x584333, 1.28));
    const key = new THREE.DirectionalLight(0xc5d4fa, 1.37);
    key.position.set(-12, 18, 12);
    key.castShadow = true;
    key.shadow.mapSize.set(1536, 1536);
    const camera = key.shadow.camera;
    camera.left = camera.bottom = -18;
    camera.right = camera.top = 18;
    camera.near = 1;
    camera.far = 65;
    key.shadow.normalBias = .052;
    key.shadow.bias = -.00012;
    const rim = new THREE.DirectionalLight(0xff9a69, 1.13);
    rim.position.set(-14, 8, -16);
    scene.add(key, rim, this.flash);
    const glowMap = haloTexture();
    const flameGeometry = new THREE.PlaneGeometry(.72, 1.34);
    const iron = new THREE.MeshStandardMaterial({ color: 0x3c312e, metalness: .48, roughness: .57 });
    const bracket = new THREE.CylinderGeometry(.074, .106, 1.95, 7).translate(0, -1.10, 0);
    const foot = new THREE.CylinderGeometry(.18, .26, .16, 8).translate(0, -2.02, 0);
    const collar = new THREE.CylinderGeometry(.118, .118, .12, 8).translate(0, -.47, 0);
    const cage = new THREE.CylinderGeometry(.21, .085, .28, 9, 1, true).translate(0, -.145, 0);
    const lip = new THREE.TorusGeometry(.212, .023, 5, 12).rotateX(Math.PI / 2);
    const holder = mergeGeometries([bracket, foot, collar, cage, lip]);
    bracket.dispose(); foot.dispose(); collar.dispose(); cage.dispose(); lip.dispose();
    for (const [i, site] of torchSites.entries()) {
      const [x, y, z] = site;
      const fixture = new THREE.Mesh(holder, iron);
      fixture.position.fromArray(site);
      fixture.castShadow = true;
      const flame = new THREE.Mesh(flameGeometry, new THREE.ShaderMaterial({
        uniforms: { time: { value: 0 }, seed: { value: i * 5.31 } },
        transparent: true, depthWrite: false, side: THREE.DoubleSide,
        vertexShader: `varying vec2 uvFlame;
          void main(){uvFlame=uv;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`,
        fragmentShader: `varying vec2 uvFlame;uniform float time,seed;
          ${noiseGLSL}
          void main(){
            vec2 p=uvFlame;float height=clamp(p.y,0.,1.);
            float bend=sin(time*4.6+height*6.+seed)*height*.15+height*.14;
            float n=noise2(vec2(p.x*4.+seed,p.y*5.4-time*3.));
            float center=p.x-.5-bend;
            float w=(.32+.095*sin(time*9.4+seed))*(1.-height)*sqrt(height+.25);
            float flame=(1.-smoothstep(w*.5,w+.06,abs(center)+n*.07))*smoothstep(0.,.10,height);
            flame*=1.-smoothstep(.65+n*.22,.98,height);
            vec3 color=mix(vec3(4.9,2.1,.54),vec3(2.9,.41,.04),smoothstep(.08,.90,height+abs(center)*.65));
            gl_FragColor=vec4(color,flame);
            ${tone}
          }`,
      }));
      flame.position.set(x, y + .51, z);
      flame.renderOrder = 5;
      const glow = new THREE.Sprite(new THREE.SpriteMaterial({
        map: glowMap, color: 0xff953e, blending: THREE.AdditiveBlending, depthWrite: false,
        transparent: true, opacity: .28,
      }));
      glow.scale.set(3.1, 3.0, 1);
      glow.position.set(x, y + .43, z);
      glow.renderOrder = 4;
      const light = new THREE.PointLight(0xffa354, 35, 8.2, 2);
      light.position.set(x, y + .3, z + Math.sign(z) * .40);
      this.torchLights.push(light);
      this.glows.push(glow);
      this.flames.push(flame);
      scene.add(light, glow, fixture, flame);
    }
  }

  update(camera: THREE.Camera, t: number): void {
    this.sky.position.copy(camera.position);
    const material = this.water.material as THREE.ShaderMaterial;
    material.uniforms.time!.value = t;
    for (const [i, flame] of this.flames.entries()) {
      const flicker = Math.sin(t * 6.1 + i * 4.1) + .3 * Math.sin(t * 10.3 - i * 7);
      flame.quaternion.copy(camera.quaternion);
      flame.material.uniforms.time!.value = t;
      this.glows[i]!.material.opacity = .22 + flicker * .031;
      this.torchLights[i]!.intensity = 38 + flicker * 5;
    }
  }
}
