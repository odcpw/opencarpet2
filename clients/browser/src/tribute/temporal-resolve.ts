import * as THREE from 'three';

interface Bounds { x: number; y: number; width: number; height: number }

/** Camera reprojection. History depth and neighbourhood bounds reject newly revealed pixels. */
export class TemporalResolve {
  private read = this.history();
  private write = this.history();
  private readonly currentVP = new THREE.Matrix4();
  private readonly previous = new THREE.Matrix4();
  private readonly projection = new THREE.Matrix4();
  private readonly lastOrientation = new THREE.Quaternion();
  private readonly lastEye = new THREE.Vector3(Infinity, 0, 0);
  private readonly lastBounds = new THREE.Vector4();
  private readonly currentBounds = new THREE.Vector4();
  private readonly material = new THREE.ShaderMaterial({
    depthTest: false, depthWrite: false, toneMapped: false,
    uniforms: {
      source: { value: null }, depth: { value: null }, past: { value: null },
      invVP: { value: new THREE.Matrix4() }, prevVP: { value: this.previous },
      pixel: { value: new THREE.Vector2() }, bounds: { value: this.currentBounds },
      lastBounds: { value: this.lastBounds }, valid: { value: 0 },
    },
    vertexShader: 'varying vec2 tc; void main(){tc=uv;gl_Position=vec4(position.xy,0.,1.);}',
    fragmentShader: `varying vec2 tc;
      uniform sampler2D source,depth,past;
      uniform mat4 invVP,prevVP;
      uniform vec4 bounds,lastBounds;
      uniform vec2 pixel;
      uniform float valid;
      void main(){
        vec3 cur=texture2D(source,tc).rgb;
        float d=texture2D(depth,tc).x;
        vec2 local=(tc-bounds.xy)/bounds.zw;
        vec4 pos=invVP*vec4(local*2.-1.,d*2.-1.,1.);
        vec4 old=prevVP*pos;
        vec3 ndc=old.xyz/max(old.w,0.000001);
        vec2 uv=lastBounds.xy+(ndc.xy*.5+.5)*lastBounds.zw;
        // Reprojection gradients can jump across silhouettes. Always use
        // level zero, regardless of the screen-space derivatives.
        vec4 h=textureLod(past,uv,0.);
        vec3 a=texture2D(source,tc+vec2(pixel.x,0.)).rgb,b=texture2D(source,tc-vec2(pixel.x,0.)).rgb;
        vec3 c=texture2D(source,tc+vec2(0.,pixel.y)).rgb,e=texture2D(source,tc-vec2(0.,pixel.y)).rgb;
        vec3 lo=min(cur,min(min(a,b),min(c,e))),hi=max(cur,max(max(a,b),max(c,e)));
        float confidence=valid;
        if(old.w<=0. || any(greaterThan(abs(ndc.xy),vec2(1.))) || any(lessThan(local,vec2(0.))) || any(greaterThan(local,vec2(1.))))confidence=0.;
        // Store log view depth in alpha. Half-float retains useful far-field precision.
        float expected=log2(1.+max(0.,old.w/max(pos.w,.000001)));
        #ifdef LIVING_WORLD
          // The scene has no motion vectors for translucent spells, trails
          // or vegetation. Trust only nearby colours at matching depths.
          vec2 inset=.5*pixel;
          if(d>=1. || abs(ndc.z)>1. || any(lessThan(uv,lastBounds.xy+inset)) ||
              any(greaterThan(uv,lastBounds.xy+lastBounds.zw-inset))) confidence=0.;
          // Fast motion across transparent water follows the depth behind
          // the surface. Only borrow detail across small displacements.
          float motion=length((uv-tc)/pixel);
          confidence*=smoothstep(.02,.25,motion)*(1.-smoothstep(.55,1.75,motion));
          // Flat colours and smooth gradients need no edge reconstruction.
          confidence*=smoothstep(.003,.025,length(cur-(a+b+c+e)*.25));
          confidence*=1.-smoothstep(.008,.04,abs(h.a-expected));
          confidence*=1.-smoothstep(.025,.12,length(cur-h.rgb));
          // Limit history on fine rock and foliage, even at high confidence.
          confidence*=.55;
        #else
          confidence*=1.-smoothstep(.035,.16,abs(h.a-expected));
          confidence*=1.-smoothstep(.05,.23,length(cur-h.rgb));
          confidence*=.77;
        #endif
        gl_FragColor=vec4(mix(cur,clamp(h.rgb,lo,hi),confidence),log2(1.+1./max(pos.w,.000001)));
      }`,
  });
  private readonly scene = new THREE.Scene();
  private readonly screen = new THREE.Camera();
  private readonly quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.material);
  private age = 0;
  private camera: THREE.PerspectiveCamera | null = null;

  private history() { return new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer: false }); }

  constructor(private readonly mode: 'voxel' | 'living') {
    if (mode === 'living') this.material.defines.LIVING_WORLD = 1;
    this.scene.add(this.quad);
  }

  reset() { this.age = 0; }

  prepareCamera(camera: THREE.PerspectiveCamera, viewport: Bounds, spellLit = false) {
    this.camera = camera;
    if (this.mode === 'living') {
      // The source projection encodes pitch as a lens shift.
      const lens = camera.projectionMatrix.elements, last = this.projection.elements;
      // A spell can light the entire view while the player banks in place.
      // Camera reprojection cannot track that change in illumination.
      if ((spellLit && camera.position.equals(this.lastEye)) ||
          camera.position.distanceToSquared(this.lastEye) >= 144 ||
          Math.abs(camera.quaternion.dot(this.lastOrientation)) < .98 ||
          Math.abs(lens[8] - last[8]) > .3 || Math.abs(lens[9] - last[9]) > .3) this.reset();
      this.lastOrientation.copy(camera.quaternion);
    }
    this.projection.copy(camera.projectionMatrix);
    // In Living World, camera motion already supplies subpixel samples.
    // Artificial jitter caused shimmer on stationary high-contrast edges.
    if (this.mode === 'living') return;
    // Eight Halton (2,3) samples. Shift the projection, preserving the source pitch and roll offsets.
    const phases = [[0,-1/6],[-.25,1/6],[.25,-7/18],[-.375,-1/18],[.125,5/18],[-.125,-5/18],[.375,1/18],[-.4375,7/18]];
    const [x,y] = phases[this.age % phases.length]!;
    camera.projectionMatrix.elements[8] += 2*x! / viewport.width;
    camera.projectionMatrix.elements[9] += 2*y! / viewport.height;
    camera.projectionMatrixInverse.copy(camera.projectionMatrix).invert();
  }

  resolve(renderer: THREE.WebGLRenderer, source: THREE.WebGLRenderTarget, view: Bounds, w: number, h: number) {
    const cam = this.camera!;
    const resized = w !== this.read.width || h !== this.read.height;
    this.read.setSize(w,h); this.write.setSize(w,h);
    const u = this.material.uniforms;
    u.source!.value=source.texture; u.depth!.value=source.depthTexture; u.past!.value=this.read.texture;
    const vp = this.currentVP.multiplyMatrices(cam.projectionMatrix,cam.matrixWorldInverse);
    u.invVP!.value.copy(vp).invert();
    u.pixel!.value.set(1/source.width,1/source.height);
    this.currentBounds.set(view.x/source.width,view.y/source.height,view.width/source.width,view.height/source.height);
    u.valid!.value=Number(!resized && this.age>0 && cam.position.distanceTo(this.lastEye)<12 && this.currentBounds.equals(this.lastBounds));
    // Still frames and cuts keep the original colour and mip chain.
    // Refresh history regardless so motion can resume on the next frame.
    const passthrough = this.mode === 'living' && (!u.valid!.value || this.previous.equals(vp));
    renderer.setRenderTarget(this.write); renderer.render(this.scene,this.screen);
    this.previous.copy(vp); this.lastBounds.copy(this.currentBounds); this.lastEye.copy(cam.position);
    if (this.mode === 'voxel') {
      cam.projectionMatrix.copy(this.projection);
      cam.projectionMatrixInverse.copy(this.projection).invert();
    }
    this.camera = null;
    const swap=this.read; this.read=this.write; this.write=swap; this.age++;
    return passthrough ? source.texture : this.read.texture;
  }

  dispose() { this.read.dispose(); this.write.dispose(); this.material.dispose(); this.quad.geometry.dispose(); }
}
