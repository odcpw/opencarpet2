import * as THREE from 'three';
import { spellLightUniformsGlsl } from './world-lighting';
import type { BiomeId } from './atmosphere';

// Near roofs share a single indexed mould. Each course ends in a turned
// lip which casts a narrow contact shadow on the roll beneath it.
const LIMIT=256;
function mould() {
  const geo=new THREE.InstancedBufferGeometry();
  const xyz:number[]=[], surface:number[]=[], indices:number[]=[];
  const sections=6;
  for(let row=0;row<8;row++) for(let col=0;col<8;col++) {
    const seed=row*8+col;
    for (const [v,rise,value] of [[0,0,.42],[.27,.009,.91],[.956,.049,1],[1,.042,1.18],[1,-.011,.36]] as const) {
      const edge=xyz.length/3;
      for(let i=0;i<=sections;i++) {
        const u=i/sections, y=Math.sin(u*Math.PI);
        xyz.push((col+u)/8,(row+v)/8,.011+.104*y+rise);
        surface.push(seed,value*(.73+.27*y),.71*Math.cos(u*Math.PI),col>row?1:0);
        if (v && i) {
          const k=edge+i, j=k-sections-1;
          indices.push(j-1,k-1,j,j,k-1,k);
        }
      }
    }
  }
  geo.setIndex(indices);
  geo.setAttribute('position',new THREE.Float32BufferAttribute(xyz,3));
  geo.setAttribute('clay',new THREE.Float32BufferAttribute(surface,4));
  return geo;
}

function bindTiles(geo:THREE.InstancedBufferGeometry,data:THREE.InstancedInterleavedBuffer) {
  for (const [i,name] of ['anchor','axes','corners'].entries()) {
    geo.setAttribute(name,new THREE.InterleavedBufferAttribute(data,4,i*4));
  }
  geo.instanceCount=0;
}

export class LivingRoofs {
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry,THREE.ShaderMaterial>;
  private readonly data=new THREE.InstancedInterleavedBuffer(new Float32Array(LIMIT*12),12)
    .setUsage(THREE.DynamicDrawUsage);

  private readonly all=mould();
  private readonly clipped=new THREE.InstancedBufferGeometry();
  private readonly flight=new THREE.InstancedInterleavedBuffer(new Float32Array(LIMIT*12),12)
    .setUsage(THREE.DynamicDrawUsage);
  private readonly box=new THREE.Box3();
  private readonly clip=new THREE.Frustum();
  private readonly projection=new THREE.Matrix4();

  constructor(biome:BiomeId, uniforms:THREE.ShaderMaterial['uniforms']) {
    const geo=this.all;
    this.clipped.setIndex(geo.index);
    for(const [key,attribute] of Object.entries(geo.attributes)) this.clipped.setAttribute(key,attribute);
    bindTiles(geo,this.data);
    bindTiles(this.clipped,this.flight);
    const material=new THREE.ShaderMaterial({
      uniforms, side:THREE.DoubleSide,
      defines:biome==='day'?{SUNLIT:1}:{},
      vertexShader:`
        attribute vec4 clay,anchor,axes,corners;
        uniform vec3 eye;
        varying vec3 point, normalDir, terra;
        varying float visibility;
        void main(){
          vec2 uv=position.xy;
          float bend=corners.w+corners.x-corners.y-corners.z;
          // Turn the rolls on the second triangular face of a hip.
          bool turn=bend>0. && anchor.z>.5 && clay.w>.5;
          if(turn) {
            vec2 origin=vec2(mod(clay.x,8.),floor(clay.x/8.))/8.;
            uv=origin+(uv-origin).yx;
          }
          vec2 p=anchor.xy+4.*(uv.x*axes.xy+uv.y*axes.zw);
          // Match the source's alternating triangle diagonal even after
          // UV rotation, reflection or a single corner changing height.
          float diag=anchor.z>.5?min(uv.x,uv.y):max(0.,uv.x+uv.y-1.);
          vec2 grade=corners.yz-corners.xx;
          float h=corners.x+dot(grade,uv)+bend*diag;
          bool first=anchor.z>.5?uv.x<uv.y:uv.x+uv.y>1.;
          bool second=anchor.z>.5?uv.x>=uv.y:first;
          grade+=bend*vec2(first?1.:0.,second?1.:0.);
          float seed=fract(52.982*fract(clay.x*.06711+anchor.w));
          visibility=1.-smoothstep(30.,49.,length(vec3(p.x,h,p.y)-eye));
          float lift=position.z+seed*.008;
          if(bend>0. && anchor.z>.5) lift+=.075*max(0.,1.-23.*abs(uv.x-uv.y));
          point=vec3(p.x,h+mix(-.032,lift,visibility),p.y);
          vec2 slope=grade*.25+(turn?vec2(.092,clay.z):vec2(clay.z,.092));
          slope=axes.xy*slope.x+axes.zw*slope.y;
          normalDir=normalize(vec3(-slope.x,1.,-slope.y));
          terra=mix(vec3(.545,.206,.132),vec3(.941,.567,.34),seed)*clay.y;
          gl_Position=projectionMatrix*viewMatrix*vec4(point,1.);
        }`,
      fragmentShader:`
        varying vec3 point, normalDir, terra;
        varying float visibility;
        uniform vec3 eye, fogColor, sunDir;
        uniform float fogDensity;
        uniform sampler2D lightField, erosion;
        uniform highp sampler2DArray landscape;
        ${spellLightUniformsGlsl}
        void main(){
          vec4 light=texture2D(lightField,point.xz/1024.+.5/256.);
          vec2 p=point.xz+point.y*vec2(.3125,.625);
          vec4 patina=texture2D(erosion,p*.25);
          vec4 sand=texture2D(erosion,p*1.75);
          vec4 clay=texture(landscape,vec3(p*.5,2.));
          vec4 dust=texture(landscape,vec3(p*.125,2.));
          vec3 n=normalize(normalDir+.38*(sand.gba-.5)+.41*vec3(clay.x-.5,0.,clay.y-.5));
          vec3 view=normalize(eye-point);
          float key=max(0.,dot(n,sunDir));
          float reflectance=pow(max(0.,dot(n,normalize(view+sunDir))),16.);
          #ifdef SUNLIT
            vec3 fill=vec3(.78,.817,.88)*(.7+.3*light.r)+vec3(.22,.13,.08)*light.g;
            float grazing=pow(1.-min(1.,abs(dot(view,n))),2.);
            vec3 tint=fill+vec3(.62,.38,.16)*grazing*smoothstep(.2,1.,dot(sunDir,-view))+vec3(1.08,.69,.35)*key;
            vec3 sheen=vec3(1.,.72,.43)*(.37*reflectance+.104*pow(max(0.,1.-abs(dot(view,n))),3.));
          #else
            vec3 tint=vec3(.14,.24,.41)+vec3(.32,.44,.65)*key+vec3(.82,.34,.08)*light.a;
            vec3 sheen=vec3(.09,.16,.22)*reflectance;
          #endif
          for(int i=0;i<4;i++){
            if(i>=activeLights) break;
            vec3 delta=spellLightPos[i]-point;
            tint+=spellLightColor[i]*max(0.,dot(n,normalize(delta)))/(1.+.005*dot(delta,delta));
          }
          float weathering=smoothstep(.58,.78,patina.b+.35*(sand.a-.5));
          vec3 pigment=mix(terra,vec3(.46,.408,.304),.73*weathering);
          pigment*=.97+.62*(clay.b-.5)+.5*(dust.b-.5)+.32*(dust.a-.78);
          pigment*=.91+.47*(sand.a-.5)+.38*(patina.a-.5)+.19*patina.g;
          float haze=length(eye-point)*fogDensity;
          gl_FragColor=vec4(mix(pigment*tint+sheen*.75,fogColor,1.-exp(-haze*haze)),1.);
        }`,
    });
    this.mesh=new THREE.Mesh(geo,material);
    this.mesh.name='Terracotta';
    this.mesh.frustumCulled=false;
  }

  add(x:number,z:number,ux:number,uz:number,vx:number,vz:number,
    h00:number,h10:number,h01:number,h11:number) {
    const g=this.mesh.geometry;
    // Some banks reuse the roof paint on almost vertical ramparts.
    if(g.instanceCount>=LIMIT || Math.max(h00,h10,h01,h11)-Math.min(h00,h10,h01,h11)>12) return;
    const seed=((x&255)*193+(z&255)*71)%1021;
    this.data.array.set([4*x,4*z,1-((x+z)&1),seed/1021,ux,uz,vx,vz,
      h00*.5,h10*.5,h01*.5,h11*.5],12*g.instanceCount++);
  }

  publish() {
    const count=this.mesh.geometry.instanceCount;
    this.mesh.visible=count>0;
    this.data.clearUpdateRanges();
    if(!count) return;
    this.data.addUpdateRange(0,count*12);
    this.data.needsUpdate=true;
  }

  // A single roof cell contains 3,072 triangles. Clip its conservative
  // footprint before the main draw. Keep the complete source batch available
  // for reflection and light cameras, which can see behind the player.
  selectFlight(camera: THREE.PerspectiveCamera) {
    if (!this.mesh.visible) return;
    this.clip.setFromProjectionMatrix(this.projection.multiplyMatrices(camera.projectionMatrix,camera.matrixWorldInverse));
    const from=this.data.array, to=this.flight.array;
    let visible=0, changed=false;
    for (let i=0;i<this.all.instanceCount*12;i+=12) {
      const x=from[i]!+2*(from[i+4]!+from[i+6]!);
      const z=from[i+1]!+2*(from[i+5]!+from[i+7]!);
      const a=from[i+8]!, b=from[i+9]!, c=from[i+10]!, d=from[i+11]!;
      this.box.min.set(x-2.01,Math.min(a,b,c,d)-.05,z-2.01);
      this.box.max.set(x+2.01,Math.max(a,b,c,d)+.26,z+2.01);
      if (!this.clip.intersectsBox(this.box)) continue;
      const base=12*visible++;
      for(let j=0;j<12;j++) {
        if (to[base+j]===from[i+j]) continue;
        to[base+j]=from[i+j]!;
        changed=true;
      }
    }
    this.clipped.instanceCount=visible;
    this.mesh.geometry=this.clipped;
    this.mesh.visible=visible>0;
    if (changed) {
      this.flight.clearUpdateRanges();
      this.flight.addUpdateRange(0,visible*12);
      this.flight.needsUpdate=true;
    }
  }

  restoreBatch() {
    this.mesh.geometry=this.all;
    this.mesh.visible=this.all.instanceCount>0;
  }

  releaseFlightBuffer() { this.clipped.dispose(); }

  dispose() {
    this.releaseFlightBuffer();
    this.all.dispose();
    this.mesh.material.dispose();
  }
}
