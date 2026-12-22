import { airGlsl } from './living-air';
import { reliefGlsl } from './living-relief';
import * as THREE from 'three';

// Only the meshes registered here enter the light camera. Neither the HUD,
// the planar reflection, nor a transparent billboard can occlude the sun.
const CAST_LAYER=6;
const EXTENT=80;
const RESOLUTION=2048;

export class LivingVisibility {
  readonly uniforms={
    worldDepth:{value:null as THREE.DepthTexture|null},
    lightDepth:{value:null as THREE.DepthTexture|null},
    depthRect:{value:new THREE.Vector4()},
    lensInverse:{value:new THREE.Matrix4()},
    eyeToLight:{value:new THREE.Matrix4()},
    shadowStrength:{value:0},
    occlusion:{value:0},
  };
  private readonly camera=new THREE.OrthographicCamera(-EXTENT,EXTENT,EXTENT,-EXTENT,.1,410);
  private readonly anchor=new THREE.Vector3();
  private readonly direction=new THREE.Vector3();
  private readonly casters:{mesh:THREE.Mesh, surface:THREE.Material|THREE.Material[], shadow:THREE.Material, grouped:THREE.Material[]}[]=[];
  private readonly materials=new Map<THREE.Material,THREE.Material>();
  private target?:THREE.WebGLRenderTarget;
  private revision=-1;
  private forest=-1;
  private next=0;

  constructor(outdoors:boolean) {
    if (!outdoors) return;
    const depth=new THREE.DepthTexture(RESOLUTION,RESOLUTION,THREE.UnsignedIntType);
    depth.compareFunction=THREE.LessEqualCompare;
    depth.minFilter=depth.magFilter=THREE.LinearFilter;
    this.target=new THREE.WebGLRenderTarget(RESOLUTION,RESOLUTION,{depthTexture:depth,stencilBuffer:false});
    this.uniforms.lightDepth.value=depth;
    this.camera.layers.set(CAST_LAYER);
  }

  register(group:THREE.Group, landscape=false) {
    if (!this.target) return;
    group.traverse(mesh=>{
      if (!(mesh instanceof THREE.Mesh) || Array.isArray(mesh.material)) return;
      const surface=mesh.material;
      const crown=mesh.name==='Broadleaf' || mesh.name==='Distant broadleaf';
      // Use the visible deformation for leaf cards and fitted tiles. Short
      // blades receive shadows but need no second pass of their own.
      if (mesh.name==='Meadow' || mesh.name==='Scrub' || mesh.name==='Wildlife') return;
      let shadow=this.materials.get(surface);
      if(!shadow) {
        shadow=new THREE.ShaderMaterial({
          uniforms:surface.uniforms,defines:surface.defines,
          vertexShader:landscape ? `
            ${reliefGlsl}
            void main(){gl_Position=projectionMatrix*viewMatrix*raisedPoint();}
          ` : surface.vertexShader,
          fragmentShader:crown ? `
            varying vec3 brush;
            uniform sampler2D leaves;
            void main(){
              if(brush.z>.75 && texture2D(leaves,brush.xy).r<.38) discard;
              gl_FragColor=vec4(0.);
            }` : mesh.name==='Understory' ? `
            varying vec3 leaf;
            uniform highp sampler2DArray plants;
            void main(){
              if(texture(plants,vec3(leaf.xy,floor(leaf.z+.5))).a<.43) discard;
              gl_FragColor=vec4(0.);
            }` : 'void main(){gl_FragColor=vec4(0.);}',
          colorWrite:false, side:THREE.DoubleSide,
          polygonOffset:true,polygonOffsetFactor:1.3,polygonOffsetUnits:2,
        });
        this.materials.set(surface,shadow);
      }
      mesh.layers.enable(CAST_LAYER);
      this.casters.push({mesh,surface,shadow,grouped:[shadow]});
    });
  }

  update(renderer:THREE.WebGLRenderer,scene:THREE.Scene,view:THREE.PerspectiveCamera,
    sun:THREE.Vector3,revision:number,forest:number,time:number,enabled:boolean,day:boolean) {
    this.uniforms.occlusion.value=enabled ? 1 : 0;
    this.uniforms.shadowStrength.value=0;
    if (!enabled || !this.target) return;
    // Anchor the depth projection in world space during small turns. The
    // higher diffuse sky key keeps the light useful at a grazing sunset.
    const dirty=this.revision!==revision || this.forest!==forest || !this.direction.equals(sun) ||
      this.anchor.distanceToSquared(view.position)>64 || (forest!==0 && time>=this.next);
    if(dirty) {
      this.anchor.copy(view.position);
      this.direction.copy(sun);
      this.camera.position.copy(sun);
      this.camera.position.y=Math.max(.46,sun.y);
      this.camera.position.setLength(205).add(this.anchor);
      this.camera.lookAt(this.anchor);
      this.camera.updateMatrixWorld();
      // Quantize the projected origin to depth texels so a moving carpet
      // cannot slide the shadow lattice over stationary stone.
      const e=this.camera.matrixWorldInverse.elements;
      const step=2*EXTENT/RESOLUTION;
      const p=this.camera.projectionMatrix.elements;
      p[12]=(Math.round(e[12]!/step)*step-e[12]!)/EXTENT;
      p[13]=(Math.round(e[13]!/step)*step-e[13]!)/EXTENT;
      this.camera.projectionMatrixInverse.copy(this.camera.projectionMatrix).invert();
      const old=renderer.getRenderTarget();
      try {
        for(const c of this.casters) {
          // Terrain chunks can change material after construction.
          c.surface=c.mesh.material;
          c.mesh.material=Array.isArray(c.surface)?c.grouped:c.shadow;
        }
        renderer.setRenderTarget(this.target);
        renderer.clear(false,true,false);
        renderer.render(scene,this.camera);
      } finally {
        for(const c of this.casters) c.mesh.material=c.surface;
        renderer.setRenderTarget(old);
      }
      this.revision=revision;
      this.forest=forest;
      this.next=time+.083;
    }
    this.uniforms.eyeToLight.value.multiplyMatrices(this.camera.projectionMatrix,this.camera.matrixWorldInverse)
      .multiply(view.matrixWorld);
    this.uniforms.shadowStrength.value=day ? 1 : .47;
  }

  bind(target:THREE.WebGLRenderTarget, camera:THREE.PerspectiveCamera,
    rect:{x:number,y:number,width:number,height:number}) {
    this.uniforms.worldDepth.value=target.depthTexture;
    this.uniforms.lensInverse.value.copy(camera.projectionMatrixInverse);
    this.uniforms.depthRect.value.set(rect.x/target.width,rect.y/target.height,
      rect.width/target.width,rect.height/target.height);
  }

  refresh() { this.revision=-1; }

  invalidate() {
    this.target?.dispose();
    for(const m of this.materials.values()) m.dispose();
    this.revision=-1;
    this.uniforms.shadowStrength.value=0;
  }

  dispose() {
    for(const {mesh} of this.casters) mesh.layers.disable(CAST_LAYER);
    this.casters.length=0;
    for(const m of this.materials.values()) m.dispose();
    this.materials.clear();
    this.target?.dispose();
  }
}

export const visibilityGlsl=`
  uniform highp sampler2D worldDepth;
  uniform vec4 depthRect;
  uniform mat4 lensInverse;
  uniform float occlusion;
  #ifdef SUN_SHADOWS
    uniform highp sampler2DShadow lightDepth;
    uniform mat4 eyeToLight;
    uniform float shadowStrength;
    ${airGlsl}
    float sunlit(vec3 pos) {
      vec3 q=(eyeToLight*vec4(pos,1.)).xyz*.5+.5;
      float border=max(abs(q.x-.5),abs(q.y-.5));
      if(border>=.499 || q.z<=0. || q.z>=1.) return 1.;
      // Sample a widening cone towards the key. Each ring also advances
      // along the light ray. A nearby blocker darkens only the core, while
      // a distant ridge occludes the full disc. Symmetric taps stay fixed
      // in light space when the eye turns or the display scale changes.
      float s=0.;
      vec2 axis=vec2(.91,.414);
      for(int i=0;i<6;i++){
        float t=float(i)/5.;
        float radius=.82+7.2*t*t;
        vec2 d=axis*(radius/${RESOLUTION}.);
        float depth=q.z-(.00019+.016*t*t);
        s+=texture(lightDepth,vec3(q.xy+d,depth))+texture(lightDepth,vec3(q.xy-d,depth));
        axis=mat2(.362,.932,-.932,.362)*axis;
      }
      return mix(s/12.,1.,smoothstep(.33,.499,border));
    }
  #endif
  vec3 eyePoint(vec2 uv,float depth){
    vec4 p=lensInverse*vec4((uv-depthRect.xy)/depthRect.zw*2.-1.,depth*2.-1.,1.);
    return p.xyz/p.w;
  }
  float horizon(vec2 uv,vec3 pos,float reach) {
    vec3 delta=eyePoint(uv,textureLod(worldDepth,uv,0.).r)-pos;
    float d2=dot(delta,delta);
    return delta.z*inversesqrt(.00006+d2)*(1.-smoothstep(.05,reach*reach,d2));
  }
  // Opposite samples cancel on a single sloping plane. Corners, the foot
  // of a wall and the overlap between leaves occlude a larger solid angle.
  vec3 visibility(vec2 uv, vec3 color) {
    if(occlusion==0.) return color;
    // A scaled scene has several display samples per depth texel. Keep
    // each horizon pair symmetric on that grid or the sloping seabed
    // picks up alternating rows of false occlusion.
    vec2 size=vec2(textureSize(worldDepth,0));
    vec2 pixel=1./size;
    vec2 center=(floor(uv*size)+.5)*pixel;
    float depth=textureLod(worldDepth,center,0.).r;
    vec3 p=eyePoint(uv,depth);
    // The contact and sun shadow terms have both faded at this distance.
    if(depth>=.99999 || -p.z>=110.) {
      #ifdef SUN_SHADOWS
        return aerial(uv,p,color);
      #else
        return color;
      #endif
    }
    vec3 base=eyePoint(center,depth);
    float radius=clamp(.26*depthRect.w/(-p.z*pixel.y),2.,15.);
    float blocked=0.;
    vec2 axis=vec2(.941,.338);
    for(int i=0;i<6;i++){
      float t=float(i)/5.;
      vec2 d=round(axis*(1.45+radius*t*t))*pixel;
      float reach=.39+1.8*t;
      float pair=horizon(center+d,base,reach)+horizon(center-d,base,reach);
      blocked+=clamp(pair-.112,0.,1.);
      axis=mat2(.362,.932,-.932,.362)*axis;
    }
    float protect=smoothstep(.68,1.1,max(color.r,max(color.g,color.b)));
    float ao=blocked*.114*(1.-smoothstep(32.,110.,-p.z));
    vec3 lighting=vec3(1.)-ao*vec3(.95,.84,.73);
    #ifdef SUN_SHADOWS
      float sunlight=sunlit(p);
      float nearby=1.-smoothstep(54.,91.,-p.z);
      vec3 key=mix(vec3(.71,.787,.90),vec3(1.16,1.095,1.023),sunlight);
      lighting*=mix(vec3(1.),key,shadowStrength*nearby);
    #endif
    color*=mix(lighting,vec3(1.),protect);
    #ifdef SUN_SHADOWS
      color=aerial(uv,p,color);
    #endif
    return color;
  }
`;
