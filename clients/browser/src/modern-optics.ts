import * as THREE from 'three';
import { Reflector } from 'three/addons/objects/Reflector.js';
import type { ModernEnvironment } from './modern-environment';
import { COAST_REFLECTION_LAYER } from './modern-world-objects';

const SEA_LEVEL = .1;
const fullscreenVertex = 'varying vec2 uvScreen; void main(){uvScreen=uv;gl_Position=vec4(position.xy,0.,1.);}';

/** Bloom in linear HDR. The regular screen material applies exposure afterward. */
export class ModernBloom {
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  private readonly bright = this.makeTarget();
  private readonly blur = this.makeTarget();
  private readonly output = this.makeTarget();
  private readonly extract = new THREE.ShaderMaterial({
    depthTest: false, depthWrite: false, toneMapped: false,
    uniforms: { source: { value: null }, pixel: { value: new THREE.Vector2() } },
    vertexShader: fullscreenVertex,
    fragmentShader: `uniform sampler2D source; uniform vec2 pixel; varying vec2 uvScreen;
      vec3 highlights(vec2 uv){
        vec3 hdr=texture2D(source,uv).rgb;
        float peak=max(max(hdr.r,hdr.g),hdr.b);
        return min(hdr,vec3(6.))*smoothstep(1.05,1.85,peak);
      }
      void main(){
        vec2 p=pixel;
        vec3 c=highlights(uvScreen)*.25;
        c+=.125*(highlights(uvScreen+vec2(p.x,0.))+highlights(uvScreen-vec2(p.x,0.))+
          highlights(uvScreen+vec2(0.,p.y))+highlights(uvScreen-vec2(0.,p.y)));
        c+=.0625*(highlights(uvScreen+p)+highlights(uvScreen-p)+
          highlights(uvScreen+vec2(p.x,-p.y))+highlights(uvScreen+vec2(-p.x,p.y)));
        gl_FragColor=vec4(c,1.);
      }`,
  });
  private readonly filter = new THREE.ShaderMaterial({
    depthTest: false, depthWrite: false, toneMapped: false,
    uniforms: { source: { value: null }, direction: { value: new THREE.Vector2() } },
    vertexShader: fullscreenVertex,
    fragmentShader: `uniform sampler2D source; uniform vec2 direction; varying vec2 uvScreen;
      void main(){
        vec3 c=texture2D(source,uvScreen).rgb*.227027;
        c+=.316216*(texture2D(source,uvScreen+direction*1.384615).rgb+texture2D(source,uvScreen-direction*1.384615).rgb);
        c+=.070270*(texture2D(source,uvScreen+direction*3.230769).rgb+texture2D(source,uvScreen-direction*3.230769).rgb);
        gl_FragColor=vec4(c,1.);
      }`,
  });
  private readonly quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.extract);
  readonly texture = this.output.texture;

  constructor() { this.quad.frustumCulled = false; this.scene.add(this.quad); }

  private makeTarget(): THREE.WebGLRenderTarget {
    return new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer: false });
  }

  resize(width: number, height: number): void {
    for (const target of [this.bright, this.blur, this.output])
      target.setSize(Math.max(1, Math.ceil(width / 4)), Math.max(1, Math.ceil(height / 4)));
    this.extract.uniforms.pixel!.value.set(1.35 / width, 1.35 / height);
  }

  render(renderer: THREE.WebGLRenderer, source: THREE.Texture): void {
    this.extract.uniforms.source!.value = source;
    this.quad.material = this.extract;
    renderer.setRenderTarget(this.bright);
    renderer.render(this.scene, this.camera);
    this.quad.material = this.filter;
    this.filter.uniforms.source!.value = this.bright.texture;
    this.filter.uniforms.direction!.value.set(1 / this.blur.width, 0);
    renderer.setRenderTarget(this.blur);
    renderer.render(this.scene, this.camera);
    this.filter.uniforms.source!.value = this.blur.texture;
    this.filter.uniforms.direction!.value.set(0, 1 / this.output.height);
    renderer.setRenderTarget(this.output);
    renderer.render(this.scene, this.camera);
  }
}

/** Render just the static coast into a small planar reflection. */
export class CoastReflection {
  private readonly mirror = new Reflector(new THREE.PlaneGeometry(1, 1), { multisample: 0, clipBias: .001 });
  private readonly drawGroup = new THREE.Group();
  private readonly scene = new THREE.Scene();
  private readonly proxies = new Map<THREE.Mesh, THREE.Mesh>();
  private readonly materials = new WeakMap<THREE.Material, THREE.Material>();
  private readonly layer = new THREE.Layers();
  private readonly ambient = new THREE.HemisphereLight(0xb9d4f5, 0x363b34, 1.65);
  private readonly moon = new THREE.DirectionalLight(0xb8d6ff, 2.5);
  private readonly worldToMirror = new THREE.Matrix4();
  private readonly ray = new THREE.Vector3();
  private readonly lastPosition = new THREE.Vector3();
  private readonly lastOrientation = new THREE.Quaternion();
  private lastDraw = -Infinity;
  private lastTerrain = -1;
  private lastProjection = '';
  private lastScene = '';
  readonly projection = new THREE.Matrix4();
  readonly texture = this.mirror.getRenderTarget().texture;
  passes = 0;

  constructor() {
    this.mirror.rotation.x = -Math.PI / 2;
    this.mirror.position.y = SEA_LEVEL;
    this.mirror.updateMatrixWorld();
    this.worldToMirror.copy(this.mirror.matrixWorld).invert();
    this.layer.set(COAST_REFLECTION_LAYER);
    this.scene.add(this.ambient, this.moon, this.moon.target);
  }

  private reflectMaterial(material: THREE.Material): THREE.Material {
    let proxy = this.materials.get(material);
    if (!proxy) {
      proxy = material.clone();
      proxy.onBeforeCompile = material.onBeforeCompile;
      proxy.customProgramCacheKey = material.customProgramCacheKey;
      this.materials.set(material, proxy);
    }
    return proxy;
  }

  private syncScene(source: THREE.Scene, environment: ModernEnvironment, eye: THREE.Vector3): void {
    source.updateMatrixWorld();
    const active = new Set<THREE.Mesh>();
    source.traverseVisible(object => {
      if (!(object instanceof THREE.Mesh) || !object.layers.test(this.layer)) return;
      active.add(object);
      let proxy = this.proxies.get(object);
      if (!proxy) {
        const material = Array.isArray(object.material)
          ? object.material.map(part => this.reflectMaterial(part))
          : this.reflectMaterial(object.material);
        proxy = new THREE.Mesh(object.geometry, material);
        proxy.matrixAutoUpdate = false;
        proxy.renderOrder = object.renderOrder;
        proxy.frustumCulled = object.frustumCulled;
        this.proxies.set(object, proxy);
        this.scene.add(proxy);
      }
      proxy.geometry = object.geometry;
      proxy.matrix.copy(object.matrixWorld);
      if (object === environment.sky) proxy.matrix.setPosition(eye.x, 2 * SEA_LEVEL - eye.y, eye.z);
      proxy.matrixWorldNeedsUpdate = true;
    });
    for (const [object, proxy] of this.proxies) if (!active.has(object)) {
      proxy.removeFromParent();
      this.proxies.delete(object);
    }
    this.scene.fog = source.fog;
    this.moon.position.copy(environment.moon.position);
    this.moon.target.position.copy(environment.moon.target.position);
  }

  private waterInView(camera: THREE.PerspectiveCamera, environment: ModernEnvironment): boolean {
    const eye = camera.position;
    if (eye.y <= SEA_LEVEL + .05) return false;
    for (const y of [-.97, -.79, -.54, -.25, .04, .34, .64, .94]) for (const x of [-.95, -.5, 0, .5, .95]) {
      const ray = this.ray.set(x, y, .5).unproject(camera).sub(eye).normalize();
      if (ray.y >= -.0001) continue;
      const distance = (SEA_LEVEL - eye.y) / ray.y;
      if (distance > camera.far || !environment.isWater(eye.x + distance * ray.x, eye.z + distance * ray.z)) continue;
      let blocked = false;
      for (const fraction of [.12, .26, .45, .65, .83]) {
        const step = distance * fraction;
        if (environment.height(eye.x + ray.x * step, eye.z + ray.z * step) > eye.y + ray.y * step + .1) {
          blocked = true;
          break;
        }
      }
      if (!blocked) return true;
    }
    return false;
  }

  update(renderer: THREE.WebGLRenderer, scene: THREE.Scene, camera: THREE.PerspectiveCamera,
    environment: ModernEnvironment, now: number, width: number, height: number, sceneIdentity: string): boolean {
    camera.updateMatrixWorld();
    if (!this.waterInView(camera, environment)) return false;
    const reflectedWidth = Math.max(1, Math.min(512, Math.round(width / 3)));
    const reflectedHeight = Math.max(1, Math.round(reflectedWidth * height / width));
    const projection = `${reflectedWidth}:${reflectedHeight}:${camera.fov}`;
    const changed = this.lastTerrain !== environment.revision || this.lastProjection !== projection || this.lastScene !== sceneIdentity;
    const moved = camera.position.distanceToSquared(this.lastPosition) > .1 ||
      1 - Math.abs(camera.quaternion.dot(this.lastOrientation)) > .000012;
    const elapsed = now - this.lastDraw;
    if (!changed && elapsed < (moved ? 32 : 650)) return true;
    const target = this.mirror.getRenderTarget();
    if (target.width !== reflectedWidth || target.height !== reflectedHeight) target.setSize(reflectedWidth, reflectedHeight);
    this.syncScene(scene, environment, camera.position);
    const shadowUpdate = renderer.shadowMap.needsUpdate;
    renderer.shadowMap.needsUpdate = false;
    const material = this.mirror.material as THREE.ShaderMaterial;
    try {
      this.mirror.onBeforeRender(renderer, this.scene, camera, this.mirror.geometry, material, this.drawGroup);
    } finally {
      renderer.shadowMap.needsUpdate = shadowUpdate;
    }
    this.projection.copy(material.uniforms.textureMatrix!.value).multiply(this.worldToMirror);
    this.lastDraw = now;
    this.lastPosition.copy(camera.position);
    this.lastOrientation.copy(camera.quaternion);
    this.lastTerrain = environment.revision;
    this.lastProjection = projection;
    this.lastScene = sceneIdentity;
    this.passes++;
    return true;
  }
}
