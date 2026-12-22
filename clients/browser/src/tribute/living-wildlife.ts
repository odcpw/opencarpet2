import { slipstreamGlsl } from './wind';
import * as THREE from 'three';
import { terrainHeight, type TerrainPlanes } from '../original-world-data';
import { TRIBUTE_FLORA_LAYER } from './flora';
import { COTTON, DRY_REED, HEATHER, KNAPWEED, REED, ROCKROSE, SEDGE, UMBEL } from './field-plants';
import { cell } from './living-habitat';
import { hash } from './scenery-shape';

const INSECTS=64, LIMIT=INSECTS+18;
const BUTTERFLY=0, DRAGONFLY=1, MOTH=2, FIREFLY=3, GULL=4, BAT=5;

// Two pairs of hinged wings and a tapered body. Fireflies use only the
// last quad, a depth-tested light with a soft fringe in view space.
function insect() {
  const g=new THREE.InstancedBufferGeometry();
  const positions:number[]=[], faces:number[]=[];
  for (const side of [-1,1]) for (const fore of [-1,1]) {
    const i=positions.length/3;
    const tip=fore>0 ? 1 : .74;
    positions.push(0,1,0, side*tip*.76,1,-fore*.04, side*tip,1,fore*.53,
      side*tip*.71,1,fore*.79, 0,1,fore*.19);
    faces.push(i,i+1,i+2,i,i+2,i+3,i,i+3,i+4);
  }
  const body=positions.length/3;
  positions.push(0,0,-.77, -.086,0,0, 0,0,.41, .086,0,0);
  faces.push(body,body+1,body+2,body,body+2,body+3);
  const glow=positions.length/3;
  positions.push(-1,2,-1, 1,2,-1, 1,2,1, -1,2,1);
  faces.push(glow,glow+1,glow+2,glow,glow+2,glow+3);
  g.setAttribute('position',new THREE.Float32BufferAttribute(positions,3));
  g.setIndex(faces);
  g.instanceCount=0;
  return g;
}

/** Visual visitors anchored to persistent plant roots and intact street
 * fronts. Only sector changes and terrain edits rebuild the instance data. */
export class LivingWildlife {
  readonly mesh:THREE.Mesh<THREE.InstancedBufferGeometry,THREE.ShaderMaterial>;
  private readonly sites=new THREE.InstancedInterleavedBuffer(new Float32Array(LIMIT*5),5)
    .setUsage(THREE.DynamicDrawUsage);

  constructor(uniforms:THREE.ShaderMaterial['uniforms']) {
    const geometry=insect();
    geometry.setAttribute('perch',new THREE.InterleavedBufferAttribute(this.sites,4,0));
    geometry.setAttribute('phaseSeed',new THREE.InterleavedBufferAttribute(this.sites,1,4));
    const material=new THREE.ShaderMaterial({
      uniforms,side:THREE.DoubleSide,transparent:true,depthWrite:false,
      vertexShader:`
        attribute vec4 perch;
        attribute float phaseSeed;
        ${slipstreamGlsl}
        uniform float windTime;
        uniform vec2 windDir;
        uniform vec3 eye;
        varying vec4 pigment;
        varying vec3 mark;
        void main(){
          // The outer wing folds on the upstroke. Coastal birds glide
          // in loose groups while evening bats turn tightly over roofs.
          if(perch.w>=${GULL}.) {
            bool bat=perch.w==${BAT}.;
            float phase=phaseSeed*6.283185;
            float a=phase+windTime*(bat ? 1.33 : .46);
            float radius=bat ? 2.3 : 7.4+1.3*sin(phase);
            vec2 side=vec2(cos(a),sin(a)), forward=vec2(-side.y,side.x);
            vec3 bird=perch.xyz;
            bird.xz+=radius*side;
            bird.y+=sin(phase+a*2.)*(bat ? .53 : 1.13);
            float distanceToBird=distance(eye,bird);
            float alarm=1.-smoothstep(1.,6.,distanceToBird);
            bird.y+=alarm*1.6;
            float beats=bat ? 1. : smoothstep(-.4,.68,sin(a*2.+phase)+alarm);
            float beat=sin(windTime*(bat ? 42. : 17.)+phase);
            float scale=(bat ? .33 : .68)*(1.-smoothstep(32.,53.,distance(eye,perch.xyz)));
            float x=position.x;
            float outer=smoothstep(.57,.99,abs(x));
            float flap=.16+beats*beat*.62;
            vec3 p=bird;
            if(position.y<1.5) {
              float wing=step(.5,position.y);
              float chord=mix(.58,.31,wing);
              p.xz+=scale*(side*x*(1.-outer*flap*flap*.43)
                +forward*(position.z*chord-.24*outer+.075*wing));
              p.y+=scale*(abs(x)*flap-.22*outer+.17*x);
            }
            mark=vec3(0.);
            float tip=1.-.79*outer;
            pigment=vec4(bat ? vec3(.059,.046,.075) : vec3(.91,.89,.81)*tip,1.);
            gl_Position=projectionMatrix*viewMatrix*vec4(p,1.);
            return;
          }
          bool fly=perch.w==${DRAGONFLY}.;
          bool moth=perch.w==${MOTH}.;
          bool glow=perch.w==${FIREFLY}.;
          float phase=6.283185*phaseSeed;
          float t=windTime*(.83+.32*phaseSeed);
          float a=phase+t*(moth ? 2.7 : 1.36);
          float radius=moth ? .29 : fly ? .89 : .49;
          vec2 orbit=vec2(cos(a),sin(a))*(radius*(.71+.29*cos(t*2.)));
          vec2 drift=windDir*(.12*sin(t*1.7+phase));
          vec3 center=perch.xyz+vec3(orbit.x+drift.x,.20*sin(2.*a)+.12*cos(t*3.),orbit.y+drift.y);
          vec2 flee=downwash(perch.xyz).xy*(moth ? .26 : 1.);
          center.xz+=flee*2.4;
          center.y+=length(flee)*(1.1+phaseSeed);
          float fade=1.-smoothstep(14.,29.,distance(perch.xyz,eye));
          float span=(moth ? .126 : fly ? .157 : .139)*(.79+.36*phaseSeed);
          float flap=sin(t*(fly ? 75. : moth ? 55. : 35.)+phase);
          float theta=fly ? .33*flap : .47+flap*.86;
          float x=position.x,z=position.z,y=0.;
          mark=vec3(position.xz,position.y);
          if(position.y==1.) {
            x*=cos(theta);
            y=abs(position.x)*sin(theta);
            if(fly) z*=.38;
            vec3 tint=fly ? vec3(.41,.86,.90) : moth ? vec3(.99,.68,.34) :
              mix(vec3(1.,.39,.044),vec3(.21,.63,1.),step(.55,phaseSeed));
            pigment=vec4(tint,fly ? .64 : .96);
          } else {
            if(fly) z*=1.82;
            pigment=vec4(fly ? vec3(.08,.44,.44) : vec3(.092,.058,.047),1.);
          }
          vec3 local=vec3(x*cos(a)-z*sin(a),y,x*sin(a)+z*cos(a));
          vec4 p=viewMatrix*vec4(center,1.);
          if(glow && position.y==2.) {
            float pulse=smoothstep(-.47,.92,sin(phase*3.+t*3.));
            p.xy+=position.xz*(.093+.077*pulse)*fade;
            pigment=vec4(1.7,1.49,.38,.15+.85*pulse);
          } else if(!glow && position.y<2.) {
            p.xyz+=mat3(viewMatrix)*local*(span*fade);
          }
          gl_Position=projectionMatrix*p;
        }`,
      fragmentShader:`
        varying vec4 pigment;
        varying vec3 mark;
        void main(){
          vec4 c=pigment;
          if(mark.z>1.5) {
            float r=dot(mark.xy,mark.xy);
            c.a*=.24*exp(-4.*r)+.76*exp(-47.*r);
          } else if(mark.z>.5) {
            float tip=smoothstep(.68,.88,abs(mark.x));
            c.rgb*=1.-.82*tip;
            float spot=distance(abs(mark.xy),vec2(.78,.39));
            c.rgb+=vec3(.98,.87,.52)*(1.-smoothstep(.04,.115,spot));
          }
          gl_FragColor=c;
        }`,
    });
    this.mesh=new THREE.Mesh(geometry,material);
    this.mesh.name='Wildlife';
    this.mesh.layers.set(TRIBUTE_FLORA_LAYER);
    this.mesh.frustumCulled=false;
  }

  private add(x:number,y:number,z:number,kind:number,seed:number) {
    const g=this.mesh.geometry;
    if (g.instanceCount>=LIMIT) return;
    const i=g.instanceCount++*5, data=this.sites.array;
    data[i]=x; data[i+1]=y; data[i+2]=z;
    data[i+3]=kind; data[i+4]=hash(seed+71);
  }

  scatter(plants:THREE.InstancedBufferGeometry, planes:TerrainPlanes, sx:number, sz:number, night:boolean) {
    const g=this.mesh.geometry, x0=sx+8, z0=sz+8;
    g.instanceCount=0;
    if (night) {
      // Follow the downhill direction away from the glass. Reject damaged
      // and horizontal panels rather than leaving a moth at the old house.
      for(let j=-10;j<=10;j++) for(let i=-10;i<=10;i++) {
        const x=x0/4+i,z=z0/4+j, id=cell(x,z);
        if (planes.types[id]!==25 || hash(id)>.51) continue;
        const h=planes.heights, a=h[id]!,b=h[cell(x+1,z)]!,c=h[cell(x,z+1)]!,d=h[cell(x+1,z+1)]!;
        const dx=Math.sign(a-b), dz=Math.sign(a-c);
        if (Math.abs(a-d)<8 || !((a===b && c===d) || (a===c && b===d))) continue;
        const u=x*4+2+dx*.65,v=z*4+2+dz*.65;
        this.add(u+dx*.88,terrainHeight(planes,u,v)+.24,v+dz*.88,MOTH,id);
      }
    }
    const root=plants.getAttribute('plant'), habit=plants.getAttribute('habit');
    for(let i=0;i<plants.instanceCount && g.instanceCount<INSECTS;i++){
      const x=root.getX(i),z=root.getZ(i);
      if ((x-x0)**2+(z-z0)**2>41*41) continue;
      const kind=habit.getZ(i);
      const wet=kind===REED || kind===SEDGE || kind===DRY_REED || kind===COTTON;
      const blooms=kind===UMBEL || kind===KNAPWEED || kind===ROCKROSE || kind===HEATHER;
      if (!wet && !blooms) continue;
      const key=cell(Math.floor(x/4),Math.floor(z/4))*257+Math.floor(habit.getW(i)*1000);
      if (hash(key)>(night ? .34 : wet ? .12 : .22)) continue;
      const y=root.getY(i)+.42+root.getW(i)*.89;
      this.add(x,y,z,night ? FIREFLY : wet ? DRAGONFLY : BUTTERFLY,key);
    }
    this.flocks(planes,x0,z0,night);
    this.mesh.visible=g.instanceCount>0;
    if (g.instanceCount) this.sites.needsUpdate=true;
  }

  private flocks(p:TerrainPlanes,x0:number,z0:number,night:boolean) {
    // Fixed world anchors keep the same group in view across sector changes.
    // Reserve the clearance for the entire orbit, including the banked turns.
    const radius=night ? 2 : 3;
    for(let z=z0/4-17;z<=z0/4+17;z++) for(let x=x0/4-17;x<=x0/4+17;x++) {
      const id=cell(x,z),tile=p.types[id]!;
      const roof=(tile===21 || tile===22) && p.heights[id]!>0;
      if(night ? !roof || hash(id+37)>.019 : p.heights[id]!==0 || hash(id+37)>.011) continue;
      let top=0;
      for(let i=-radius;i<=radius;i++) for(let j=-radius;j<=radius;j++)
        top=Math.max(top,p.heights[cell(x+i,z+j)]!*.5);
      if(top<.5 || (!night && top>23)) continue;
      const count=night ? 2 : 3;
      for(let i=0;i<count;i++)
        this.add(4*x,top+(night ? 2 : 4)+i*.68,4*z,night ? BAT : GULL,id+i*73);
    }
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}
