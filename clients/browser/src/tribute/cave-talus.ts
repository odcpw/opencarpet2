import * as THREE from 'three';
import { terrainHeight, type TerrainPlanes } from '../original-world-data';
import { cell, colony } from './living-habitat';
import { hash } from './scenery-shape';
import { gillLightingGlsl, spellLightUniformsGlsl } from './world-lighting';
import { colonyLightGlsl } from './cave-colonies';

const fragments=960, teeth=560;
const search:number[][]=[];
for(let z=-19;z<=19;z++) for(let x=-19;x<=19;x++)
  if(x*x+z*z<=20*20) search.push([x,z,x*x+z*z]);
search.sort((a,b)=>a[2]!-b[2]!);
const tau=Math.PI*2;

// A slanted fracture at each end of a short prism, or the rounded,
// tapering underside of a drip of frozen lava. The first ring is at
// the bottom in both models. The anchor penetrates the floor or roof.
function rockProfile(drop:boolean) {
  const rings=drop
    ? [[.024,-1],[.157,-.933],[.2,-.837],[.249,-.68],[.42,-.43],[.68,-.21],[1.07,-.06],[1.39,.21]]
    : [[.86,-1],[1.,-.18],[.92,.28],[.66,.79],[.24,.91]];
  const sides=drop ? 7 : 6;
  const points:number[]=[], triangles:number[]=[];
  for(let j=0;j<rings.length;j++) {
    const r=rings[j]![0]!,h=rings[j]![1]!;
    for(let i=0;i<sides;i++) {
      const a=(i+.17*hash(882+i))*tau/sides+.11*j;
      const radius=r*(.82+.33*hash(i+71)+.16*hash(i+49*j+924));
      const x=radius*Math.sin(a), z=radius*Math.cos(a);
      const y=drop ? h+r*(.11*hash(i+41*j)-.052)
        : h+.26*x-.13*z+.19*hash(i+83*j);
      points.push(x+(drop ? .083*h*h : .16*h),y,z);
      if(j===0) continue;
      const m=(j-1)*sides+i,n=(j-1)*sides+(i+1)%sides;
      triangles.push(m,n,m+sides,n,n+sides,m+sides);
    }
  }
  const last=(rings.length-1)*sides;
  for(let i=1;i<sides-1;i++) triangles.push(0,i+1,i,last,last+i,last+i+1);
  const hull=new THREE.BufferGeometry();
  hull.setAttribute('position',new THREE.Float32BufferAttribute(points,3));
  hull.setIndex(triangles);
  const geo=drop ? hull : hull.toNonIndexed();
  if(!drop) hull.dispose();
  const form=new Uint8Array(geo.getAttribute('position').count);
  geo.setAttribute('drip',new THREE.Uint8BufferAttribute(form.fill(drop ? 1 : 0),1));
  geo.computeVertexNormals();
  return geo;
}

function formation(geometry:THREE.BufferGeometry, material:THREE.ShaderMaterial, size:number) {
  const mesh=new THREE.InstancedMesh(geometry,material,size);
  mesh.count=0;
  mesh.frustumCulled=false;
  mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  if(geometry.getAttribute('drip').getX(0)) {
    const grade=new THREE.InstancedBufferAttribute(new Float32Array(size*2),2);
    geometry.setAttribute('incline',grade.setUsage(THREE.DynamicDrawUsage));
  } else {
    const length=geometry.getAttribute('position').count;
    geometry.setAttribute('incline',new THREE.BufferAttribute(new Float32Array(length*2),2));
  }
  return mesh;
}

function publish(mesh:THREE.InstancedMesh) {
  mesh.visible=mesh.count>0;
  if(mesh.visible) {
    mesh.instanceMatrix.clearUpdateRanges();
    mesh.instanceMatrix.addUpdateRange(0,mesh.count*16);
    mesh.instanceMatrix.needsUpdate=true;
    const grade=mesh.geometry.getAttribute('incline');
    if(grade instanceof THREE.InstancedBufferAttribute) {
      grade.clearUpdateRanges();
      grade.addUpdateRange(0,mesh.count*2);
      grade.needsUpdate=true;
    }
  }
}

/** Two shared batches anchored to the actual planes of the cave.
 * The original shell still determines headroom and visibility. */
export class CaveTalus {
  readonly mesh: THREE.InstancedMesh;
  readonly pendants: THREE.InstancedMesh;
  readonly drops: THREE.InstancedMesh;
  private readonly pose = new THREE.Object3D();
  private sx = Infinity;
  private sz = Infinity;
  private planes?: TerrainPlanes;

  constructor(uniforms: THREE.ShaderMaterial['uniforms']) {
    const material=new THREE.ShaderMaterial({
      uniforms,
      vertexShader:`
        attribute float drip;
        attribute vec2 incline;
        uniform vec3 eye;
        uniform float fogDensity, weatherTime;
        uniform sampler2D lightField,contacts,caveShell;
        ${spellLightUniformsGlsl}
        ${gillLightingGlsl}
        ${colonyLightGlsl}
        varying vec3 light,uvRock;
        varying float visibility,polish,lip,quartz;
        float attachLight(float height,float hanging) {
          return smoothstep(-.31,.71,mix(height,-height,hanging));
        }
        void main() {
          vec3 base=instanceMatrix[3].xyz;
          float fade=1.-smoothstep(45.-14.*drip,65.-21.*drip,length(base-eye));
          vec3 local=position;
          vec2 seed=sin(base.xz*(6.2831853/1024.)*vec2(481.,689.));
          local.xz+=local.y*seed*.19;
          local.y+=.14*dot(local.xz,seed);
          vec3 p=(instanceMatrix*vec4(local*fade,1.)).xyz;
          lip=0.;
          if(drip>.5) {
            lip=smoothstep(-.83,-.12,local.y);
            p.y+=lip*dot(incline,p.xz-base.xz);
          }
          mat3 m=mat3(instanceMatrix);
          vec3 scale2=vec3(dot(m[0],m[0]),dot(m[1],m[1]),dot(m[2],m[2]));
          vec3 n=normalize(m*(normal/scale2));
          vec4 energy=texture2D(lightField,p.xz/1024.+.5/256.);
          // Cold, dry facets carry translucent blue mineral veins.
          // Lava-lit deposits retain their warm basalt colouring.
          quartz=smoothstep(.39,.86,seed.x*seed.y)*(1.-energy.b)*attachLight(local.y,drip);
          float heat=(.029+energy.b)*(1.-smoothstep(.6,23.,p.y))*(1.-.36*n.y);
          heat*=.93+.07*sin(weatherTime*3.3+base.x+base.z);
          vec3 v=eye-p;
          float facing=max(0.,dot(n,normalize(v)));
          float glow=1.-smoothstep(3.,22.,length(v));
          float side=dot(n,vec3(.44,.63,.35));
          float attach=mix(smoothstep(-.49,.46,local.y),smoothstep(-.09,.59,-local.y),drip);
          light=vec3(.143,.161,.191)*(.83+.47*side+.16*energy.r);
          light+=glow*vec3(.087,.079,.069)*(.34+.66*facing);
          light+=vec3(1.63,.302,.069)*heat;
          for(int i=0;i<4;i++){
            if(i>=activeLights) break;
            vec3 d=spellLightPos[i]-p;
            light+=spellLightColor[i]*max(0.,dot(n,normalize(d)))/(.9+.035*dot(d,d));
          }
          light+=colonyLight(p,n,n,vec3(.127,.144,.163));
          light*=.78+.23*attach;
          light+=lip*vec3(.025,.041,.052);
          uvRock=vec3(p.x+p.y*.29,p.z+p.y*.43,p.y)*.125;
          polish=drip*glow*(.045+.29*pow(facing,9.));
          float pulse=.87+.13*sin(base.x*.392699+base.z*.19635+weatherTime*.77);
          light+=vec3(.069,.41,.57)*quartz*pulse*(.34+.66*facing);
          polish+=quartz*.54*glow*pow(facing,6.);
          float range=length(v)*fogDensity;
          visibility=exp(-range*range*range*range);
          gl_Position=projectionMatrix*viewMatrix*vec4(p,1.);
        }`,
      fragmentShader:`
        uniform vec3 fogColor;
        uniform highp sampler2DArray landscape;
        varying vec3 light,uvRock;
        varying float visibility,polish,lip,quartz;
        void main() {
          vec4 band=texture(landscape,vec3(vec2(uvRock.x-.5*uvRock.y,uvRock.z)*.48,3.));
          vec4 grain=texture(landscape,vec3(uvRock.xy,4.));
          float sharp=.64+.83*grain.b+.28*(grain.r-grain.g);
          float scale=mix(sharp,1.,lip*.52);
          vec3 tone=mix(vec3(.83,.928,1.),vec3(1.02,.82,.64),smoothstep(.41,.9,band.a)*(1.-lip));
          vec3 pigment=tone*light*scale*(.57+1.02*band.b);
          pigment+=vec3(.53,.64,.76)*polish*smoothstep(.38,.75,grain.b);
          float seam=1.-smoothstep(.011,.12,abs(grain.b+.27*band.a-.66));
          pigment+=quartz*seam*vec3(.18,.42,.57);
          gl_FragColor=vec4(mix(fogColor,pigment,visibility),1.);
        }`,
    });
    this.mesh=formation(rockProfile(false),material,fragments);
    this.pendants=formation(rockProfile(true),material,teeth);
    this.mesh.name='Basalt';
    this.pendants.name='Lavacicles';
    // The matrix encodes a vertical segment from a pendant to the actual
    // floor. Animate on the GPU with constant acceleration and a rest period.
    this.drops=new THREE.InstancedMesh(new THREE.OctahedronGeometry(1),new THREE.ShaderMaterial({
      uniforms,transparent:true,depthWrite:false,
      vertexShader:`
        uniform float weatherTime;
        uniform vec3 eye;
        varying float alpha;
        void main() {
          vec3 p=instanceMatrix[3].xyz;
          float travel=instanceMatrix[1].y;
          float duration=sqrt(travel*.204);
          float phase=fract(dot(p.xz,vec2(43.,89.))/1024.);
          float age=mod(weatherTime+phase*7.,duration+1.4+phase*3.);
          float fall=min(age,duration);
          float splash=smoothstep(duration,duration+.19,age);
          p.y-=4.9*fall*fall;
          float reach=1.-smoothstep(13.,34.,distance(eye,p));
          alpha=reach*(1.-splash)*.74;
          p+=position*mix(vec3(.028,.058+.069*fall,.028),vec3(.21,.015,.21),splash);
          gl_Position=projectionMatrix*viewMatrix*vec4(p,1.);
        }`,
      fragmentShader:`
        varying float alpha;
        void main(){gl_FragColor=vec4(.58,.83,.99,alpha);}
      `,
    }),96);
    this.drops.count=0;
    this.drops.frustumCulled=false;
    this.drops.name='Cave condensation';
    this.drops.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  }

  private hang(roof:TerrainPlanes,x:number,z:number,i:number,headroom:number,grade:number) {
    if (headroom<5.6 || grade>11 || this.pendants.count===teeth) return;
    const cluster=colony(x,z,9032);
    if (cluster<.42 || hash(i+4812)>.099+.29*cluster) return;
    const cx=x*4+1.24+1.52*hash(i*13+81), cz=z*4+1.24+1.52*hash(i*13+15);
    const axis=colony(x,z,81241)*6.28;
    const span=Math.min(2.25,headroom*.139)*(.32+.75*hash(i+23));
    const count=2+Math.floor(5*hash(i+631));
    const incline=this.pendants.geometry.getAttribute('incline');
    for(let j=0;j<count && this.pendants.count<teeth;j++) {
      const key=i*37+j*6;
      // A family along a joint, each point rooted independently on
      // the triangular roof. Fit the collar to that local plane.
      const u=j ? 1.08*(j%2 ? -1 : 1)*(.21+.65*hash(key+1)) : 0;
      const a=axis+(hash(key+2)-.5)*1.5;
      const wx=cx+Math.sin(a)*u,wz=cz+Math.cos(a)*u;
      const y=terrainHeight(roof,wx,wz);
      const length=span*(j===0 ? 1 : .19+.55*hash(key+3));
      if(length<.22) continue;
      const radius=Math.min(.71,length*(.32+.44*hash(key+4)));
      const r=radius*.72;
      const dx=(terrainHeight(roof,wx+r,wz)-terrainHeight(roof,wx-r,wz))/(2*r);
      const dz=(terrainHeight(roof,wx,wz+r)-terrainHeight(roof,wx,wz-r))/(2*r);
      if(dx*dx+dz*dz>.77) continue;
      incline.setXY(this.pendants.count,dx,dz);
      const pose=this.pose;
      pose.position.set(wx,y+.013,wz);
      pose.rotation.set(0,6.28*hash(key+5),0);
      pose.scale.set(radius,length,radius*.86);
      pose.updateMatrix();
      this.pendants.setMatrixAt(this.pendants.count++,pose.matrix);
    }
  }

  invalidate() { this.planes=undefined; }

  update(planes: TerrainPlanes, water: Uint8Array, eye: THREE.Vector3) {
    const sx=Math.floor(eye.x/16)*4+2, sz=Math.floor(eye.z/16)*4+2;
    if (this.planes===planes && this.sx===sx && this.sz===sz) return;
    this.planes=planes;
    this.sx=sx; this.sz=sz;
    const mesh=this.mesh, pose=this.pose;
    const {heights,types,secondary,angles}=planes;
    const roof={...planes,heights:secondary};
    mesh.count=this.pendants.count=0;
    // Centre first. A distant band must never evict a nearer formation.
    for(const point of search) {
      const x=sx+point[0]!,z=sz+point[1]!;
      const i=cell(x,z),tile=types[i]!;
      if ((tile>=7 && tile<35) || tile>151 || (angles[i]!&8)) continue;
      const b=cell(x+1,z),c=cell(x,z+1),d=cell(x+1,z+1);
      const lo=Math.min(heights[i]!,heights[b]!,heights[c]!,heights[d]!);
      const hi=Math.max(heights[i]!,heights[b]!,heights[c]!,heights[d]!);
      const low=Math.min(secondary[i]!,secondary[b]!,secondary[c]!,secondary[d]!);
      const high=Math.max(secondary[i]!,secondary[b]!,secondary[c]!,secondary[d]!);
      if(low-hi<4) continue;
      if(point[2]!<=15*15) this.hang(roof,x,z,i,(low-hi)*.5,high-low);
      if (water[i] || hi-lo<3 || hi-lo>11 || mesh.count===fragments) continue;
      const bank=lo<=8;
      if(!bank && (hi-lo<5 || hash(i+12412)>.21)) continue;
      const count=bank ? 4 : 2;
      for(let j=0;j<count && mesh.count<fragments;j++) {
        const key=i*47+j*9;
        const wx=(x+.18+.64*hash(key))*4,wz=(z+.18+.64*hash(key+1))*4;
        const y=terrainHeight(planes,wx,wz);
        if (y<.42) continue;
        const radius=(.17+.68*hash(key+2)**1.5)*(bank ? 1. : .85);
        const height=Math.min((low*.5-y-.47)*.47,radius*(.47+.69*hash(key+3)));
        if (height<.17) continue;
        pose.position.set(wx,y-.09,wz);
        pose.rotation.set(.48*hash(key+4)-.24,6.28*hash(key+5),.66*hash(key+6)-.33);
        pose.scale.set(radius,height,.77*radius);
        pose.updateMatrix();
        mesh.setMatrixAt(mesh.count++,pose.matrix);
      }
    }
    const drops=this.drops;
    drops.count=0;
    for(let i=0;i<this.pendants.count && drops.count<96;i+=4) {
      this.pendants.getMatrixAt(i,pose.matrix);
      const e=pose.matrix.elements;
      const x=e[12]!,z=e[14]!,y=e[13]!-e[5]!;
      const id=cell(Math.floor(x/4),Math.floor(z/4));
      const floor=terrainHeight(planes,x,z);
      if(water[id] || floor<1 || y-floor<1 || hash(id+371)>.44) continue;
      pose.matrix.makeScale(1,y-floor,1).setPosition(x,y,z);
      drops.setMatrixAt(drops.count++,pose.matrix);
    }
    publish(mesh);
    publish(this.pendants);
    publish(drops);
  }

  dispose() {
    for (const mesh of [this.mesh,this.pendants]) {
      mesh.removeFromParent();
      mesh.geometry.dispose();
      mesh.dispose();
    }
    (this.mesh.material as THREE.ShaderMaterial).dispose();
    this.drops.removeFromParent();
    this.drops.geometry.dispose();
    (this.drops.material as THREE.ShaderMaterial).dispose();
    this.drops.dispose();
  }
}
