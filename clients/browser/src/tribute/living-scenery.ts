import * as THREE from 'three';
import { hash, radial, Shape, vec } from './scenery-shape';
import type { TributeTerrain } from './terrain';
import { barkField } from './surface-field';
import { broadleaf, leafTexture } from './living-broadleaf';
import { reflectiveMaterial, terrainHeight, type TerrainPlanes, type WorldSprite } from '../original-world-data';
import type { BiomePalette, QualityTier } from './atmosphere';
import { plantWindGlsl, type WindField } from './wind';
import { LivingWildlife } from './living-wildlife';
import { LivingUnderstory } from './living-understory';
import { cell, colony } from './living-habitat';
import { LivingMeadow } from './living-meadow';
import { TRIBUTE_FLORA_LAYER } from './flora';
import type { SpellLights } from './world-lighting';
import { plantLightGlsl } from './plant-light';

const TAU = Math.PI * 2;
const SECTOR = 16;
const TREE_LIMIT = 512;
const COVER_LIMIT = 2048;
type Habitat = Pick<TributeTerrain,'light' | 'material' | 'waterData' | 'runoff'>;
const up=vec(0,1,0);
const lanes=[[1,0],[-1,0],[0,1],[0,-1]] as const;

// Connect the aprons of neighbouring wall panels. Use four edge bits in
// the existing contacts texture so a collapsed street leaves no baked path.
function street(p:TerrainPlanes,x:number,z:number):number {
  const wall=(x:number,z:number)=>{
    const t=p.types[cell(x,z)]!;
    return t>=23 && t<=27 ? t : 0;
  };
  let mask=0;
  for(let j=0;j<4;j++) {
    const [dx,dz]=lanes[j]!, t=wall(x+dx,z+dz);
    if(!t) continue;
    if(t<=24) mask|=1<<j;
    for(const sign of [-1,1]) {
      const a=x+sign*dz,b=z+sign*dx;
      if(wall(a+dx,b+dz) && !wall(a,b) && Math.abs(p.heights[cell(a,b)]!-p.heights[cell(x,z)]!)<=3)
        mask|=1<<(dx===0 ? (sign*dz>0 ? 0 : 1) : (sign*dx>0 ? 2 : 3));
    }
  }
  return mask;
}

function scree(): THREE.BufferGeometry {
  const shape = new Shape();
  shape.stone(vec(0,-.10,0),vec(.84,.86,.6),31);
  shape.stone(vec(.60,-.07,.17),vec(.38,.41,.32),42);
  for(let i=0;i<6;i++){
    const w=.11+.17*hash(i+818);
    shape.stone(radial(.81+.32*hash(i+415),.027,i*2.4),vec(w,w*.91,w*.78),51+i);
  }
  return shape.finish();
}

function scrub(): THREE.BufferGeometry {
  const shape = new Shape();
  // Folded grasses grow in a loose tussock. Each blade has its own bend
  // and starts in shade. The longest stems carry a fine, light seed head.
  for (let i=0; i<36; i++) {
    const a=i*2.4, span=.24+.68*hash(i+280);
    const root=radial(.45*span,-.16,a);
    const rise=.54+.63*hash(i+86)-.33*span;
    const shoulder=radial(.62*span,rise*.63,a);
    const width=.011+.028*hash(i+93);
    const left=shoulder.clone().add(radial(width,-.049,a+1.57));
    const right=shoulder.clone().add(radial(width,-.049,a-1.57));
    const tip=radial(span,rise,a+.19);
    const color=i%3 ? 0x75863c : 0xa59950;
    shape.face(root,left,shoulder,0x435127,88);
    shape.face(root,shoulder,right,0x656933,88);
    shape.face(shoulder,left,tip,color,219);
    shape.face(shoulder,tip,right,0x768442,219);
    if (i%6===0) {
      const seed=tip.clone().add(radial(.14,.24,a));
      shape.face(tip,tip.clone().add(radial(.053,.07,a+1.57)),seed,0xdeb76e,244);
    }
  }
  return shape.finish();
}

function material(wind: WindField, lights: SpellLights, erosion: THREE.DataTexture, field?: THREE.DataTexture, dry=false): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    uniforms: {
      ...wind.uniforms, ...lights.uniforms, erosion: { value: erosion }, leaves: { value: leafTexture(dry) },
      barkMap: { value: barkField() },
      lightField: { value: field ?? null }, hasLight: { value: !!field }, reflectionPass: { value: false },
      eye: { value: new THREE.Vector3() }, sunDir: { value: new THREE.Vector3() },
      sunColor: { value: new THREE.Vector3() }, fogColor: { value: new THREE.Color() },
      ambient: { value: new THREE.Vector3() }, fogDensity: { value: 0 }, extent: { value: 0 },
    },
    side: THREE.DoubleSide,
    vertexShader: `
      attribute vec4 pigment;
      #ifndef GROUND_COVER
        attribute float noReflection;
        attribute vec3 habit;
        uniform bool reflectionPass;
      #endif
      uniform sampler2D lightField;
      uniform bool hasLight;
      uniform vec3 eye, sunDir, sunColor, fogColor, ambient;
      uniform float fogDensity, extent;
      ${plantWindGlsl}
      varying vec3 lit, brush;
      varying float transmission;
      ${plantLightGlsl}
      void main() {
        vec3 root = instanceMatrix[3].xyz;
        float dist = distance(root,eye);
        #ifdef GROUND_COVER
          const bool low = true;
        #else
          const bool low = false;
          if (reflectionPass && noReflection > .5) {
            gl_Position = vec4(2.,2.,2.,1.);
            return;
          }
        #endif
        vec3 local = position;
        if (low) {
          if (pigment.a>.01) {
            local.xz *= vec2(.79+.34*cos(root.x),.84+.29*sin(root.z));
            local.xz += local.y*local.y*vec2(.29*sin(root.x),.23*cos(root.z));
          }
          local *= 1.-smoothstep(extent*.70,extent,dist);
        }
        #ifndef GROUND_COVER
          // Inclined central leader and asymmetric extension of the lateral
          // limbs. Keyed to the tree, continuous across world copies and LODs.
          float canopy = smoothstep(.08,.81,position.y);
          #ifdef REALM_GROUND
            // The published crowns spread as broadly as they are tall.
            // Bring low forks up into the crown, preserving the root and tip.
            local.y+=.153*sin(3.14159*clamp(local.y,0.,1.));
            local.xz*=1.+.23*canopy;
          #endif
          local.y += canopy*dot(habit.xy,local.xz)*.23;
          local.xz *= 1. + (.062+.21*canopy)*habit.z;
          float spread=sin(5.*dot(position.xz,habit.xy)+habit.z*3.+position.y*7.);
          local.y += .057*canopy*spread;
          local.xz += (.11*canopy+.086*smoothstep(0.,.41,position.y))*habit.xy;
          local.xz += .054*spread*vec2(habit.y,habit.x)*smoothstep(.01,.53,position.y);
        #endif
        vec3 world = (instanceMatrix*vec4(local,1.)).xyz;
        float gust=movingGust(root.xz,low ? .71 : .32);
        float stiffness = low ? .103*pigment.a : .062*local.y + .026*max(0.,pigment.a-.8);
        world.xz += windDir*gust*stiffness*max(0.,local.y);
        if(pigment.a>.01 && (dist<30. || whirl[0].w>0.)) {
          vec2 breeze=downwash(world).xy;
          world.xz+=breeze*max(0.,local.y)*(low ? .32 : .23);
          world.y+=.06*sin(windTime*14.+position.x)*dot(breeze,breeze);
        }
        if (!low && pigment.a>.79) {
          float phase=dot(root.xz,vec2(13.,19.))*.006135923;
          float flutter=sin(5.6*windTime+phase+16.*dot(local.xz,windDir));
          world.y+=flutter*windSpeed*(pigment.a-.79)*.068;
        }
        vec3 n = normalize(mat3(instanceMatrix)*normal);
        float direct = dot(n,normalize(vec3(sunDir.x,max(.48,sunDir.y),sunDir.z)));
        float wrap = pigment.a > 0. ? abs(direct)*.78 : max(0.,direct);
        float top = smoothstep(-.2,1.,position.y);
        vec3 albedo = pigment.rgb*instanceColor;
        transmission=0.;
        // Approximate self-shadow using the side of the crown, height of
        // the branch and the amount of foliage between it and the light.
        brush = vec3(uv*(low ? .32 : 1.),pigment.a);
        if (!low) {
          if (pigment.a > 0.) {
            float crown = smoothstep(.43,.96,position.y);
            vec3 pole=normalize(world-root-vec3(0.,.64*length(instanceMatrix[1].xyz),0.));
            float key=dot(pole,sunDir);
            float sky=.35+.47*crown+.32*key;
            #ifdef REALM_GROUND
              // Small leathery leaves with a pale, silver underside.
              albedo=mix(albedo*vec3(1.11,.885,.78),vec3(.41,.407,.269),
                .16+.21*max(0.,-n.y));
            #endif
            albedo*=.85+.19*sky;
            wrap*=.24+.62*smoothstep(-.59,.77,key);
            wrap+=.26*max(0.,sky);
            transmission=pow(max(0.,dot(normalize(world-eye),sunDir)),4.)
              *(.26+.74*crown)*(.38+.62*abs(direct))*ambient.r;
          } else {
            // A limb in the heart of the crown receives little direct light.
            transmission=dot(n.xz,vec2(sunDir.z,-sunDir.x))*(.14+.86*wrap);
            wrap *= .47+.33*smoothstep(.54,.86,position.y);
            albedo *= vec3(.76,.77,.81);
          }
        }
        vec3 light = ambient*(.58+.42*top)+sunColor*(.10+.83*wrap+.18*max(n.y,0.));
        if (!low && pigment.a>.01) {
          light*=.53+.56*smoothstep(.37,.89,position.y);
          light+=vec3(1.,.82,.29)*transmission*.84;
        }
        if (ambient.r<.25) {
          float value=dot(albedo,vec3(.25,.62,.13));
          albedo=mix(albedo,vec3(.54,.83,1.12)*value,.63);
          light*=vec3(.48,.57,.69);
        }
        if (hasLight) {
          vec4 bounce = texture2D(lightField,root.xz/1024.+.5/256.);
          float openSky = mix(bounce.r,1.,low ? 0. : top*.62);
          if (low && pigment.a<.01) transmission=bounce.b+.58*(1.-openSky);
          light *= mix(vec3(.42,.54,.68),vec3(1.),openSky);
          light += bounce.b*vec3(.03,.12,.16)+bounce.g*vec3(.16,.095,.042);
          if (ambient.r<.25) light+=bounce.a*vec3(.69,.28,.051);
        }
        light+=passingLight(world);
        float fog = 1.-exp(-dist*dist*fogDensity*fogDensity);
        lit = mix(albedo*light + .045*ambient, fogColor, fog);
        gl_Position=projectionMatrix*viewMatrix*vec4(world,1.);
      }`,
    fragmentShader: `
      varying vec3 lit, brush;
      varying float transmission;
      uniform sampler2D erosion, leaves, barkMap;
      #ifdef GROUND_COVER
        uniform highp sampler2DArray landscape;
      #endif
      void main() {
        vec3 painted;
        #ifndef GROUND_COVER
          if (brush.z > .75) {
            vec4 dab = texture2D(leaves,brush.xy);
            vec2 dx=dFdx(brush.xy), dy=dFdy(brush.xy);
            float area=abs(dx.x*dy.y-dx.y*dy.x);
            // A nearly edge-on spray can span the whole mip chain on one
            // axis. Preserve open sky between twigs at these orientations.
            float threshold=mix(.48,.22,smoothstep(.0004,.022,area));
            float aspect=(dot(dx,dx)+dot(dy,dy))/max(area,.0000001);
            if (dab.r < threshold+.57*smoothstep(5.,13.,aspect)) discard;
            vec3 detail=dab.gba/dab.r;
            float sun=detail.x;
            painted=lit*(.18+1.34*sun+.24*detail.z);
            // Transmit more light through the thin edges than through
            // the dark central vein. The mask is already mip filtered.
            float thin=smoothstep(.28,.87,sun)*(1.-.67*clamp(detail.y,0.,1.));
            painted+=vec3(.42,.33,.12)*transmission*smoothstep(.49,.92,sun);
            painted+=vec3(.18,.23,.048)*transmission*thin;
            painted+=vec3(.14,.19,.23)*lit.b*sun;
            painted*=mix(vec3(1.),vec3(.84,.54,.49),detail.y);
          } else {
            vec2 uvBark=brush.xy*vec2(1.,3.25);
            vec4 rind=texture2D(barkMap,uvBark);
            vec4 chips=texture2D(barkMap,uvBark*vec2(3.,3.63));
            float slope=dot(rind.rg-.5,vec2(transmission,.19));
            float relief=.098+1.29*rind.b+.44*chips.b+.93*slope;
            vec3 crust=vec3(1.12,1.43,1.19)*(.68+.76*chips.b);
            painted=lit*mix(vec3(max(.18,relief)),crust,rind.a);
          }
        #else
          vec4 pattern=texture2D(erosion,brush.xy);
          painted=lit*(.77+.38*pattern.a+.17*pattern.b);
          if(brush.z<.01) {
            vec4 plate=texture(landscape,vec3(brush.xy*.75,1.));
            vec4 grain=texture(landscape,vec3(brush.yx*2.31,1.));
            float ridge=dot(plate.xy-.5,vec2(.44,.67));
            painted*=max(.26,.68+.87*(plate.b-.5)+.5*(grain.b-.5)+.42*plate.a+ridge);
            float moss=smoothstep(.19,.62,transmission)*(1.-smoothstep(.18,.48,pattern.g));
            painted*=mix(vec3(.81,.84,.92),vec3(.53,.69,.41),moss);
            // Pale lichen around the damp edges of fractured plates.
            float rim=1.-smoothstep(.015,.097,abs(plate.b+.21*grain.b-.49));
            painted+=vec3(.12,.137,.064)*moss*rim*grain.a;
          }
        #endif
        gl_FragColor=vec4(painted,1.);
      }`,
  });
}

function batch(name: string, geometry: THREE.BufferGeometry, shader: THREE.ShaderMaterial, capacity: number) {
  const mesh = new THREE.InstancedMesh(geometry,shader,capacity);
  mesh.name = name;
  mesh.count = 0;
  mesh.frustumCulled = false;
  mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  return mesh;
}

function publish(mesh: THREE.InstancedMesh): void {
  mesh.visible = mesh.count > 0;
  if (!mesh.visible) return;
  if (mesh.geometry.hasAttribute('noReflection')) {
    mesh.geometry.getAttribute('noReflection').needsUpdate = true;
    mesh.geometry.getAttribute('habit').needsUpdate = true;
  }
  for (const buffer of [mesh.instanceMatrix, mesh.instanceColor!]) {
    buffer.clearUpdateRanges();
    buffer.addUpdateRange(0,mesh.count*buffer.itemSize);
    buffer.needsUpdate = true;
  }
}

export function liveTree(row: WorldSprite): boolean {
  // Match both pieces of the published artwork identity. Burnt variants,
  // other banks and all ambiguous rows continue through the sprite renderer.
  return (row.renderParameter === 83 && row.baseTmap === 75) ||
    (row.renderParameter === 84 && row.baseTmap === 87);
}

// A collapse usually touches a narrow band of a sector. Retain compact
// 16-cell spans in scatter order, before camera culling or tree additions.
// Saved offsets remain valid even if a preceding row grows or shrinks.
function scatterRows(count:()=>number, setCount:(n:number)=>void,
                     ...streams:(THREE.BufferAttribute|THREE.InterleavedBuffer)[]) {
  // Allow for partial spans at both ends when crossing the map seam.
  const start=new Uint16Array(256*17+1);
  const fields=streams.map(stream=>({
    width:'stride' in stream ? stream.stride : stream.itemSize,
    output:stream.array, previous:new Float32Array(stream.array.length),
  }));
  const capacity=streams[0]!.count;
  let full=false;
  return {
    fits(z:number) {
      return !full && count()+start[z+1]!-start[z]!<=capacity;
    },
    begin(z:number, reuse:boolean) {
      const offset=count(), first=start[z]!;
      start[z]=offset;
      if(!reuse)return;
      const end=start[z+1]!;
      if(end===first)return;
      for(const {output,previous,width} of fields)
        output.set(previous.subarray(first*width,end*width),offset*width);
      setCount(offset+end-first);
    },
    finish(z:number) {
      const n=count();
      start[z]=n;
      // A truncated last row cannot be replayed after an earlier deletion.
      full=n===capacity;
      if(!full)for(const {output,previous,width} of fields)
        previous.set(output.subarray(0,n*width));
    },
  };
}

function coverRows(mesh:THREE.InstancedMesh) {
  if(!mesh.instanceColor)mesh.setColorAt(0,new THREE.Color());
  return scatterRows(()=>mesh.count,n=>{mesh.count=n;},mesh.instanceMatrix,mesh.instanceColor!);
}
function plantRows(g:THREE.InstancedBufferGeometry,name:string) {
  const attr=g.getAttribute(name) as THREE.InterleavedBufferAttribute;
  return scatterRows(()=>g.instanceCount,n=>{g.instanceCount=n;},attr.data);
}

/** Only small surface detail is scattered. Every canopy needs a visible source row. */
export class LivingScenery {
  canopyKey=0;
  readonly group = new THREE.Group();
  private readonly rows:ReturnType<typeof scatterRows>[];
  private readonly dirtyRows=new Uint16Array(256);
  private marked=false;
  // One root per cell. The terrain reads the exact contact point and width
  // from the scatter pass, including across the map seam.
  private readonly roots = new Uint8Array(256*256*4);
  readonly contacts = new THREE.DataTexture(this.roots,256,256);
  private readonly shader: THREE.ShaderMaterial;
  private readonly cover: THREE.ShaderMaterial;
  private readonly trees: THREE.InstancedMesh;
  private readonly distant: THREE.InstancedMesh;
  private readonly meadow: LivingMeadow;
  private readonly understory: LivingUnderstory;
  private readonly wildlife: LivingWildlife;
  private readonly terrain?: Habitat;
  private readonly normal=vec(0,1,0);
  private biome?: BiomePalette['biome'];
  private readonly stones: THREE.InstancedMesh;
  private readonly herbs: THREE.InstancedMesh;
  private readonly transform = new THREE.Object3D();
  private readonly tint = new THREE.Color();
  private planes?: TerrainPlanes;
  private sx = NaN;
  private sz = NaN;
  private extent = 0;
  private detail = 0;

  constructor(wind: WindField, lights: SpellLights, erosion: THREE.DataTexture, terrain?: Habitat) {
    this.terrain=terrain;
    const ground=terrain?.runoff?.ground;
    this.shader = material(wind,lights,erosion,terrain?.light?.texture,!!ground);
    if (ground) this.shader.defines.REALM_GROUND=1;
    this.shader.uniforms.landscape=terrain?.material.uniforms.landscape ?? {value:null};
    this.shader.uniforms.runoff={value:terrain?.runoff?.texture ?? null};
    this.cover = new THREE.ShaderMaterial({
      uniforms: this.shader.uniforms, vertexShader: this.shader.vertexShader, fragmentShader: this.shader.fragmentShader,
      side: THREE.DoubleSide, defines: { GROUND_COVER: 1 },
    });
    this.trees = batch('Broadleaf',broadleaf(true),this.shader,TREE_LIMIT);
    this.distant = batch('Distant broadleaf',broadleaf(false),this.shader,TREE_LIMIT);
    this.stones = batch('Scree',scree(),this.cover,COVER_LIMIT);
    this.herbs = batch('Scrub',scrub(),this.cover,COVER_LIMIT);
    for (const mesh of [this.trees,this.distant]) {
      const flags = new THREE.InstancedBufferAttribute(new Uint8Array(TREE_LIMIT),1);
      mesh.geometry.setAttribute('noReflection',flags.setUsage(THREE.DynamicDrawUsage));
      mesh.geometry.setAttribute('habit',new THREE.InstancedBufferAttribute(
        new Int8Array(TREE_LIMIT*3),3,true).setUsage(THREE.DynamicDrawUsage));
    }
    // Don't redraw low ground cover in the water's secondary camera.
    this.stones.layers.set(TRIBUTE_FLORA_LAYER);
    this.herbs.layers.set(TRIBUTE_FLORA_LAYER);
    this.meadow=new LivingMeadow(this.shader.uniforms,!!ground);
    this.understory=new LivingUnderstory(this.shader.uniforms,ground);
    this.wildlife=new LivingWildlife(this.shader.uniforms);
    this.rows=[coverRows(this.herbs),coverRows(this.stones),
      plantRows(this.meadow.mesh.geometry,'plot'),plantRows(this.understory.mesh.geometry,'plant')];
    this.group.add(this.trees,this.distant,this.stones,this.herbs,this.meadow.mesh,this.understory.mesh,this.wildlife.mesh);
  }

  bindGroundHeat(surface: THREE.ShaderMaterial): void {
    const u=surface.uniforms;
    if(!u.scorchGrid) return;
    for(const {mesh} of [this.meadow,this.understory]) {
      const m=mesh.material;
      m.defines.SCORCH_CAPACITY=surface.defines.SCORCH_CAPACITY;
      for(const key of ['scorchGrid','scorchCount','scorchCenters','scorchRadii','scorchHeights','scorchAlpha'])
        m.uniforms[key]=u[key]!;
      m.needsUpdate=true;
    }
  }

  // Use the renderer's complete edit list, including type and angle
  // changes in the same publication. Light can travel five cells and
  // bounce once. Runoff can redirect a neighbour and travel five cells.
  markRows(indices:ArrayLike<number>,count:number) {
    for(let i=0;i<count;i++){
      const row=indices[i]!>>8, x=indices[i]!&255;
      // The thirteen-cell halo fits in one or two 16-cell spans.
      const spans=(1<<(((x-6)&255)>>4)) | (1<<(((x+6)&255)>>4));
      for(let z=row-6;z<=row+6;z++)this.dirtyRows[z&255]=this.dirtyRows[z&255]!|spans;
    }
    this.marked=true;
  }

  // A publication may reuse its plane buffers after a crater or a collapse.
  invalidateTerrain() {
    if(!this.marked)this.dirtyRows.fill(0xffff);
    this.marked=false;
    this.planes=undefined;
  }

  begin(planes: TerrainPlanes, eye: THREE.Vector3, palette: BiomePalette, quality: QualityTier): void {
    const u = this.shader.uniforms;
    u.eye!.value.copy(eye);
    u.sunDir!.value.set(...palette.sunDir).normalize();
    u.sunColor!.value.set(...palette.sunColor);
    u.fogDensity!.value = palette.fogDensity;
    u.fogColor!.value.setHex(palette.fogColor);
    if (palette.biome === 'day') u.ambient!.value.set(.51,.62,.66);
    else u.ambient!.value.set(.15,.21,.37);
    this.canopyKey=0;
    this.trees.count = this.distant.count = 0;
    const extent = quality === 'laptop' ? 100 : 156;
    this.detail = quality === 'laptop' ? 58 : 104;
    const sx = Math.floor(eye.x/SECTOR)*SECTOR, sz = Math.floor(eye.z/SECTOR)*SECTOR;
    this.understory.begin();
    if (this.biome===palette.biome && this.planes === planes && this.sx === sx && this.sz === sz && this.extent === extent) return;
    const reuse=this.planes===undefined && this.biome===palette.biome &&
      this.sx===sx && this.sz===sz && this.extent===extent;
    this.sx = sx;
    this.sz = sz;
    this.planes = planes;
    this.biome=palette.biome;
    this.extent = u.extent!.value = extent;
    this.scatter(planes,palette.biome === 'day',reuse);
    this.dirtyRows.fill(0);
  }

  setReflectionPass(active: boolean): void {
    this.shader.uniforms.reflectionPass!.value = active;
  }

  placeTree(row: WorldSprite, pos: THREE.Vector3, noReflection: boolean): boolean {
    if (!liveTree(row) || !this.planes) return false;
    const distance2 = pos.distanceToSquared(this.shader.uniforms.eye!.value);
    if (distance2 > 250 ** 2) return false;
    const mesh = distance2 < this.detail ** 2 ? this.trees : this.distant;
    if (mesh.count === TREE_LIMIT) return false;
    const key = row.source * 47 + row.entity, h = row.height / 64;
    this.canopyKey^=Math.imul(key+1,0x9e3779b1);
    const transform = this.transform;
    transform.position.set(pos.x,terrainHeight(this.planes,pos.x,pos.z),pos.z);
    if ((this.biome==='day' || this.biome==='night') && distance2<72**2)
      this.understory.belowTree(this.planes,transform.position,h,key);
    transform.rotation.set(0,TAU*hash(key),0);
    const width = h * (.85+.23*hash(key+1));
    transform.scale.set(width,h,width);
    transform.updateMatrix();
    mesh.setMatrixAt(mesh.count, transform.matrix);
    mesh.geometry.getAttribute('noReflection').setX(mesh.count,Number(noReflection));
    mesh.geometry.getAttribute('habit').setXYZ(mesh.count,
      2*hash(key+3)-1,2*hash(key+4)-1,2*hash(key+5)-1);
    const warm = row.renderParameter === 83 ? .82 : 1.02;
    mesh.setColorAt(mesh.count++,this.tint.setRGB(warm,.92+hash(key+2)*.16,.89));
    return true;
  }

  finish(camera?:THREE.PerspectiveCamera): void {
    if(camera) this.meadow.faceCamera(camera);
    this.understory.publish();
    publish(this.trees);
    publish(this.distant);
  }

  // Rebuild on sector crossings or revised terrain, never per animation tick.
  // Select by wrapped cell, then place in the copy nearest this sector.
  private scatter(planes: TerrainPlanes, daylight: boolean, reuse:boolean): void {
    const { heights, types, angles } = planes;
    this.herbs.count = this.stones.count = 0;
    if(!reuse)this.roots.fill(0);
    this.understory.reset();
    this.meadow.mesh.geometry.instanceCount=0;
    const margin = this.extent/4;
    const ground=this.terrain?.runoff?.ground;
    const incident=this.terrain?.light?.pixels;
    let span=0;
    const start=this.sx/4-margin, end=this.sx/4+margin+4;
    for (let z=this.sz/4-margin; z<this.sz/4+margin+4; z++) {
      const dirty=this.dirtyRows[z&255]!;
      for (let x=start; x<end; x++) {
        if(x===start || (x&15)===0) {
          const keep=reuse && !(dirty & (1<<((x&255)>>4))) && this.rows.every(batch=>batch.fits(span));
          for(const batch of this.rows)batch.begin(span,keep);
          span++;
          const length=Math.min(16-(x&15),end-x);
          if(keep){x+=length-1;continue;}
          const at=4*cell(x,z);
          if(reuse)this.roots.fill(0,at,at+4*length);
        }
        const idx = cell(x,z), tile = types[idx]!;
        // A mixed bank can contain a steep dry face. Keep its vegetation
        // off the water itself and nest the rocks in the upper slope.
        if (tile === 0 || tile === 6 || (tile > 6 && tile < 35) || tile > 151 ||
            (angles[idx]! & 8)) continue;
        const a = heights[idx]!, b = heights[cell(x+1,z)]!, c = heights[cell(x,z+1)]!, d = heights[cell(x+1,z+1)]!;
        const lo = Math.min(a,b,c,d), hi = Math.max(a,b,c,d);
        // A steep face cannot hold a loose block. Keep the sparse talus
        // and plants on ledges and the gentler ground at the foot of cuts.
        if (hi<1 || hi-lo>10) continue;
        const distance2=(x*4+2-this.sx-8)**2+(z*4+2-this.sz-8)**2;
        if((daylight || this.biome==='night') && lo>1 && hi-lo<=3 && !reflectiveMaterial(tile) && distance2<77*77) {
          const lane=street(planes,x,z);
          if(lane) {
            this.roots[4*idx]=lane;
            this.roots[4*idx+3]=255;
            this.understory.garden(planes,x,z,daylight);
            continue;
          }
        }
        this.understory.scatter(planes,this.terrain?.waterData,x,z,lo,hi,daylight,distance2,
          this.terrain?.runoff?.pixels,incident,this.biome==='fire_night');
        if (hi<=1) continue;
        const seed = idx * 11 + 197;
        const bank = reflectiveMaterial(tile);
        if (bank && (hi < 4 || lo > 1)) continue;
        const shelf = hi < 24 && (tile === 1 || tile === 2 || (tile >= 69 && tile <= 71));
        const patch = colony(x,z,391);
        const moor=this.biome==='night' && (tile===2 || tile===3 || tile>=35) && hi-lo<=6;
        const turf=ground?.turf[tile] ?? 1;
        if(turf>.16 && (daylight || moor) && !bank && tile!==4 && tile!==5 && lo>1 && hi-lo<=9 &&
            distance2<=(daylight ? 64*64 : 49*49)) {
          this.meadow.add(x,z,a,b,c,d,hash(seed+9));
        }
        const talus=(this.terrain?.runoff?.pixels[4*idx+1] ?? 0)/255;
        const arid=daylight && (tile===4 || tile===5 || (ground?.sand[tile] ?? 0)>.54);
        const cover=bank ? .73 : shelf ? .46 : tile===3 ? .18 : arid ? .25 : .069;
        if (hash(seed)>cover*(.68+patch*.66)+.72*talus) continue;
        const wx = (x+.18+.64*hash(seed+1))*4, wz = (z+.18+.64*hash(seed+2))*4;
        const y = terrainHeight(planes,wx,wz);
        if (y < (bank ? .65 : .38)) continue;
        const plant = (!ground || turf>.18) && !bank && talus<.23 && daylight && y > .8 && hi-lo <= 6 && hash(seed+3) < (tile === 3 ? .91 : arid ? .26 : .65);
        const mesh = plant ? this.herbs : this.stones;
        if (mesh.count === COVER_LIMIT) continue;
        const size = (.64 + hash(seed+4)*1.23) * (bank ? 1.53 : shelf ? 1.17 : (arid ? .53 : .81)+.71*talus);
        const rx=wx-4*x, rz=wz-4*z;
        this.roots[4*idx]=rx*63.75;
        this.roots[4*idx+1]=rz*63.75;
        this.roots[4*idx+2]=127*Math.min(size*1.19,rx,rz,4-rx,4-rz);
        this.roots[4*idx+3]=plant ? 104 : 143;
        const transform = this.transform;
        transform.position.set(wx,bank ? y*.38 : y-Math.min(.14,size*.12),wz);
        if(!bank && !plant) {
          // Tilt loose fragments with their resting plane. Sample the
          // footprint to avoid suspending the downhill chips in the air.
          const r=.67*size;
          const normal=this.normal.set(
            terrainHeight(planes,wx-r,wz)-terrainHeight(planes,wx+r,wz),
            2*r, terrainHeight(planes,wx,wz-r)-terrainHeight(planes,wx,wz+r)).normalize();
          transform.quaternion.setFromUnitVectors(up,normal);
          transform.rotateY(TAU*hash(seed+5));
        } else transform.rotation.set(0,TAU*hash(seed+5),0);
        const height = bank ? y*1.19 + .45 : size*(plant ? .39+hash(seed+6)*.65 : .55+hash(seed+6)*.48);
        transform.scale.set(size,height,size);
        transform.updateMatrix();
        mesh.setMatrixAt(mesh.count,transform.matrix);
        const tint = plant ? .58+.63*patch+.18*hash(seed+7) : .77+hash(seed+7)*.36;
        mesh.setColorAt(mesh.count++, this.tint.setRGB(tint,plant ? 1.06 : .94,plant ? .86 : arid ? 1.04 : 1.11));
      }
    }
    for(const batch of this.rows)batch.finish(span);
    this.contacts.needsUpdate=true;
    this.meadow.publish();
    this.understory.retainFields();
    if (this.biome==='day' || this.biome==='night') {
      this.wildlife.scatter(this.understory.mesh.geometry,planes,this.sx,this.sz,!daylight);
    } else this.wildlife.mesh.visible=false;
    publish(this.stones);
    publish(this.herbs);
  }

  dispose(): void {
    for (const mesh of [this.trees,this.distant,this.stones,this.herbs]) {
      mesh.geometry.dispose();
      mesh.dispose();
    }
    this.shader.uniforms.leaves!.value.dispose();
    this.shader.uniforms.barkMap!.value.dispose();
    this.contacts.dispose();
    this.meadow.dispose();
    this.understory.dispose();
    this.wildlife.dispose();
    this.cover.dispose();
    this.shader.dispose();
    this.group.removeFromParent();
  }
}
