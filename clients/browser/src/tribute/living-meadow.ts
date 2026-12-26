import * as THREE from 'three';
import { plantLightGlsl, singeGlsl } from './plant-light';
import { plantWindGlsl } from './wind';
import { pastureGlsl } from './living-habitat';
import { grassBlades } from './grass-blades';
import { TRIBUTE_FLORA_LAYER } from './flora';

// A tile of low blades shared by the near field. Only the four live
// corner heights, diagonal, seed and density vary between instances.
const LIMIT=32*32;
function tuft() {
  const g=new THREE.InstancedBufferGeometry();
  const point:number[]=[], colour:number[]=[], stem:number[]=[], index:number[]=[];
  let seed=9725;
  const random=()=>((seed=Math.imul(seed,16807)>>>0)/4294967296);
  // Skewed, intersecting sprays, with a few real long blades above them.
  // Their roots are fitted to the live terrain triangles in the vertex shader.
  for(let i=0;i<62;i++) {
    const x=random(), z=random(), angle=i*2.39996;
    const span=.51+.21*random(), height=.69+random()*.73;
    const c=span*Math.cos(angle), s=span*Math.sin(angle);
    const start=point.length/3;
    index.push(start,start+1,start+2,start+2,start+1,start+3);
    for(let n=0; n<4; n++) {
      const u=n&1, v=n>>1;
      stem.push(x,z);
      point.push(c*(2*u-1),v*height,s*(2*u-1));
      colour.push(u,v,-1-i%4,v);
    }
  }
  for(let i=0;i<30;i++) {
    const x=.08+random()*3.84,z=.08+random()*3.84;
    const dry=random(), height=.29+.48*random();
    for(let j=0;j<6;j++) {
      const a=random()*6.2832, c=Math.cos(a), s=Math.sin(a);
      const w=.011+random()*.023, h=height*(.42+.58*random());
      const offset=.075+random()*.16;
      const u=THREE.MathUtils.clamp(x+offset*c,.035,3.965);
      const v=THREE.MathUtils.clamp(z+offset*s,.035,3.965);
      const start=point.length/3;
      index.push(start,start+1,start+2);
      point.push(-s*w,0,c*w,s*w,0,-c*w,c*h*.72,h,s*h*.72);
      for(const t of [0,0,1]) {
        stem.push(u*.25,v*.25);
        colour.push(.23+.32*dry,.35+.18*dry,.125+.076*dry,t);
      }
    }
  }
  g.setIndex(index);
  g.setAttribute('position',new THREE.Float32BufferAttribute(point,3));
  g.setAttribute('blade',new THREE.Float32BufferAttribute(colour,4));
  g.setAttribute('stem',new THREE.Float32BufferAttribute(stem,2));
  return g;
}

export class LivingMeadow {
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry,THREE.ShaderMaterial>;
  private readonly buffer=new THREE.InstancedInterleavedBuffer(new Float32Array(8*LIMIT),8)
    .setUsage(THREE.DynamicDrawUsage);

  private readonly plots=new Float32Array(8*LIMIT);
  private readonly frustum=new THREE.Frustum();
  private readonly viewProjection=new THREE.Matrix4();
  private readonly previous=new THREE.Matrix4();
  private readonly bound=new THREE.Sphere();
  private available=0;

  constructor(uniforms:THREE.ShaderMaterial['uniforms'], realm=false) {
    const geometry=tuft();
    geometry.setAttribute('plot',new THREE.InterleavedBufferAttribute(this.buffer,4,0));
    geometry.setAttribute('heights',new THREE.InterleavedBufferAttribute(this.buffer,4,4));
    geometry.instanceCount=0;
    const material=new THREE.ShaderMaterial({
      defines:realm ? { REALM_GROUND: 1 } : {},
      uniforms:{...uniforms,sprays:{value:grassBlades()}},side:THREE.DoubleSide,
      vertexShader:`
        ${plantLightGlsl}
        ${singeGlsl}
        attribute vec4 plot,heights,blade;
        attribute vec2 stem;
        uniform vec3 eye, sunDir, ambient;
        ${plantWindGlsl}
        uniform sampler2D lightField,erosion,runoff;
        ${pastureGlsl}
        uniform bool hasLight;
        varying vec3 pigment,cluster;
        void main(){
          vec2 st=fract(stem+plot.w*vec2(.159,.307));
          bool spray=blade.b<0.;
          cluster=vec3(blade.rg,-1.-blade.b);
          // Keep the full distribution of roots, including the plot edges.
          // Each side follows its own triangle, both see the same gust.
          vec2 origin=plot.xy+4.*st;
          vec2 spread=position.xz;
          if(plot.w>4.) spread=vec2(-spread.y,spread.x);
          if(spray) st=clamp(st+spread*.25,0.,1.);
          float diag=plot.z>.5?max(0.,st.x+st.y-1.):min(st.x,st.y);
          float h=heights.x+dot(heights.yz-heights.xx,st)+(heights.x+heights.w-heights.y-heights.z)*diag;
          vec2 ground=plot.xy+4.*st;
          vec3 root=vec3(ground.x,h-.055,ground.y);
          float fade=1.-smoothstep(22.,49.,distance(eye,root));
          vec4 incident=hasLight?texture2D(lightField,origin/1024.+.5/256.):vec4(1.,0.,0.,0.);
          vec3 slope=normalize(vec3(heights.x+heights.z-heights.y-heights.w,8.,
            heights.x+heights.y-heights.z-heights.w));
          float level=dot(heights,vec4(.25));
          float pockets=texture2D(erosion,(origin+level*vec2(.39,.81))/64.).b;
          vec4 basin=texture2D(runoff,origin/1024.+.5/256.);
          float moisture=soilMoisture(level,slope,sunDir,incident,pockets,basin);
          float wave=dot(origin,vec2(37.,-13.))*.006135923;
          float gust=movingGust(origin,1.);
          float growth=.39+.68*moisture+.17*sin(wave*3.-plot.w)+.095*sin(11.*wave);
          growth*=.31+.74*smoothstep(.05,.65,basin.a+.27*moisture-.36*basin.g);
          #ifdef REALM_GROUND
            // Clusters leave bare intervals even within a grass tile.
            // All vertices of a blade use the same root and survival test.
            float stand=basin.a*.65+.32*moisture+.52*(pockets-.5)+.18*sin(wave*2.);
            growth*=.78*smoothstep(.42,.94,stand);
          #endif
          vec3 above=spray ? vec3(.28*spread.y*blade.a,position.y,-.28*spread.x*blade.a) : position;
          bool night=ambient.r<.25;
          if(night) growth*=.71*(1.-smoothstep(22.,36.,distance(eye,root)));
          float burn=singe(vec3(origin.x,h,origin.y));
          vec3 p=root+above*fade*growth*(1.-.92*burn);
          // Short blades bend in the lee and turn a brighter face to
          // the sun as a wave flattens the seed heads.
          float bend=.079*gust*(.43+.57*incident.r);
          float tip=p.y-root.y;
          float flatten;
          vec2 wash=downwash(root,flatten).xy;
          p.xz+=(windDir*bend+.76*wash)*tip;
          p.y-=(.27*dot(wash,wash)+.55*flatten)*max(0.,tip);
          p.y-=.46*bend*bend*max(0.,tip);
          float rim=pow(max(0.,dot(normalize(root-eye),sunDir)),4.);
          vec3 light=vec3(.65,.71,.79)+vec3(.55,.41,.25)*rim;
          if(night) light=vec3(.203,.327,.532)+vec3(.14,.21,.39)*rim
            +vec3(.46,.211,.067)*incident.a;
          light*=1.+.34*bend*blade.a;
          light+=passingLight(p);
          light*=(.52+.58*incident.r)*(.57+.55*blade.a);
          vec3 tint=pasture(moisture);
          #ifndef REALM_GROUND
            if(night) tint=mix(vec3(.47,.44,.393),vec3(.19,.327,.247),moisture);
          #endif
          pigment=mix(blade.rgb,tint,.72)*light;
          if(spray) {
            cluster.z=mod(cluster.z+floor(plot.w),4.);
            pigment=light*mix(vec3(1.),tint*vec3(2.54,2.37,4.57),.72);
          }
          pigment=scorched(pigment,burn);
          gl_Position=projectionMatrix*viewMatrix*vec4(p,1.);
        }`,
      fragmentShader:`
        varying vec3 pigment,cluster;
        uniform highp sampler2DArray sprays;
        void main(){
          vec3 color=pigment;
          if(cluster.z>=0.) {
            vec4 grass=texture(sprays,vec3(cluster.xy,floor(cluster.z+.5)));
            if(grass.a<.32) discard;
            color*=grass.rgb/grass.a;
          }
          gl_FragColor=vec4(color,1.);
        }`,
    });
    this.mesh=new THREE.Mesh(geometry,material);
    this.mesh.name='Meadow';
    this.mesh.layers.set(TRIBUTE_FLORA_LAYER);
    this.mesh.frustumCulled=false;
  }

  add(x:number,z:number,a:number,b:number,c:number,d:number,seed:number) {
    const g=this.mesh.geometry;
    if(g.instanceCount>=LIMIT) return;
    this.buffer.array.set([x*4,z*4,(x+z)&1,seed*8,a*.5,b*.5,c*.5,d*.5],8*g.instanceCount++);
  }

  publish() {
    this.available=this.mesh.geometry.instanceCount;
    this.plots.set(this.buffer.array.subarray(0,8*this.available));
    this.previous.elements.fill(0);
    this.upload(this.available);
  }

  // This layer is excluded from reflection and light cameras. Compact its
  // instance stream before the main draw, keeping the sector cache intact
  // for a turn on the spot. Bounds include the longest blade and its sway.
  faceCamera(camera:THREE.PerspectiveCamera) {
    if(!this.available) return;
    const vp=this.viewProjection.multiplyMatrices(camera.projectionMatrix,camera.matrixWorldInverse);
    if(vp.equals(this.previous)) return;
    this.previous.copy(vp);
    this.frustum.setFromProjectionMatrix(vp);
    const plots=this.plots, visible=this.buffer.array, bound=this.bound;
    let count=0;
    for(let i=0;i<8*this.available;i+=8) {
      const a=plots[i+4]!, b=plots[i+5]!, c=plots[i+6]!, d=plots[i+7]!;
      const lo=Math.min(a,b,c,d), hi=Math.max(a,b,c,d);
      bound.center.set(plots[i]!+2,(lo+hi)*.5+.85,plots[i+1]!+2);
      bound.radius=5+(hi-lo)*.5;
      if(bound.center.distanceToSquared(camera.position)>(49+bound.radius)**2 ||
          !this.frustum.intersectsSphere(bound)) continue;
      for(let j=0;j<8;j++) visible[8*count+j]=plots[i+j]!;
      count++;
    }
    this.upload(count);
  }

  private upload(count:number) {
    this.mesh.geometry.instanceCount=count;
    this.mesh.visible=count>0;
    if(count) {
      this.buffer.clearUpdateRanges();
      this.buffer.addUpdateRange(0,count*8);
      this.buffer.needsUpdate=true;
    }
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.mesh.material.uniforms.sprays!.value.dispose();
    this.mesh.material.dispose();
  }
}
