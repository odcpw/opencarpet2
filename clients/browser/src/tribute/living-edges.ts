import * as THREE from 'three';
import type { TerrainPlanes } from '../original-world-data';
import { batch, publish } from './architectural-batch';
import type { BiomeId } from './atmosphere';
import { spellLightUniformsGlsl } from './world-lighting';

const cell=(x:number,z:number)=>(x&255)|((z&255)<<8);
const roof=(t:number)=>t===21 || t===22;
const fallsFrom=(h:number,a:number,b:number)=>Math.max(a,b)<h && Math.min(a,b)>=h-12;
const up=new THREE.Vector3(0,1,0);

// The profile is in radii along a unit axis. Keep a lip on each half-round
// tile so even an almost edge-on view has a broken skyline.
function ridge() {
  const profile=[new THREE.Vector2(0,0)];
  for(let i=0;i<6;i++){
    for(const [r,t] of [[1.06,0],[1.13,.04],[1.13,.14],[1,.21],[.89,1]] as const)
      profile.push(new THREE.Vector2(r,(i+t)/6));
  }
  profile.push(new THREE.Vector2(0,1));
  return new THREE.LatheGeometry(profile,12);
}

function finial() {
  const profile=[
    [0,0],[1,0],[1,.11],[.84,.15],[.82,.2],[.49,.26],[.46,.31],
    [.54,.34],[.52,.38],[.31,.43],[.32,.45],[.62,.5],[.74,.56],[.74,.61],
    [.61,.69],[.31,.76],[.16,.8],[.16,.84],[.27,.87],[.27,.92],[.12,.96],[0,1],
  ] as const;
  return new THREE.LatheGeometry(profile.map(([r,y])=>new THREE.Vector2(r,y)),14);
}

// L-shaped stone wrapping the two planes of a hipped wall corner. Its
// inner edges tuck slightly into the plaster. Local Y follows the diagonal.
function quoin() {
  const shape=new THREE.Shape();
  shape.moveTo(-1,.09);
  shape.lineTo(-1,-.16);
  shape.lineTo(.06,-.16);
  shape.lineTo(.16,-.06);
  shape.lineTo(.16,1);
  shape.lineTo(-.09,1);
  shape.lineTo(-.09,.09);
  shape.closePath();
  const g=new THREE.ExtrudeGeometry(shape,{depth:.91,bevelSegments:1,bevelThickness:.032,bevelSize:.026});
  g.rotateX(-Math.PI*.5);
  return g;
}

function edgeMaterial(biome:BiomeId,uniforms:THREE.ShaderMaterial['uniforms'],kind:'CLAY'|'QUOIN'|'COPPER') {
  return new THREE.ShaderMaterial({
    uniforms,side:THREE.DoubleSide,
    defines:{[kind]:1,...(biome==='day'?{DAY:1}:{})},
    vertexShader:`
      uniform vec3 eye;
      varying vec3 point,direction,base;
      varying float height;
      void main() {
        vec3 root=instanceMatrix[3].xyz;
        float fade=1.-smoothstep(60.,80.,length(root.xz-eye.xz));
        vec3 local=position;
        #ifdef COPPER
          local*=fade;
        #else
          local.xz*=fade;
        #endif
        point=(instanceMatrix*vec4(local,1.)).xyz;
        // Quoins shear down a slope. Inverse transpose preserves the
        // horizontal joints and keeps mirrored faces lit from the same side.
        direction=normalize(transpose(inverse(mat3(instanceMatrix)))*normal);
        base=instanceColor;
        height=position.y;
        gl_Position=projectionMatrix*viewMatrix*vec4(point,1.);
      }`,
    fragmentShader:`
      uniform sampler2D lightField;
      uniform highp sampler2DArray landscape;
      uniform vec3 eye, sunDir, fogColor;
      uniform float fogDensity;
      varying vec3 point,direction,base;
      varying float height;
      ${spellLightUniformsGlsl}
      void main() {
        vec4 field=texture2D(lightField,point.xz/1024.+.5/256.);
        vec2 uv=point.xz+point.y*vec2(.375,.625);
        vec4 pores=texture(landscape,vec3(uv*.5,2.));
        vec4 wear=texture(landscape,vec3(uv*.125,2.));
        vec3 v=normalize(eye-point);
        vec3 n=normalize(direction+.29*vec3(pores.rg-.5,wear.g-.5));
        vec3 color=base*(.42+.58*pores.b+.41*wear.b+.14*pores.a);
        float gloss=.052;
        #ifdef QUOIN
          float joint=min(height,1.-height);
          color*=.76+.34*smoothstep(-.04,.104,joint);
          color*=1.+.64*(pores.b-.5)+.43*(wear.a-.81);
        #endif
        #ifdef CLAY
          float lip=fract(height*6.);
          color*=.74+.32*smoothstep(.17,.45,lip);
          gloss=.11;
        #endif
        #ifdef COPPER
          float collar=step(abs(height-.34),.041)+step(abs(height-.86),.047);
          float green=smoothstep(.39,.63,wear.b+.36*(pores.a-.65));
          color=mix(mix(color,vec3(.204,.38,.321),green),vec3(1.,.698,.286),collar);
          gloss=.55+.2*collar;
        #endif
        float diffuse=max(0.,dot(n,sunDir));
        float spec=pow(max(0.,dot(n,normalize(v+sunDir))),39.);
        float rim=pow(1.-clamp(abs(dot(n,v)),0.,1.),3.);
        #ifdef DAY
          vec3 light=vec3(.56,.596,.69)*(.75+.25*field.r)+vec3(1.21,.697,.306)*diffuse;
          vec3 reflection=vec3(1.,.75,.43)*(spec+.27*rim)*gloss;
        #else
          vec3 light=vec3(.165,.218,.341)+vec3(.29,.41,.68)*diffuse+vec3(.77,.29,.058)*field.a;
          vec3 reflection=vec3(.32,.52,.71)*(spec+.12*rim)*gloss;
        #endif
        light*=.91+.19*n.y;
        for(int i=0;i<4;i++){
          if(i>=activeLights) break;
          vec3 d=spellLightPos[i]-point;
          light+=spellLightColor[i]*max(0.,dot(n,normalize(d)))/(1.+.005*dot(d,d));
        }
        float haze=length(eye-point)*fogDensity;
        gl_FragColor=vec4(mix(color*light+reflection,fogColor,1.-exp(-haze*haze)),1.);
      }`,
  });
}

/** Find the actual ridges from the live height field. A diagonal is valid
 * only if it is an edge of both original triangles. Flat plateaux, damaged
 * corners and walls painted with a roof tile do not acquire roof caps. */
export class LivingEdges {
  readonly group=new THREE.Group();
  private readonly rolls: THREE.InstancedMesh;
  private readonly tips: THREE.InstancedMesh;
  private readonly quoins: THREE.InstancedMesh;
  private readonly origin=new THREE.Vector3();
  private readonly u=new THREE.Vector3();
  private readonly axis=new THREE.Vector3();
  private readonly w=new THREE.Vector3();
  private readonly matrix=new THREE.Matrix4();
  private readonly color=new THREE.Color();

  constructor(biome:BiomeId,uniforms:THREE.ShaderMaterial['uniforms']) {
    this.rolls=batch(ridge(),edgeMaterial(biome,uniforms,'CLAY'),384);
    this.tips=batch(finial(),edgeMaterial(biome,uniforms,'COPPER'),96);
    this.quoins=batch(quoin(),edgeMaterial(biome,uniforms,'QUOIN'),1440);
    this.rolls.name='Ridge tiles';
    this.tips.name='Copper caps';
    this.quoins.name='Corner stones';
    this.group.add(this.rolls,this.tips,this.quoins);
  }

  private put(mesh:THREE.InstancedMesh,tint:number) {
    if(mesh.count>=mesh.instanceMatrix.count) return;
    this.matrix.makeBasis(this.u,this.axis,this.w).setPosition(this.origin);
    mesh.setMatrixAt(mesh.count,this.matrix);
    mesh.setColorAt(mesh.count++,this.color.setHex(tint,THREE.LinearSRGBColorSpace));
  }

  private roll(x:number,z:number,h:number,dx:number,dz:number,rise:number) {
    this.origin.set(4*x,h*.5+.09,4*z);
    this.axis.set(4*dx,-rise*.5,4*dz);
    this.u.crossVectors(up,this.axis).setLength(.298);
    this.w.crossVectors(this.u,this.axis).setLength(.298);
    this.put(this.rolls,0xdf8655);
  }

  private corner(x:number,z:number,h:number,dx:number,dz:number,rise:number) {
    const count=Math.ceil(rise*.5/.72);
    const width=4/count;
    for(let i=0;i<count;i++){
      const pos=i/count;
      const cap=i===0 || i===Math.floor(count*.45) || i===count-1;
      // The narrow return of the corner bank carries a pane at
      // mid-height. Do not let a long stone cover its reveal.
      const narrow=pos<.71 && (i+1)/count>.5;
      const size=Math.min(narrow ? .39 : .68,(i+.65)*width)*(cap?1.10:1.);
      this.origin.set(4*(x+dx*pos),.5*(h-rise*pos),4*(z+dz*pos));
      this.u.set(dx*size*((i&1) ? .74 : 1.),0,0);
      this.w.set(0,0,dz*size*((i&1) ? 1. : .74));
      this.axis.set(dx*width,-rise*.5/count,dz*width).multiplyScalar(.982);
      this.put(this.quoins,cap ? 0xf2c493 : i%3===0 ? 0xd7ad8b : 0xe9ceb0);
    }
  }

  fit(p:TerrainPlanes,x:number,z:number) {
    const h=p.heights, types=p.types, tile=types[cell(x,z)]!;
    const a=h[cell(x,z)]!, b=h[cell(x+1,z)]!, c=h[cell(x,z+1)]!, d=h[cell(x+1,z+1)]!;
    const high=Math.max(a,b,c,d), low=Math.min(a,b,c,d);
    const rise=high-low;
    if(!rise) return;
    if(a+b+c+d===high+3*low) {
      const i=b===high || d===high ? 1 : 0, j=c===high || d===high ? 1 : 0;
      if(((x+i+z+j)&1)===0) {
        if(tile===27 && rise>=8) this.corner(x+i,z+j,high,1-2*i,1-2*j,rise);
        if(roof(tile) && rise<=12) this.roll(x+i,z+j,high,1-2*i,1-2*j,rise);
      }
    }
    if(!roof(tile) || a!==high || rise>12) return;
    // Visit just the east and south edge to give each ridge one owner.
    const north=cell(x,z-1), west=cell(x-1,z);
    if(b===a && c<a && d<a && roof(types[north]!) &&
        fallsFrom(a,h[north]!,h[cell(x+1,z-1)]!)) this.roll(x,z,a,1,0,0);
    if(c===a && b<a && d<a && roof(types[west]!) &&
        fallsFrom(a,h[west]!,h[cell(x-1,z+1)]!)) this.roll(x,z,a,0,1,0);
    if(((x+z)&1) || !roof(types[cell(x-1,z)]!) || !roof(types[cell(x,z-1)]!) ||
        !roof(types[cell(x-1,z-1)]!)) return;
    // Only a summit or an end of a ridge receives a copper cap.
    let level=0;
    for(let j=-1;j<=1;j++) for(let i=-1;i<=1;i++){
      if(!i && !j) continue;
      const drop=a-h[cell(x+i,z+j)]!;
      if(drop<0 || drop>12 || (drop===0 && ++level>1)) return;
    }
    this.origin.set(4*x,.5*a+.022,4*z);
    this.u.set(.47,0,0);
    this.w.set(0,0,.47);
    this.axis.set(0,level?1.02:1.41,0);
    this.put(this.tips,0xb36a37);
  }

  clear() {
    this.rolls.count=this.tips.count=this.quoins.count=0;
  }

  publish() {
    publish(this.rolls);publish(this.tips);publish(this.quoins);
  }

  dispose() {
    for(const mesh of [this.rolls,this.tips,this.quoins]) {
      mesh.dispose();mesh.geometry.dispose();
      (mesh.material as THREE.Material).dispose();
    }
  }
}
