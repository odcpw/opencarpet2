import * as THREE from 'three';
import { plantLightGlsl, singeGlsl } from './plant-light';
import { plantWindGlsl } from './wind';
import { reflectiveMaterial, terrainHeight, type TerrainPlanes } from '../original-world-data';
import { TRIBUTE_FLORA_LAYER } from './flora';
import { cell, colony, dampMargin } from './living-habitat';
import type { RealmGround } from './realm-ground';
import { fieldPlants, ESPARTO, ROCKROSE, BRUSH, COTTON, DRY_REED, HEATHER, FERN, KNAPWEED, REED, SEDGE, UMBEL } from './field-plants';
import { hash } from './scenery-shape';

const CAPACITY=3072, STRIDE=10;
const REACH=64, SECTOR_MARGIN=14;
const TURN=2*Math.PI;

// Four independently pitched fans. Curvature keeps the fronds legible in
// plan as well as from under the tree. The first row sits on the root.
function fans(): THREE.InstancedBufferGeometry {
  const geometry=new THREE.InstancedBufferGeometry();
  const position:number[]=[], uv:number[]=[], faces:number[]=[];
  for(let i=0; i<4; i++) {
    const theta=i*2.39996;
    const height=.73+.32*hash(i+1748);
    for(let row=0; row<=3; row++) {
      const t=row/3, first=position.length/3;
      for (const side of [-1,1]) {
        const width=.47*side;
        position.push(width*Math.cos(theta),t*height,width*Math.sin(theta));
        uv.push((side+1)*.5,t);
      }
      if(row>0) faces.push(first-2,first-1,first,first,first-1,first+1);
    }
  }
  geometry.setAttribute('position',new THREE.Float32BufferAttribute(position,3));
  geometry.setAttribute('uv',new THREE.Float32BufferAttribute(uv,2));
  geometry.setIndex(faces);
  geometry.instanceCount=0;
  return geometry;
}

export class LivingUnderstory {
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry,THREE.ShaderMaterial>;
  private readonly placements = new THREE.InstancedInterleavedBuffer(new Float32Array(CAPACITY*STRIDE),STRIDE)
    .setUsage(THREE.DynamicDrawUsage);
  private fields=0;
  private changed=false;

  private readonly ground?: RealmGround;

  constructor(uniforms:THREE.ShaderMaterial['uniforms'], ground?:RealmGround) {
    this.ground=ground;
    const geometry=fans();
    geometry.setAttribute('plant',new THREE.InterleavedBufferAttribute(this.placements,4,0));
    geometry.setAttribute('habit',new THREE.InterleavedBufferAttribute(this.placements,4,4));
    geometry.setAttribute('grade',new THREE.InterleavedBufferAttribute(this.placements,2,8));
    const material=new THREE.ShaderMaterial({
      uniforms:{...uniforms,plants:{value:fieldPlants(!!ground)}},
      defines:ground ? { REALM_GROUND: 1 } : {},
      side:THREE.DoubleSide,
      vertexShader:`
        ${plantLightGlsl}
        ${singeGlsl}
        attribute vec4 plant,habit;
        attribute vec2 grade;
        uniform vec3 sunDir,eye,ambient;
        uniform sampler2D lightField;
        uniform bool hasLight;
        ${plantWindGlsl}
        varying vec3 pigment,leaf;
        void main(){
          vec3 root=plant.xyz;
          float d=distance(root,eye);
          float t=uv.y;
          float scale=plant.w*(1.-smoothstep(39.,${REACH}.0,d));
          bool reed=habit.z==${REED}. || habit.z==${DRY_REED}.;
          bool frond=habit.z==${FERN}.;
          bool flower=habit.z==${UMBEL}. || habit.z==${KNAPWEED}.;
          bool woody=habit.z==${HEATHER}. || habit.z==${BRUSH}. || habit.z==${ROCKROSE}.;
          vec2 forward=vec2(position.z,-position.x)*(uv.x*2.-1.)*2.;
          float spread=frond ? t : .06+(reed ? .19 : .29)*t*t;
          float reach=frond ? position.y*(1.53-1.06*t) : position.y;
          vec2 side=position.xz*(frond ? .65 : reed ? .58 : flower ? .56 : .85);
          if (woody) side*=1.64;
          if (woody || habit.z==${COTTON}.) {
            // The lower fan bunches at the stem. Sink the first band
            // below fine relief and splay the upper shoots into the wind.
            side*=.44+.56*smoothstep(-.03,.47,t);
            reach-=.159*(1.-smoothstep(0.,.32,t));
          }
          if (reed) side*=.71+.29*smoothstep(.0,.4,t);
          vec2 xz=mat2(habit.x,habit.y,-habit.y,habit.x)*(side+spread*forward);
          // Seat both edges of the fan on the slope. Higher leaves grow
          // toward the light independently of the ground inclination.
          reach+=dot(grade,xz)*(1.-smoothstep(0.,.59,t));
          float burn=singe(root);
          scale*=1.-burn*(reed ? .57 : .86);
          vec3 world=root+scale*vec3(xz.x,reach,xz.y);
          vec4 sky=hasLight ? texture2D(lightField,root.xz/1024.+.5/256.) : vec4(1.);
          float gust=movingGust(root.xz,woody ? .46 : 1.);
          float bend=gust*(.43+.57*sky.r)*(woody ? .021 : frond ? .039 : .071);
          world.xz+=windDir*(bend*scale*t*t);
          float flatten;
          vec2 wash=downwash(root,flatten).xy;
          world.xz+=wash*scale*t*t*(woody ? .17 : .49);
          if(!woody) world.y-=.58*flatten*max(0.,world.y-root.y)*t;
          world.y-=.21*dot(wash,wash)*scale*t*t;
          world.y-=.47*bend*bend*scale*t*t*t;
          float rim=pow(max(0.,dot(normalize(root-eye),sunDir)),3.);
          vec3 key=vec3(.78,.81,.89)+vec3(.61,.43,.16)*rim;
          if(ambient.r<.25) {
            key=vec3(.233,.342,.45)+vec3(.148,.167,.226)*rim;
            if(woody) key=vec3(.412,.482,.637)+vec3(.271,.253,.369)*rim;
            key+=vec3(.59,.239,.061)*sky.a;
          }
          float through=sky.r*rim*t*t*(woody ? .13 : .29);
          key+=vec3(.86,1.,.36)*through*ambient.r;
          key+=passingLight(world);
          pigment=scorched(key*(.51+.55*sky.r)*(.55+.61*t)*habit.w,burn);
          leaf=vec3(uv,habit.z);
          gl_Position=projectionMatrix*viewMatrix*vec4(world,1.);
        }`,
      fragmentShader:`
        uniform highp sampler2DArray plants;
        varying vec3 pigment,leaf;
        void main(){
          vec4 s=texture(plants,vec3(leaf.xy,floor(leaf.z+.5)));
          if (s.a<.29) discard;
          vec3 color=pigment*s.rgb/s.a;
          if(floor(leaf.z+.5)==${HEATHER}. || floor(leaf.z+.5)==${COTTON}.) {
            float value=dot(color,vec3(.25,.61,.14));
            color=mix(color,vec3(.654,.896,1.28)*value,.42);
            color+=vec3(.039,.061,.088)*(1.-.42*leaf.y);
          }
          gl_FragColor=vec4(color,1.);
        }`,
    });
    this.mesh=new THREE.Mesh(geometry,material);
    this.mesh.name='Understory';
    this.mesh.layers.set(TRIBUTE_FLORA_LAYER);
    this.mesh.frustumCulled=false;
  }

  reset() {
    this.mesh.geometry.instanceCount=0;
  }

  private place(p:TerrainPlanes,x:number,y:number,z:number,height:number,kind:number,seed:number) {
    const g=this.mesh.geometry;
    if(g.instanceCount===CAPACITY) return;
    const a=TURN*hash(seed);
    const i=STRIDE*g.instanceCount++;
    const gradeX=2*(terrainHeight(p,x+.25,z)-terrainHeight(p,x-.25,z));
    const gradeZ=2*(terrainHeight(p,x,z+.25)-terrainHeight(p,x,z-.25));
    const store=this.placements.array;
    store[i]=x; store[i+1]=y-.068; store[i+2]=z; store[i+3]=height;
    store[i+4]=Math.cos(a); store[i+5]=Math.sin(a);
    store[i+6]=kind; store[i+7]=.8+.34*hash(seed+1);
    store[i+8]=gradeX; store[i+9]=gradeZ;
  }

  garden(p:TerrainPlanes,x:number,z:number,day:boolean) {
    const seed=cell(x,z)*67;
    // Leave the doorway and both crossing axes open.
    for(let j=0;j<4;j++) {
      const k=seed+11*j;
      if(hash(k)<.32) continue;
      const px=x*4+2+(j&1 ? 1 : -1)*(1.14+.54*hash(k+1));
      const pz=z*4+2+(j&2 ? 1 : -1)*(1.14+.54*hash(k+2));
      const kind=day ? (j&1 ? ROCKROSE : KNAPWEED) : (j&1 ? HEATHER : FERN);
      this.place(p,px,terrainHeight(p,px,pz),pz,.54+.55*hash(k+3),kind,k+4);
    }
  }

  scatter(planes:TerrainPlanes, water:Uint8Array|undefined, x:number, z:number,
          lo:number, hi:number, daylight:boolean, distance2:number,runoff?:Uint8Array,incident?:Uint8Array,volcanic=false) {
    if (distance2>(REACH+SECTOR_MARGIN)**2 || hi-lo>6) return;
    const id=cell(x,z), seed=id*43+59877, tile=planes.types[id]!;
    const wet=lo<4 && dampMargin(planes,water,x,z);
    const meadow=(tile===3 || (tile>34 && !reflectiveMaterial(tile))) && lo>1;
    const patch=colony(x,z,0x72a5);
    const seep=(runoff?.[4*id] ?? 0)/255;
    const bowl=(runoff?.[4*id+2] ?? 128)/255;
    const shelter=1-(incident?.[4*id] ?? 255)/255;
    const waterLight=(incident?.[4*id+2] ?? 0)/255;
    // The same incident light and drainage used by the ground shader.
    // Pools dry up on convex faces and scree. A little salt spray reaches
    // above the high water line, but reeds still require an actual shore.
    const spray=waterLight*Math.max(0,1-lo/12);
    const moisture=.55*seep+.6*(bowl-.5)+.52*shelter+spray-.04*(hi-lo);
    const porous=tile===2 || tile>=35;
    const dune=incident && lo<12 && spray>.042 && porous;
    const seepage=incident && porous && lo<130 && bowl>.54 && seep>.19 && moisture>.29;
    let count=7,species:number;
    if (volcanic) {
      // Only sheltered, cooled deposits support low pioneer plants.
      // Liquid in this biome is lava. Do not feed the riparian branch.
      if (!runoff || wet || waterLight>.02 || lo<12 || !meadow || patch<.6 ||
          !seepage || runoff[4*id+1]!>48 || hash(seed)>.26) return;
      species=HEATHER;
      count=2;
    } else if (wet) {
      if (patch<.28 || hash(seed)>.38+.72*patch) return;
      species=SEDGE;
      if(this.ground) count=5;
    } else if (this.ground) {
      const turf=this.ground.turf[tile]!;
      if (lo<2 || reflectiveMaterial(tile) || this.ground.snow[tile]!>.12 ||
          (runoff?.[4*id+1] ?? 0)>96) return;
      const scrub=colony(x,z,0x1aef)+.24*seep;
      if (seepage && patch>.35) {
        // Seasonal stream beds on porous, otherwise bare slopes. A broad
        // band of scrub surrounds the cooler roots in the channel.
        if (hash(seed)>.24+.76*patch) return;
        species=shelter>.39 ? FERN : daylight ?
          (moisture>.53 ? UMBEL : ROCKROSE) : moisture>.53 ? COTTON : HEATHER;
        count=3+Math.floor(patch*3);
      } else if (dune) {
        if (patch<.32 || hash(seed)>.72*patch+.31*spray) return;
        species=daylight ? (scrub>.66 ? ROCKROSE : ESPARTO) : HEATHER;
        count=3;
      } else {
        if (turf<.12 || patch<.34 || hash(seed)>patch*turf*(daylight ? .86 : .71)) return;
        if (incident && moisture>.38) {
          species=daylight ? (shelter>.27 ? FERN : UMBEL) : COTTON;
          count=3;
        } else if (incident && !daylight && hi>20) {
          species=HEATHER;
          count=3;
        } else {
          species=scrub<.52 ? ESPARTO : scrub>.72 && daylight ? ROCKROSE : BRUSH;
          count=species===ESPARTO ? 3 : 1;
        }
      }
    } else if (daylight) {
      if (!meadow || patch<.44 || hash(seed)>.8*patch) return;
      count=2+Math.floor(4*patch);
      species=colony(x,z,0x1aef)>.54 ? KNAPWEED : UMBEL;
    } else {
      // Silver seed heads occupy damp, shallow hollows. Heather prefers
      // the firmer heath above them. Keep scree and barren ridges open.
      if(!runoff || (!meadow && tile!==2) || lo<=3 || runoff[4*id+1]!>63) return;
      const hollow=runoff[4*id]!>105 && runoff[4*id+2]!>147 && hi-lo<=4;
      if(hollow) {
        if(patch<.32 || hash(seed)>.83) return;
        species=COTTON;
        count=3;
      } else {
        if(hi<21 || patch<.51 || hash(seed)>patch*.82) return;
        species=HEATHER;
        count=3+Math.floor(patch*4);
      }
    }
    for(let i=0; i<count; i++) {
      const key=seed+6*i;
      const wx=4*x+.29+3.42*hash(key+1), wz=4*z+.29+3.42*hash(key+2);
      const y=terrainHeight(planes,wx,wz);
      // Follow local elevation within a mixed bank, even across its diagonal.
      if (y<.31 || (wet && y>2.75)) continue;
      const reed=hash(key+43)<.46-.28*shelter ? DRY_REED : REED;
      let kind=wet ? (y<1.08 ? reed : SEDGE) : species;
      if (this.ground && incident) {
        // Interleave low flowering plants at the edge of a stand.
        if (wet && y>1.2 && i===0) kind=daylight ? (patch>.55 ? KNAPWEED : UMBEL) : COTTON;
        if (i===1 && species===UMBEL) kind=KNAPWEED;
        if (i===1 && species===ROCKROSE) kind=ESPARTO;
      }
      const height=kind===reed ? 2.12 : kind===SEDGE ? 1.16 : kind===ESPARTO ? .83 :
        kind===HEATHER ? .73 : kind===COTTON ? 1.23 : kind===BRUSH || kind===ROCKROSE ? 1.07 : .91;
      const growth=incident ? .89+.25*shelter+.22*Math.max(0,moisture) : 1;
      this.place(planes,wx,y,wz,height*growth*(.56+.82*hash(key+3)),kind,key+4);
    }
  }

  // Keep sector plants resident. Only the short suffix beneath the native
  // tree rows is regenerated, so a felled tree immediately loses its understory.
  retainFields() {
    this.fields=this.mesh.geometry.instanceCount;
    this.changed=true;
  }

  begin() {
    this.mesh.geometry.instanceCount=this.fields;
  }

  belowTree(planes:TerrainPlanes, tree:THREE.Vector3, height:number, seed:number) {
    for(let j=0; j<7; j++) {
      const k=seed*73+j*7, a=hash(k)*TURN;
      const radius=height*(.105+.22*hash(k+1));
      const x=tree.x+radius*Math.cos(a), z=tree.z+radius*Math.sin(a);
      const i=cell(Math.floor(x/4),Math.floor(z/4)), tile=planes.types[i]!;
      if (tile===4 || tile===5 || (tile>=6 && tile<35) || tile>151 ||
          reflectiveMaterial(tile) || (planes.angles[i]!&8)) continue;
      const y=terrainHeight(planes,x,z);
      if (y<.4 || Math.abs(y-tree.y)>radius*.69+.25) continue;
      if (this.ground) {
        if (this.ground.turf[tile]!>.2 && hash(k+4)<.36)
          this.place(planes,x,y,z,.51+.48*hash(k+2),j%3===0 ? BRUSH : FERN,k+3);
      } else {
        this.place(planes,x,y,z,.66+.91*hash(k+2),FERN,k+3);
        // Low rosettes nest inside the fern ring at the root flare.
        if(j%3===0 && radius<2.8)
          this.place(planes,x,y,z,.21+.23*hash(k+6),j===3 ? BRUSH : HEATHER,k+17);
      }
    }
  }

  publish() {
    const count=this.mesh.geometry.instanceCount;
    this.mesh.visible=count>0;
    if (!count || (!this.changed && count===this.fields)) return;
    const first=this.changed ? 0 : this.fields;
    this.placements.clearUpdateRanges();
    this.placements.addUpdateRange(STRIDE*first,STRIDE*(count-first));
    this.placements.needsUpdate=true;
    this.changed=false;
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.mesh.material.uniforms.plants!.value.dispose();
    this.mesh.material.dispose();
  }
}
