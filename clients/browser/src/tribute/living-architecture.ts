import { HouseCollapse } from './house-collapse';
import { Fracture } from './fracture';
import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldAssetManifest } from '../original-world-data';
import { batch, publish } from './architectural-batch';
import { LivingEdges } from './living-edges';
import { LivingRoofs } from './living-roofs';
import { masonry as stone, openings, wallDamage } from './building-materials';
import type { BiomeId } from './atmosphere';
import { spellLightUniformsGlsl } from './world-lighting';

type Groups = WorldAssetManifest['terrain']['uv_groups'];
const PARTS = 4096, CARVINGS = 8192, CHIPS = 192;
const address = (x: number, z: number) => (x&255) | ((z&255)<<8);
const scan = Array.from({length:49*49}, (_,i) => ({x:i%49-24,z:Math.floor(i/49)-24}))
  .filter(p => p.x*p.x+p.z*p.z<=24*24)
  .sort((a,b) => a.x*a.x+a.z*a.z-b.x*b.x-b.z*b.z);

/** Trim uses the same origin and UV axes as its source face. Only planar
 * fronts get projecting pieces. A collapsed corner keeps its painted detail. */
export class LivingArchitecture {
  readonly group = new THREE.Group();
  private readonly edges: LivingEdges;
  readonly roofs: LivingRoofs;
  private readonly trim: THREE.InstancedMesh;
  private readonly carvings: THREE.InstancedMesh;
  private readonly chord=new THREE.Vector3();
  private readonly radial=new THREE.Vector3();
  readonly houses: HouseCollapse;
  readonly fracture: Fracture;
  private readonly rubble: THREE.InstancedMesh;
  private readonly particles = Array.from({length:CHIPS}, () => ({
    p:new THREE.Vector3(), v:new THREE.Vector3(), life:0, seed:0, clay:false,
  }));
  onBreak?: (x:number,y:number,z:number,collapse:boolean)=>void;
  private cursor = 0;
  private sx = Infinity;
  private sz = Infinity;
  private stale = true;
  private readonly matrix = new THREE.Matrix4();
  private readonly tint = new THREE.Color();
  private readonly origin = new THREE.Vector3();
  private readonly along = new THREE.Vector3();
  private readonly down = new THREE.Vector3();
  private readonly out = new THREE.Vector3();
  private readonly pose = new THREE.Object3D();

  private readonly biome: BiomeId;
  private readonly groups: Groups;

  constructor(biome: BiomeId, groups: Groups,
    uniforms: THREE.ShaderMaterial['uniforms']) {
    this.biome = biome;
    this.groups = groups;
    const material = new THREE.ShaderMaterial({
      uniforms, side:THREE.DoubleSide,
      defines:biome==='day' ? { SUNLIT:1 } : {},
      vertexShader:`
        varying vec3 pigment, point, direction;
        varying vec2 face;
        void main(){
          vec4 p=instanceMatrix*vec4(position,1.);
          point=p.xyz;
          direction=normalize(transpose(inverse(mat3(instanceMatrix)))*normal);
          pigment=instanceColor; face=uv;
          gl_Position=projectionMatrix*viewMatrix*p;
        }`,
      fragmentShader:`
        varying vec3 pigment, point, direction;
        varying vec2 face;
        uniform vec3 eye, fogColor, sunDir;
        uniform float fogDensity;
        uniform sampler2D lightField;
        uniform highp sampler2DArray landscape;
        ${spellLightUniformsGlsl}
        void main(){
          vec2 poresUv=point.xz+point.y*vec2(.375,.625);
          vec4 pores=texture(landscape,vec3(poresUv*.5,2.));
          vec2 border=min(face,1.-face);
          float lip=smoothstep(.0,.065,min(border.x,border.y)+.03*(pores.b-.5));
          vec3 n=normalize(direction+vec3(pores.rg-.5,pores.g-.5)*.37);
          vec4 light=texture2D(lightField,point.xz/1024.+.5/256.);
          float key=max(dot(n,sunDir),0.);
          #ifdef SUNLIT
            vec3 tint=vec3(.72,.72,.77)*(.81+.19*light.r)+vec3(.83,.51,.25)*key;
          #else
            vec3 tint=vec3(.14,.21,.35)+vec3(.25,.32,.42)*key+vec3(.84,.32,.07)*light.a;
          #endif
          tint*=(.94+.25*n.y)*(.66+.34*lip)*(.42+.71*pores.b+.27*pores.a);
          for(int i=0;i<4;i++){
            if (i>=activeLights) break;
            vec3 delta=spellLightPos[i]-point;
            tint+=spellLightColor[i]*max(0.,dot(n,normalize(delta)))/(1.+.005*dot(delta,delta));
          }
          float haze=length(eye-point)*fogDensity;
          gl_FragColor=vec4(mix(pigment*tint,fogColor,1.-exp(-haze*haze)),1.);
        }`,
    });
    this.trim = batch(new THREE.BoxGeometry(),material,PARTS);
    this.carvings = batch(new THREE.BoxGeometry(),material,CARVINGS);
    this.rubble = batch(new THREE.DodecahedronGeometry(.5),material,CHIPS);
    this.edges=new LivingEdges(biome,uniforms);
    this.roofs=new LivingRoofs(biome,uniforms);
    // Fallen panels sample the same painted layers as the intact walls.
    // The two half-panels keep their original course, pane and shutter.
    const panel=new THREE.ShaderMaterial({
      uniforms, side:THREE.DoubleSide,
      vertexShader:`
        varying vec3 sheet, point, direction;
        varying float front, collapse;
        void main(){
          vec4 p=instanceMatrix*vec4(position,1.);
          point=p.xyz;
          direction=normalize(transpose(inverse(mat3(instanceMatrix)))*normal);
          sheet=vec3(.5+(uv.x-.5)*instanceColor.z,(floor(instanceColor.y)+1.-uv.y)*.5,instanceColor.x);
          front=normal.z;
          collapse=fract(instanceColor.y)/.75;
          gl_Position=projectionMatrix*viewMatrix*p;
        }`,
      fragmentShader:`
        uniform highp sampler2DArray facadePaint;
        uniform vec3 eye, sunDir, fogColor;
        uniform float fogDensity;
        varying vec3 sheet, point, direction;
        varying float front, collapse;
        ${spellLightUniformsGlsl}
        void main(){
          vec4 paint=texture(facadePaint,sheet);
          vec3 body=front>.5 ? paint.rgb : vec3(.43,.31,.23);
          if(sheet.z<.5)body=mix(body,vec3(.58,.22,.095),front>.5?.22:.57);
          vec3 light=${biome==='day'?'vec3(.52,.49,.47)':'vec3(.14,.21,.35)'};
          light+=vec3(.63,.51,.37)*max(0.,dot(sunDir,direction));
          light+=vec3(.17,.18,.21)*(.65+.35*direction.y);
          for(int i=0;i<4;i++){
            if(i>=activeLights)break;
            vec3 delta=spellLightPos[i]-point;
            light+=spellLightColor[i]*max(0.,dot(direction,normalize(delta)))/(1.+.005*dot(delta,delta));
          }
          float fog=length(eye-point)*fogDensity;
          // Distinct shutters die at different times as the joists fail.
          float pane=step(.51,sheet.x)+2.*step(.46,sheet.y);
          float end=.31+.54*fract(.38*sheet.z+.73*pane);
          float glow=paint.a*step(.5,front)*(1.-smoothstep(end-.22,end,collapse));
          body*=1.-.84*paint.a*smoothstep(end-.21,end,collapse);
          vec3 lit=body*light+vec3(1.26,.49,.055)*glow;
          gl_FragColor=vec4(mix(fogColor,lit,exp(-fog*fog)),1.);
        }`,
    });
    this.fracture=new Fracture(material,panel);
    this.houses=new HouseCollapse(material,panel,biome,groups,this.fracture);
    this.group.add(this.trim,this.rubble,this.roofs.mesh,this.carvings,this.edges.group,
      this.fracture.blocks,this.fracture.rocks,this.fracture.panels,this.houses.pieces,this.houses.skins);
  }

  private ledge(u: number,v: number,width: number,height: number,depth: number,color: number) {
    const mesh=this.trim;
    if (mesh.count>=PARTS) return;
    const p=this.pose.position.copy(this.origin).addScaledVector(this.along,u)
      .addScaledVector(this.down,v).addScaledVector(this.out,depth*.45);
    this.matrix.makeBasis(this.along,this.down,this.out).scale(this.pose.scale.set(width,height,depth)).setPosition(p);
    mesh.setMatrixAt(mesh.count,this.matrix);
    mesh.setColorAt(mesh.count++,this.tint.setHex(color,THREE.LinearSRGBColorSpace));
  }

  // Project the blocks onto the actual inclined panel. Both axes are in
  // native paint coordinates so even a mirrored, very tall door keeps its
  // original opening. The depth is in world units.
  private stone(u:number,v:number,du:number,dv:number,ru:number,rv:number,depth:number,color:number) {
    const mesh=this.carvings;
    if(mesh.count>=CARVINGS) return;
    const p=this.pose.position.copy(this.origin).addScaledVector(this.along,u)
      .addScaledVector(this.down,v).addScaledVector(this.out,depth*.44);
    this.chord.copy(this.along).multiplyScalar(du).addScaledVector(this.down,dv);
    this.radial.copy(this.along).multiplyScalar(ru).addScaledVector(this.down,rv);
    this.matrix.makeBasis(this.chord,this.radial,this.out).scale(this.pose.scale.set(1,1,depth)).setPosition(p);
    mesh.setMatrixAt(mesh.count,this.matrix);
    mesh.setColorAt(mesh.count++,this.tint.setHex(color,THREE.LinearSRGBColorSpace));
  }

  private arch(u:number,top:number,width:number,bottom:number,door=false) {
    const r=width*.5, rise=Math.min(r*.65,(bottom-top)*.49);
    const spring=top+rise, blocks=door?7:5;
    const breadth=door?1.46:1.04, height=door?.7:.49;
    for(const side of [-1,1]){
      const edge=u+side*(r+breadth*.5);
      this.stone(edge,(spring+bottom)*.5,breadth,0,0,bottom-spring,door?.46:.32,0xeac59b);
      this.stone(edge-side*breadth*.47,(spring+bottom)*.5,.26,0,0,bottom-spring,.19,0x774930);
      this.stone(edge,spring,breadth+.68,0,0,.31,.48,0xb77e47);
      // The two arcs use the same implicit equation as the glass mask.
      let x=r+breadth*.5,y=0;
      for(let j=1;j<=blocks;j++){
        const theta=Math.acos(.3/1.3)*j/blocks;
        const nextX=(1.3*Math.cos(theta)-.3)*(r+breadth*.5);
        const nextY=Math.sin(theta)*1.3/Math.sqrt(1.6)*(rise+height*.5);
        this.stone(u+side*(x+nextX)*.5,spring-(y+nextY)*.5,
          side*(nextX-x)*1.07,(y-nextY)*1.07,side*breadth*Math.cos(theta),-height*Math.sin(theta),
          (door?.44:.34)+.018*(j%2),j%2 ? 0xd39c6a : 0xf2d5a9);
        x=nextX; y=nextY;
      }
    }
    this.stone(u,top-height*.5,1.22,0,0,height+.27,door?.56:.43,0xffcb77);
  }

  // A shaded timber screen breaks up the unlit street panels. Keep the
  // folded corner blank and use the existing trim and carving batches.
  private screen(accent:number, close:boolean) {
    this.ledge(16,21,13,7,.11,0x392426);
    this.sill(16,24.5,13);
    for (const x of [9.5,16,22.5]) this.ledge(x,21,1,7,.21,0x99532e);
    this.ledge(16,17.4,15,.58,.38,accent);
    this.ledge(16,17,16,.28,.45,0xc78949);
    if (close) {
      for (let j=0;j<8;j++) this.stone(16,18.15+j*.8,12.4,0,0,.42,.16,j%2 ? 0xac6b3d : 0x985733);
      for (const x of [10,22]) this.stone(x,17.96,1.5,0,0,.63,.33,0xe9af5e);
    }
  }

  private sill(u:number, bottom:number, width:number) {
    this.ledge(u,bottom+.26,width+3,.52,.31,0xf0d3a4);
    this.ledge(u,bottom+.65,width+1.9,.27,.19,0xa46e40);
  }

  private belt(width:number) {
    this.ledge(width*.5,14.55,width,.44,.17,0xc89b71);
  }

  private inlay(width:number, accent:number) {
    this.stone(width*.5,14.18,width,0,0,.27,.242,0xe4b57e);
    this.stone(width*.5,14.96,width,0,0,.32,.204,0x544231);
    for(let i=2;i<width-1;i+=4) this.stone(i,14.55,.77,.32,-.77,.32,.233,accent);
  }

  private place(planes: TerrainPlanes,x: number,z: number) {
    const at=address(x,z), source=planes.types[at]!;
    const damage=wallDamage(source), tile=damage ? 26 : source;
    if (tile<21 || tile>27) return;
    if(tile<=22)this.houses.scan(at,planes);
    if (tile<=22 || tile===27) this.edges.fit(planes,x,z);

    if (tile<=22 && (x-this.sx)**2+(z-this.sz)**2>16*16) return;
    const group=this.groups[(planes.angles[at]!>>4)&7]!;
    const [a,b,c] = group;
    const ux=b![0]!-a![0]!, uz=c![0]!-a![0]!, vx=a![1]!-b![1]!, vz=a![1]!-c![1]!;
    const ox=x-ux*a![0]!-vx*(1-a![1]!), oz=z-uz*a![0]!-vz*(1-a![1]!);
    const h=planes.heights, top=h[address(ox,oz)]!, bottom=h[address(ox+vx,oz+vz)]!;
    if(tile<=22) {
      this.roofs.add(ox,oz,ux,uz,vx,vz,top,h[address(ox+ux,oz+uz)]!,bottom,h[address(ox+ux+vx,oz+uz+vz)]!);
      return;
    }
    const corner=tile===27;
    if (top-bottom<8 || h[address(ox+ux,oz+uz)]!==(corner?bottom:top) ||
        h[address(ox+ux+vx,oz+uz+vz)]!==bottom || (corner && ((ox+oz)&1))) return;
    this.origin.set(ox*4,top*.5,oz*4);
    this.along.set(4*ux,0,4*uz).divideScalar(32);
    this.down.set(4*vx,(bottom-top)*.5,4*vz).divideScalar(32);
    this.out.crossVectors(this.along,this.down).normalize();
    if (this.out.y<0) this.out.negate();
    // Stable ceramic colours follow the wall through sector changes and wrapping.
    const kiln = Math.imul(at ^ (at >> 5), 0x9e3779b1) >>> 30;
    const accent = kiln===0 ? 0x327c91 : kiln===1 ? 0xb0633a : kiln===2 ? 0x50969a : 0x487b64;
    const close=(x-this.sx)**2+(z-this.sz)**2<=14*14;
    if (corner) {
      // Follow the same UV fold as the plaster on the return. The belt
      // and tile border stop at the stone bond on each side of the hip.
      for (let face=0;face<2;face++){
        if (face) {
          this.along.set(4*vx,0,4*vz).divideScalar(32);
          this.down.set(4*ux,(bottom-top)*.5,4*uz).divideScalar(32);
          this.out.crossVectors(this.along,this.down).normalize();
          if(this.out.y<0)this.out.negate();
        }
        this.belt(13.8);
        if(close)this.inlay(13.8,accent);
        if(!face) {
          for(const [u,t,w,b] of openings(this.biome,tile)){
            if(close) this.arch(u,t,w,b);
            this.sill(u,b,w);
          }
        }
      }
      return;
    }
    // A tiled drip edge with timber corbels, a brass fillet and a stone belt.
    this.ledge(16,.43,32,.76,.36,0xb56944);
    this.ledge(16,2.25,32,.25,.19,0xffca74);
    this.belt(32);
    for (const u of [4,16,28]) this.ledge(u,2.58,1.8,.51,.24,0x78432b);
    if(close) {
      // Rafter ends, a cut-stone string course and a narrow tiled frieze.
      for(let i=1;i<32;i+=2) this.stone(i,.91,1.02,0,0,.52,.29,0x865132);
      this.inlay(32,accent);
    }
    if (damage) {
      if (this.biome!=='cave') {
        this.sill(16,24.5,13);
        for(const x of [9.5,22.5]) this.ledge(x,21,1,7,.21,0x673821);
        for(let j=0;j<8;j++) {
          const length=6.3-damage*(1.1+.72*Math.sin(1.7*j));
          for(const side of [-1,1]) this.stone(16+side*(6-length/2),18.15+j*.8,length,
            side*.17*damage*Math.cos(j*31+side*17),0,.42,.16,j%2 ? 0x693c28 : 0x855135);
        }
      }
      return;
    }
    if (tile===26 && this.biome!=='cave') this.screen(accent,close);
    for (const [u,top,width,bottom,door] of openings(this.biome,tile)) {
      if(close) this.arch(u,top,width,bottom,door);
      if (door) {
        if(close && this.biome!=='cave') {
          // A tiled canopy carried by two timber brackets, and a worn step.
          this.ledge(u,top-1.41,width+3.2,.83,.88,accent);
          this.ledge(u,top-.94,width+3.6,.32,.92,0xc99b66);
          this.ledge(u,bottom-.37,width+1.57,.74,.49,0xa68b73);
          for(const side of [-1,1])
            this.ledge(u+side*(width*.5+.69),top-.19,1.01,1.97,.56,0x673d27);
        }
        for (const sign of [-1,1]) {
          const edge = u+sign*(width*.5+.72);
          this.ledge(edge,(top+bottom)*.5+1.55,1.48,bottom-top-3.1,.24,0xe7c697);
          this.ledge(edge,top+3.23,2.22,.64,.34,0xc78d51);
          this.ledge(edge,bottom-.83,2.45,1.66,.36,0xa7866a);
        }
      } else {
        this.sill(u,bottom,width);
      }
    }
  }

  private unseat(i:number,p:TerrainPlanes) {
    const tile=p.types[i]!, x=i&255,z=i>>8;
    const seed=(Math.imul(i+17,0x9e3779b1)>>>0)/4294967296;
    const px=x*4+2,pz=z*4+2,h=terrainHeight(p,px,pz);
    if((tile<13 && !wallDamage(tile)) || tile===27){
      for(let j=0;j<4;j++){
        const a=seed*17+j*1.57;
        this.fracture.throw(px+Math.cos(a),h+.7,pz+Math.sin(a),'stone',1+seed,
          seed,3*Math.cos(a),3+j,3*Math.sin(a),9+seed*4);
      }
      return;
    }
    const group=this.groups[(p.angles[i]!>>4)&7]!;
    const point=(u:number,v:number,target:THREE.Vector3)=>{
      const k=group.findIndex(pair=>pair[0]===u && pair[1]===v);
      const a=x+(k&1),b=z+(k>>1);
      return target.set(a*4,p.heights[address(a,b)]!*.5,b*4);
    };
    point(0,1,this.origin);
    point(1,1,this.along).sub(this.origin);
    point(0,0,this.down).sub(this.origin);
    const layer=tile<13 ? tile-4 : Math.max(0,tile-22);
    this.fracture.detach(this.origin,this.along,this.down,layer,seed);
    if(!layer || openings(this.biome,tile).some(o=>o[4]))
      this.fracture.throw(px,h+.3,pz,'wood',2.3,seed,seed*3-1,4,seed*2-1,6);
  }

  // Reuse the terrain owner's diff. A shade update or a distant edit does
  // not require a new instance buffer. Damage and removal are distinct.
  change(i: number, previous: TerrainPlanes, planes: TerrainPlanes) {
    const x=i&255,z=i>>8;
    const dx=wrappedDelta(x,this.sx,256), dz=wrappedDelta(z,this.sz,256);
    if(!Number.isFinite(dx+dz) || dx*dx+dz*dz>38*38)return;
    const loss = previous.heights[i]!-planes.heights[i]!;
    const old=previous.types[i]!, tile=planes.types[i]!;
    // Only the tile and its eight neighbours can supply a vertex or
    // ridge test for an existing panel. An earthquake can continue
    // crossing open ground long after the last building is gone.
    if(!this.stale&&Math.abs(dx)<=26&&Math.abs(dz)<=26){
      this.stale=stone(old)||stone(tile);
      if(loss)for(let z0=z-1;z0<=z+1&&!this.stale;z0++)for(let x0=x-1;x0<=x+1;x0++){
        const id=address(x0,z0);
        if(stone(previous.types[id]!)||stone(planes.types[id]!)){this.stale=true;break;}
      }
    }

    // A disappearing material often precedes the drop in height by a
    // revision. Capture its UVs now. Tremor can move intact walls up/down.
    if(stone(old) && !stone(tile)){
      if(this.houses.remove(i,previous,planes))return;
      this.unseat(i,previous);
    }
    if(!stone(old)&&stone(tile))this.houses.rebuild(i);
    const building=(planes.angles[i]! & 128)!==0;
    if(((building && loss<0) || (!stone(old) && stone(tile))) && this.rising<8){
      this.rising++;
      const seed=(Math.imul(i*13+planes.heights[i]!,0x9e3779b1)>>>0)/4294967296;
      const a=seed*6.283, u=Math.cos(a),v=Math.sin(a);
      const px=x*4+2+u*2,pz=z*4+2+v*2, h=terrainHeight(planes,px,pz);
      const wet=this.fracture.vfx?.liquidAt(planes,px,pz)??false;
      this.fracture.vfx?.debrisContact(planes,px,h,pz,wet?.49:1.31,wet);
      this.fracture.throw(px,h+.24,pz,'earth',.17+.27*seed,seed,u*3,2.4+seed*3,v*3,1.7);
    }
    const hit=wallDamage(planes.types[i]!)>0 && previous.types[i]!==planes.types[i];
    if (!hit && (loss<6 || (stone(old) && stone(tile)))) return;
    if (!stone(old) && !stone(previous.types[address(x-1,z)]!) && !stone(previous.types[address(x,z-1)]!) &&
        !stone(previous.types[address(x-1,z-1)]!)) return;
    const px=x*4+(hit?2:0), pz=z*4+(hit?2:0);
    if(hit)this.fracture.throw(px,terrainHeight(planes,px,pz)+.4,pz,'plaster',.8,.57,.9,4,-1.4);
    this.onBreak?.(px,terrainHeight(planes,px,pz),pz,!hit);
    for (let j=0;j<5;j++) {
      const chip=this.particles[this.cursor++%CHIPS]!;
      const seed=(Math.imul(i*7+j+1,0x9e3779b1)>>>0)/4294967296;
      const angle=seed*Math.PI*2;
      chip.seed=seed;
      chip.life=hit ? 2+seed : 13+seed*5;
      chip.clay=old===21 || old===22;
      chip.p.set(x*4,previous.heights[i]!*.5,z*4);
      if(hit) chip.p.set(x*4+2,terrainHeight(planes,x*4+2,z*4+2)+.5,z*4+2);
      chip.v.set(Math.cos(angle)*(2+j),2+seed*6,Math.sin(angle)*(2+j));
    }
  }

  private rising=0;

  reset() {
    this.houses.reset();
    this.fracture.reset();
    this.rising=0;
    for (const chip of this.particles) chip.life=0;
    this.cursor=0;
    this.rubble.count=0;
    this.stale=true;
  }

  update(dt: number, eye: THREE.Vector3, planes: TerrainPlanes) {
    const sx=Math.floor(eye.x/16)*4+2, sz=Math.floor(eye.z/16)*4+2;
    if (this.stale || sx!==this.sx || sz!==this.sz) {
      this.sx=sx; this.sz=sz; this.stale=false;
      this.edges.clear();
      this.carvings.count=0;
      this.trim.count=0;
      this.roofs.mesh.geometry.instanceCount=0;
      for (const cell of scan) {
        if (this.trim.count===PARTS) break;
        this.place(planes,sx+cell.x,sz+cell.z);
      }
      publish(this.trim);
      publish(this.carvings);
      this.roofs.publish();
      this.houses.plan(planes);
      this.edges.publish();
    }else if(dt>0&&dt<.026)this.houses.prepare();
    this.rising=0;
    this.houses.update(dt,eye,planes);
    this.fracture.update(dt,eye,planes);
    if (!this.cursor) return;
    const step=Math.min(dt,.05), mesh=this.rubble;
    mesh.count=0;
    for (const chip of this.particles) {
      if (chip.life<=0 || (chip.life-=step)<=0) continue;
      const {p,v,seed}=chip;
      v.y-=27*step;
      p.addScaledVector(v,step);
      const floor=terrainHeight(planes,p.x,p.z);
      if (p.y<=floor) {
        if (floor<.1 && this.fracture.vfx?.liquidAt(planes,p.x,p.z)) {
          if(seed>.8)this.fracture.vfx.debrisContact(planes,p.x,.24,p.z,.42,true);
          chip.life=0;continue;
        }
        p.y=floor;
        // Broad clay fragments lose more energy on the first bounce.
        // Tangential momentum decays continuously after settling.
        const drag=v.y< -1 ? (chip.clay ? .41 : .61) : Math.exp(-step*9);
        v.multiplyScalar(drag);
        v.y=v.y< -1 ? -v.y*.48 : 0;
      }
      const pose=this.pose, scale=(.18+.49*seed)*Math.min(1,chip.life*2);
      pose.position.set(eye.x+wrappedDelta(p.x,eye.x),p.y+.08,eye.z+wrappedDelta(p.z,eye.z));
      pose.rotation.set(2*seed+(p.y-floor)*.59,seed*51,seed);
      pose.scale.set(scale,scale*(chip.clay ? .28 : .73),scale*.65);
      pose.updateMatrix();
      mesh.setMatrixAt(mesh.count,pose.matrix);
      mesh.setColorAt(mesh.count++,this.tint.setHex(chip.clay?0xb96743:0xdcb488,THREE.LinearSRGBColorSpace));
    }
    if (!mesh.count) this.cursor=0;
    publish(mesh);
  }

  dispose() {
    this.houses.dispose();
    this.fracture.dispose();
    this.edges.dispose();
    this.roofs.dispose();
    for (const mesh of [this.rubble,this.trim,this.carvings]) { mesh.dispose(); mesh.geometry.dispose(); }
    (this.trim.material as THREE.ShaderMaterial).dispose();
  }
}
