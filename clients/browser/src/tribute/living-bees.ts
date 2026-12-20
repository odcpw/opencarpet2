import * as THREE from 'three';
import type { WorldSprite } from '../original-world-data';
import { SHORE_DISTANCE_STEPS_PER_TILE } from './shore-distance';
import type { BiomePalette } from './atmosphere';
import { MAX_SPELL_LIGHTS, spellLightUniformsGlsl, type SpellLights, type CaveLightField } from './world-lighting';

const v = (x:number,y:number,z:number) => new THREE.Vector3(x,y,z);
const TAU = Math.PI*2;
const LIMIT = 96;

// The same local frame serves every instance. The fourth pigment channel
// distinguishes diffuse shell, polished eyes and the wing membrane.
class Insect {
  readonly points: number[] = [];
  readonly tint: number[] = [];
  readonly normals: number[] = [];
  readonly uv: number[] = [];
  readonly indices: number[] = [];

  vertex(p: THREE.Vector3, n: THREE.Vector3, color: number, gloss: number, u=0, w=0) {
    this.points.push(p.x,p.y,p.z);this.normals.push(n.x,n.y,n.z);
    this.tint.push(color>>16,(color>>8)&255,color&255,gloss);
    this.uv.push(u,w);
  }
  // Surface of revolution around the flight axis. Unequal rings give
  // the abdomen a pinched waist, exposed seams and a pointed tail.
  shell(center: THREE.Vector3, rings: number[][], sides: number, gloss=50) {
    const first=this.points.length/3;
    for(const [i,ring] of rings.entries()) {
      const [z=0,rx=0,ry=0,rise=0,color=0]=ring;
      const prev=rings[Math.max(0,i-1)]!,next=rings[Math.min(i+1,rings.length-1)]!;
      const slope=(prev[1]!-next[1]!)/(next[0]!-prev[0]!);
      for(let j=0;j<sides;j++) {
        const angle=TAU*j/sides;
        const x=Math.cos(angle),y=Math.sin(angle);
        this.vertex(v(x*rx,y*ry+rise,z).add(center),v(x,y,slope).normalize(),color,gloss);
        if(i===0)continue;
        const a=first+(i-1)*sides+j,b=first+(i-1)*sides+(j+1)%sides;
        this.indices.push(a,b,b+sides,a,b+sides,a+sides);
      }
    }
  }
  oval(at: THREE.Vector3, size: THREE.Vector3, color: number, gloss=60) {
    this.shell(at,Array.from({length:7},(_,i)=>{
      const theta=Math.PI*i/6;
      return [-size.z*Math.cos(theta),size.x*Math.sin(theta),size.y*Math.sin(theta),0,color];
    }),10,gloss);
  }
  joint(a: THREE.Vector3,b: THREE.Vector3,r:number,t:number,color:number) {
    const axis=b.clone().sub(a).normalize();
    const u=v(0,0,1).cross(axis).normalize(), w=axis.clone().cross(u);
    const start=this.points.length/3;
    for(let i=0;i<5;i++) {
      const n=u.clone().multiplyScalar(Math.cos(TAU*i/5)).addScaledVector(w,Math.sin(TAU*i/5));
      this.vertex(a.clone().addScaledVector(n,r),n,color,32);
      this.vertex(b.clone().addScaledVector(n,t),n,color,32);
      const k=start+2*i,j=start+2*((i+1)%5);
      this.indices.push(k,j,j+1,k,j+1,k+1);
    }
  }
  geometry() {
    const g=new THREE.BufferGeometry();
    g.setAttribute('position',new THREE.Float32BufferAttribute(this.points,3));
    g.setAttribute('normal',new THREE.Float32BufferAttribute(this.normals,3));
    g.setAttribute('pigment',new THREE.Uint8BufferAttribute(this.tint,4,true));
    g.setAttribute('uv',new THREE.Float32BufferAttribute(this.uv,2));
    g.setIndex(this.indices);
    return g;
  }
}

function body() {
  const bee=new Insect();
  const dark=0x261b21, russet=0x884021, amber=0xe39938;
  bee.shell(v(0,.43,0),[
    [.02,.064,.067,0,dark],[.10,.138,.121,0,russet],[.14,.163,.144,0,amber],
    [.19,.176,.157,-.005,0xefab45],[.20,.17,.146,-.008,dark],[.245,.164,.144,-.018,dark],
    [.252,.17,.15,-.022,0xb06421],[.308,.157,.136,-.038,amber],[.32,.148,.132,-.04,dark],
    [.36,.126,.115,-.055,dark],[.37,.123,.108,-.056,0xcca046],[.406,.096,.083,-.063,russet],
    [.445,.061,.048,-.07,dark],[.52,0,0,-.077,dark],
  ],14);
  bee.oval(v(0,.478,-.09),v(.148,.151,.188),0x543024);
  bee.oval(v(0,.454,-.289),v(.135,.125,.12),0x382224);
  for(const s of [-1,1]) {
    bee.oval(v(.094*s,.477,-.35),v(.068,.086,.065),0x287e85,255);
    bee.oval(v(.098*s,.52,-.404),v(.016,.019,.012),0xb6eee6,245);
    bee.joint(v(.055*s,.409,-.35),v(.06*s,.334,-.412),.029,.012,dark);
    bee.joint(v(.06*s,.334,-.412),v(.02*s,.317,-.433),.012,.002,amber);
    const elbow=v(.088*s,.64,-.42);
    bee.joint(v(.036*s,.53,-.345),elbow,.012,.008,dark);
    bee.joint(elbow,v(.15*s,.68,-.47),.009,.003,amber);
    for(let j=0;j<3;j++) {
      const z=-.208+.112*j;
      const knee=v((.212+.026*j)*s,.364-.018*j,z+(j-1)*.12);
      const heel=v((.176+.048*j)*s,.172-.026*j,z+(j-1)*.197);
      const toe=v((.166+.038*j)*s,.13-.026*j,heel.z-.064);
      bee.joint(v(.067*s,.415,z),knee,.031,.018,russet);
      bee.joint(knee,heel,.021,.009,dark);
      bee.joint(heel,toe,.011,.001,0x996134);
    }
  }
  return bee.geometry();
}

function wings() {
  const foil=new Insect();
  for(const s of [-1,1])for(const rear of [false,true]) {
    const root=foil.points.length/3;
    for(let i=0;i<=12;i++) {
      const t=i/12, chord=.012+Math.sin(Math.PI*t)**.64*(rear?.088:.128);
      for(const side of [-1,1]){
        const p=v(s*(.085+(rear?.44:.603)*t),.572+.034*Math.sin(t*Math.PI),
          (rear?-.034:-.142)+(rear?.45:.14)*t+side*chord);
        foil.vertex(p,v(0,1,0),0xffdda2,rear?90:140,t,side*.5+.5);
      }
      if(i>0){const k=root+2*i;foil.indices.push(k-2,k-1,k,k,k-1,k+1);}
    }
  }
  return foil.geometry();
}

export function livingBee(row: WorldSprite): boolean {
  return row.renderParameter===287 && row.baseTmap===279 && row.selector>=279 && row.selector<287;
}

export class LivingBees {
  private readonly uniform;
  private readonly shell: THREE.InstancedMesh;
  private readonly foil: THREE.InstancedMesh;
  private readonly transform=new THREE.Object3D();
  private readonly tint=new THREE.Color();
  constructor(scene: THREE.Scene, lights: SpellLights, cave?: CaveLightField, field?: THREE.DataTexture) {
    this.uniform={
      lightField:{value:field ?? null}, keyColor:{value:new THREE.Vector3()},
      ...lights.uniforms, beeSun:{value:new THREE.Vector3()}, haze:{value:new THREE.Color()},
      fogDensity:{value:0}, time:{value:0}, reflectionPass:{value:false},
      shore: cave?.uniforms.lavaShore ?? {value:null},
    };
    const create=(geometry:THREE.BufferGeometry,membrane:boolean)=>{
      const mat=new THREE.ShaderMaterial({
        uniforms:this.uniform,defines:{...(field?{LOCAL_LIGHT:1}:{}),...(membrane?{WING:1}:{}),...(cave?{CAVE:1}:{})},
        side:THREE.DoubleSide,transparent:membrane,depthWrite:!membrane,
        vertexShader:`
          uniform float time;
          uniform bool reflectionPass;
          attribute vec4 pigment;
          varying vec3 world, normalW;
          varying vec4 tint;
          varying vec2 vein;
          void main(){
            if (reflectionPass && instanceColor.b>.5) {gl_Position=vec4(2.,2.,2.,1.);return;}
            vec3 p=position, n=normal;
            #ifdef WING
              float swing=.44+.77*sin(time*(31.+instanceColor.r*7.)+instanceColor.g*51.+pigment.a);
              float reach=abs(p.x)-.085;
              p.x=sign(p.x)*(.085+reach*cos(swing));
              p.y+=reach*sin(swing);
              p.z+=.065*reach*cos(swing*2.);
              n=vec3(-sign(p.x)*sin(swing),cos(swing),0.);
            #endif
            world=(instanceMatrix*vec4(p,1.)).xyz;
            normalW=mat3(instanceMatrix)*n;
            #ifdef WING
              vein=uv;
            #else
              vein=vec2(p.z,p.y+p.x*.49);
            #endif
            tint=pigment;
            gl_Position=projectionMatrix*viewMatrix*vec4(world,1.);
          }`,
        fragmentShader:`
          varying vec3 world, normalW;
          varying vec4 tint;
          varying vec2 vein;
          uniform vec3 beeSun,haze,keyColor;
          uniform sampler2D lightField;
          uniform float fogDensity;
          #ifdef CAVE
            uniform sampler2D shore;
          #endif
          ${spellLightUniformsGlsl}
          void main(){
            vec3 n=normalize(normalW),v=normalize(cameraPosition-world);
            float d=length(cameraPosition-world);
            vec3 key=normalize(beeSun);
            float diffuse=max(0.,dot(n,key));
            float rim=pow(1.-abs(dot(n,v)),3.);
            vec4 bounce=vec4(1.,0.,0.,0.);
            #ifdef LOCAL_LIGHT
              bounce=texture2D(lightField,world.xz/1024.+.5/256.);
            #endif
            vec3 light=(vec3(.46,.48,.56)+keyColor*diffuse*.85)*(.62+.38*bounce.r);
            light+=bounce.b*vec3(.024,.082,.11)+bounce.a*vec3(.33,.145,.04);
            vec3 transmission=keyColor*pow(max(0.,dot(-v,key)),3.)*bounce.r;
            float reflected=0.;
            #ifdef CAVE
              float inland=texture2D(shore,world.xz/1024.).g*${4*255/SHORE_DISTANCE_STEPS_PER_TILE};
              reflected=1.-smoothstep(0.,21.,length(vec2(inland,world.y)));
              light=vec3(.33,.35,.48)+vec3(1.,.31,.09)*reflected*(.56+max(-n.y,0.)*1.5);
              light+=vec3(.38,.29,.19)*max(n.y,0.);
              transmission=vec3(.81,.23,.046)*reflected*(.3+bounce.b);
            #endif
            for(int i=0;i<${MAX_SPELL_LIGHTS};i++){
              if(i>=activeLights) break;
              vec3 delta=spellLightPos[i]-world;
              float d2=dot(delta,delta);
              vec3 l=delta*inversesqrt(.01+d2);
              vec3 energy=spellLightColor[i]/(1.+.022*d2);
              light+=energy*(.24+.75*max(0.,dot(n,l)));
              transmission+=energy*smoothstep(-.24,.92,dot(-v,l));
            }
            vec3 color=tint.rgb*light;
            float opacity=1.;
            #ifdef WING
              float edge=min(vein.y,1.-vein.y);
              float rib=abs(fract(vein.x*5.+vein.y*vein.y*.44)-.5);
              float web=abs(vein.y-.44-.19*sin(vein.x*3.));
              float lines=1.-smoothstep(.015,.046,min(edge,min(rib,web)));
              color=mix(vec3(.69,.79,.84),vec3(1.,.57,.21),vein.x)*(.6+.48*light);
              color+=.24*rim-lines*vec3(.23,.31,.36);
              float film=1.-abs(dot(n,v));
              color+=.085*cos(13.*vein.x+film*6.+vec3(0.,1.2,2.4));
              color+=transmission*(.65+.4*film)*(1.-.76*lines);
              opacity=.32+.21*rim+.32*lines;
            #else
              float gloss=pow(max(dot(normalize(key+v),n),0.),22.);
              color+=gloss*tint.a*keyColor+rim*transmission*.26;
              color+=rim*mix(vec3(.16,.22,.26),vec3(.43,.15,.04),reflected);
              // Fine ridges stay locked to the shell through turns. Fade
              // them before the spacing approaches a screen pixel.
              float close=1.-smoothstep(.002,.009,fwidth(vein.x)+fwidth(vein.y));
              if(tint.a>.9){
                vec2 facet=vein*69.;
                facet.x+=.5*mod(floor(facet.y),2.);
                float speck=length(fract(facet)-.5);
                color=(color+tint.rgb*.39)*(.86+.14*close-.34*close*smoothstep(.33,.51,speck));
              } else {
                float ridge=sin(vein.x*365.+sin(vein.y*87.)*1.2);
                color *= .86+close*(.048*ridge+.07*sin(vein.y*117.+ridge));
              }
            #endif
            float fog=d*fogDensity;
            #ifdef CAVE
              fog=.3844*fog*fog;
            #endif
            gl_FragColor=vec4(mix(haze,color,exp(-fog*fog)),opacity);
          }`,
      });
      mat.forceSinglePass=true;
      const batch=new THREE.InstancedMesh(geometry,mat,LIMIT);
      batch.count=0;batch.visible=false;batch.frustumCulled=false;
      batch.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
      batch.name=membrane?'Bee wings':'Bee bodies';
      scene.add(batch);return batch;
    };
    this.shell=create(body(),false);
    this.foil=create(wings(),true);
    this.foil.instanceMatrix=this.shell.instanceMatrix;
  }
  begin(p:BiomePalette,seconds:number) {
    this.shell.count=0;
    this.uniform.beeSun.value.set(...p.sunDir);
    this.uniform.keyColor.value.set(...p.sunColor);
    this.uniform.haze.value.setHex(p.fogColor,p.isCave?THREE.LinearSRGBColorSpace:THREE.SRGBColorSpace);
    this.uniform.fogDensity.value=p.fogDensity;
    this.uniform.time.value=seconds;
  }
  place(row:WorldSprite, pos:THREE.Vector3, eye:THREE.Vector3, noReflection:boolean) {
    if(!livingBee(row) || this.shell.count>=LIMIT || pos.distanceToSquared(eye)>96**2) return false;
    this.transform.position.copy(pos);
    this.transform.rotation.y=-row.yaw*TAU/2048;
    this.transform.scale.setScalar(row.height/64);
    this.transform.updateMatrix();
    this.shell.setMatrixAt(this.shell.count,this.transform.matrix);
    this.tint.setRGB((row.entity*37%53)/53,(row.entity*17%29)/29,Number(noReflection));
    this.shell.setColorAt(this.shell.count++,this.tint);
    return true;
  }
  finish(){
    this.foil.count=this.shell.count;
    this.foil.visible=this.shell.visible=this.shell.count>0;
    if(!this.shell.count)return;
    this.foil.instanceColor=this.shell.instanceColor;
    this.shell.instanceColor!.needsUpdate=this.shell.instanceMatrix.needsUpdate=true;
  }
  setReflectionPass(active:boolean){this.uniform.reflectionPass.value=active;}
  dispose(){
    for (const batch of [this.shell,this.foil]) {
      batch.removeFromParent();batch.geometry.dispose();batch.dispose();
      (batch.material as THREE.ShaderMaterial).dispose();
    }
  }
}
