import * as THREE from 'three';
import { TemporalResolve } from './temporal-resolve';

const vertexShader = `
  precision highp float;
  attribute vec3 position;
  attribute vec2 uv;
  varying vec2 tc;
  void main() {
    tc = uv;
    gl_Position = vec4(position.xy, 0., 1.);
  }`;

function screenPass(uniforms: Record<string, THREE.IUniform>, fragmentShader: string) {
  return new THREE.RawShaderMaterial({
    uniforms, vertexShader, fragmentShader, depthTest: false, depthWrite: false,
  });
}

/** Render the world at a bounded pixel cost and composite the original HUD at display resolution. */
export class VoxelDisplay {
  private readonly target = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: true, stencilBuffer: false });
  private readonly glow = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: false });
  private readonly scratch = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: false });
  private readonly texel = new THREE.Vector2();
  private readonly blurStep = new THREE.Vector2();
  private readonly bounds = new THREE.Vector4(0, 0, 1, 1);
  private readonly screen = new THREE.Scene();
  private readonly camera = new THREE.Camera();
  private readonly extract = screenPass({ world: { value: this.target.texture }, offset: { value: this.texel } }, `
    precision highp float;
    uniform sampler2D world;
    uniform vec2 offset;
    varying vec2 tc;
    vec3 bright(vec2 uv) {
      vec3 c = texture2D(world, uv).rgb;
      float luminance = dot(c, vec3(.299, .587, .114));
      return c * smoothstep(.32, .68, luminance);
    }
    void main() {
      vec3 sum = bright(tc + offset) + bright(tc - offset)
               + bright(tc + vec2(offset.x, -offset.y)) + bright(tc + vec2(-offset.x, offset.y));
      gl_FragColor = vec4(sum * .25, 1.);
    }`);
  private readonly blur = screenPass({ image: { value: this.glow.texture }, axis: { value: this.blurStep } }, `
    precision highp float;
    uniform sampler2D image;
    uniform vec2 axis;
    varying vec2 tc;
    void main() {
      // Paired bilinear samples implement a separable nine-tap Gaussian.
      vec3 sum = .227027 * texture2D(image, tc).rgb;
      sum += .316216 * (texture2D(image, tc + 1.384615 * axis).rgb + texture2D(image, tc - 1.384615 * axis).rgb);
      sum += .070270 * (texture2D(image, tc + 3.230769 * axis).rgb + texture2D(image, tc - 3.230769 * axis).rgb);
      gl_FragColor = vec4(sum, 1.);
    }`);
  private readonly finish = screenPass({
    world: { value: this.target.texture }, glow: { value: this.glow.texture }, bloom:{value:1}, viewport: { value: this.bounds },
    pixel: {value: new THREE.Vector2()}, fxaa:{value:0}, hdr:{value:0}, grade:{value:0}, grain:{value:0}, frame:{value:0},
  }, `
    precision highp float;
    uniform sampler2D world, glow;
    varying vec2 tc;
    uniform vec4 viewport;
    uniform vec2 pixel;
    uniform float fxaa,hdr,grade,grain,frame,bloom;
    float luma(vec3 c){return dot(c,vec3(.299,.587,.114));}
    vec3 sampleWorld(vec2 uv){return texture2D(world,clamp(uv,viewport.xy+.5*pixel,viewport.zw-.5*pixel)).rgb;}
    vec3 softenEdge(vec3 original){
      float nw=luma(sampleWorld(tc+pixel*vec2(-1.,1.))), ne=luma(sampleWorld(tc+pixel));
      float sw=luma(sampleWorld(tc-pixel)), se=luma(sampleWorld(tc+pixel*vec2(1.,-1.)));
      float lower=min(luma(original),min(min(nw,sw),min(ne,se))), upper=max(luma(original),max(max(nw,sw),max(ne,se)));
      if(upper-lower<max(.018,upper*.11))return original;
      vec2 dir=vec2(sw+se-nw-ne,nw+sw-ne-se);
      dir=clamp(dir/(min(abs(dir.x),abs(dir.y))+max(.012,(nw+ne+sw+se)*.03125)),vec2(-6.),vec2(6.))*pixel;
      vec3 a=.5*(sampleWorld(tc-dir/6.)+sampleWorld(tc+dir/6.));
      vec3 b=a*.5+.25*(sampleWorld(tc-dir*.5)+sampleWorld(tc+dir*.5));
      return luma(b)<lower || luma(b)>upper ? a:b;
    }
    void main() {
      vec3 c = texture2D(world, tc).rgb;
      if (all(greaterThanEqual(tc, viewport.xy)) && all(lessThan(tc, viewport.zw))) {
        if(fxaa>.5)c=softenEdge(c);
        vec3 halo = texture2D(glow, tc).rgb;
        float headroom = 1. - smoothstep(.28, .78, dot(c, vec3(.299, .587, .114)));
        c += bloom*max(vec3(.035),1.-c)*halo*(.74*headroom+.025);
        if(hdr>.5){
          float peak=max(max(c.r,c.g),c.b);
          if(peak>.8)c*=(.8+.2*(1.-exp(-5.*(peak-.8))))/peak;
        }
        vec2 local=(tc-viewport.xy)/(viewport.zw-viewport.xy)-.5;
        c*=mix(vec3(1.),vec3(.98,1.,1.025)*(1.-.13*dot(local,local)),grade);
        if(grain>0.)c+=grain*(fract(sin(dot(gl_FragCoord.xy+frame,vec2(12.9898,78.233)))*43758.5453)-.5)*.016;
      }
      gl_FragColor = vec4(c, 1.);
    }`);
  private readonly quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.finish);
  private readonly options = new URLSearchParams(location.search);
  private readonly aa = this.options.get('aa') ?? 'fxaa';
  private readonly hdr = this.options.get('hdr') !== '0';
  private temporal?: TemporalResolve;
  private initialized = false;
  private scale = 1;
  private elapsed = 0;
  private samples = 0;

  constructor(private readonly software: boolean) {
    this.finish.uniforms.bloom!.value=Number(this.options.get('bloom') !== '0');
    this.quad.frustumCulled = false;
    this.screen.add(this.quad);
  }

  begin(renderer: THREE.WebGLRenderer, width: number, height: number, dt: number, active: boolean) {
    if (!this.initialized) {
      const floatTarget = renderer.extensions.has('EXT_color_buffer_float');
      if(this.hdr && floatTarget) this.target.texture.type=THREE.HalfFloatType;
      if(this.aa==='msaa') this.target.samples=Math.min(2,renderer.capabilities.maxSamples);
      if((this.aa==='temporal'||this.aa==='upscale') && floatTarget){
        this.temporal=new TemporalResolve('voxel');
        this.target.depthTexture=new THREE.DepthTexture(1,1,THREE.UnsignedIntType);
      }
      const u=this.finish.uniforms;
      u.fxaa!.value=Number(this.aa==='fxaa'); u.hdr!.value=Number(this.hdr && floatTarget);
      u.grade!.value=this.options.get('grade')==='0'?0:1;
      u.grain!.value=Number(this.options.get('grain')==='1'); this.initialized=true;
    }
    if (active && dt > 0 && dt < 250) {
      this.elapsed += dt;
      if (++this.samples === 30) {
        const frameMs = this.elapsed / this.samples;
        if (frameMs > 24) this.scale = Math.max(0.63, this.scale * 0.88);
        if (frameMs < 17.5) this.scale = Math.min(1, this.scale * 1.05);
        this.elapsed = this.samples = 0;
      }
    }
    const budget = this.software ? 640 * 480 : 1440 * 1080;
    const ratio = Math.min(1, Math.sqrt(budget / (width * height))) * this.scale * (this.aa === 'upscale' && this.temporal ? .72 : 1);
    this.target.setSize(Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio)));
    renderer.setRenderTarget(this.target);
    return this.target;
  }

  prepareCamera(camera: THREE.PerspectiveCamera, viewport: {x:number;y:number;width:number;height:number}) {
    this.temporal?.prepareCamera(camera,viewport);
  }

  composite(renderer: THREE.WebGLRenderer, width: number, height: number,
    viewport: { x: number; y: number; width: number; height: number }): void {
    const sourceW = this.target.width, sourceH = this.target.height;
    this.finish.uniforms.world!.value = this.temporal?.resolve(renderer,this.target,viewport,
      this.aa === 'upscale' ? width : sourceW,this.aa === 'upscale' ? height : sourceH) ?? this.target.texture;
    this.finish.uniforms.pixel!.value.set(1/sourceW,1/sourceH);
    this.finish.uniforms.frame!.value=(this.finish.uniforms.frame!.value+1)%256;
    if (this.finish.uniforms.bloom!.value) this.renderBloom(renderer, sourceW, sourceH);
    this.bounds.set(viewport.x / sourceW, viewport.y / sourceH,
      (viewport.x + viewport.width) / sourceW, (viewport.y + viewport.height) / sourceH);
    this.quad.material = this.finish;
    renderer.setRenderTarget(null);
    renderer.setViewport(0, 0, width, height);
    renderer.render(this.screen, this.camera);
  }

  private renderBloom(renderer: THREE.WebGLRenderer, sourceW: number, sourceH: number): void {
    const ratio = Math.min(.25, (this.software ? 128 : 200) / sourceH);
    const bloomW = Math.max(1, Math.round(sourceW * ratio)), bloomH = Math.max(1, Math.round(sourceH * ratio));
    this.glow.setSize(bloomW, bloomH);
    this.scratch.setSize(bloomW, bloomH);
    this.texel.set(.25 / bloomW, .25 / bloomH);
    this.quad.material = this.extract;
    renderer.setRenderTarget(this.glow);
    renderer.render(this.screen, this.camera);

    this.quad.material = this.blur;
    this.blur.uniforms.image!.value = this.glow.texture;
    this.blurStep.set(1.55 / bloomW, 0);
    renderer.setRenderTarget(this.scratch);
    renderer.render(this.screen, this.camera);
    this.blur.uniforms.image!.value = this.scratch.texture;
    this.blurStep.set(0, 1.55 / bloomH);
    renderer.setRenderTarget(this.glow);
    renderer.render(this.screen, this.camera);


  }

  dispose(): void {
    this.temporal?.dispose(); this.target.depthTexture?.dispose(); this.target.dispose(); this.glow.dispose(); this.scratch.dispose();
    this.quad.geometry.dispose();
    this.finish.dispose(); this.extract.dispose(); this.blur.dispose();
  }
}
