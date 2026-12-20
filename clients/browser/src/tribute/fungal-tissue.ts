import * as THREE from 'three';
import { hash } from './scenery-shape';

const WIDTH=512, HEIGHT=160;
const TAU=2*Math.PI;
let pellicle:Uint8Array | undefined;

// Unroll the skin of the cap. U circles the stalk, V goes from the thin
// rolled lip to the crown. Put broken scales and the underlying fibres in
// the same height field so their highlights stay attached in flight.
function bakeSkin() {
  const count=WIDTH*HEIGHT;
  const height=new Float32Array(count);
  const data=new Uint8ClampedArray(4*count);
  const index=(x:number,y:number)=>Math.max(0,Math.min(HEIGHT-1,y))*WIDTH+(x&(WIDTH-1));
  const offsets=new Float32Array(WIDTH);
  for(let x=0;x<WIDTH;x++) offsets[x]=hash(x+7401)-.5;
  for(let y=0;y<HEIGHT;y++) for(let x=0;x<WIDTH;x++) {
    const k=index(x,y), v=y/HEIGHT, a=x*TAU/WIDTH;
    const shift=.022*Math.sin(5*a-4*v)+.007*Math.sin(11*a+8*v);
    const sector=a+shift+.035*Math.sin(a*2+v*2);
    const fibre=offsets[Math.floor(sector*WIDTH/TAU)&(WIDTH-1)]!;
    const wisps=.5*Math.sin(sector*69)+.32*Math.cos(sector*41+3*v)+.71*fibre;
    const streak=Math.sin(13*sector-3*v)+.4*Math.sin(23*a+4*v);
    const speck=hash(k+22890)-.5;
    height[k]=.48*streak+(.23+.51*(1-v))*wisps+.19*speck;
    data[k*4+2]=128+26*streak+42*wisps+37*speck;
  }
  // Retained fragments of a pale veil split into scalloped islands. The
  // radial spacing contracts toward the centre in this parameterisation.
  for(let i=0;i<760;i++) {
    const key=3175+13*i;
    const cx=hash(key)*WIDTH, cy=hash(key+1)*HEIGHT*.93;
    const v=cy/HEIGHT, r=.74+5.8*hash(key+2)**5*(.54+.68*v);
    const span=r*(1+.96*v)/(1.15-v*.86);
    const spin=hash(key+3)*TAU;
    const rough=hash(key+4);
    for(let y=Math.floor(cy-1.3*r);y<cy+1.3*r;y++) {
      if(y<=2 || y>=HEIGHT-3) continue;
      for(let x=Math.floor(cx-1.3*span);x<cx+1.3*span;x++) {
        const k=index(x,y), u=(x-cx)/span, t=(y-cy)/r;
        const a=Math.atan2(t,u);
        const d=Math.hypot(u,t)+.19*(hash(k+780)-.5)+.13*Math.sin(3*a+spin)+.09*Math.sin(7*a-spin);
        const veil=Math.min(1,4*(1-d))*(.54+.43*rough);
        if(veil<=0 || data[k*4+3]!>=255*veil) continue;
        height[k]=.89*veil+.61*(1-d)+.27*hash(k+510);
        data[k*4+3]=255*veil;
      }
    }
  }
  const h=(x:number,y:number)=>height[index(x,y)]!;
  for(let y=0;y<HEIGHT;y++) for(let x=0;x<WIDTH;x++) {
    const k=index(x,y);
    data[k*4]=128+91*(h(x-1,y)-h(x+1,y));
    data[k*4+1]=128+105*(h(x,y-1)-h(x,y+1));
  }
  return new Uint8Array(data.buffer);
}

export function mushroomSkin() {
  const skin=new THREE.DataTexture(pellicle ??= bakeSkin(),WIDTH,HEIGHT);
  skin.wrapS=THREE.RepeatWrapping;
  skin.minFilter=THREE.LinearMipmapLinearFilter;
  skin.magFilter=THREE.LinearFilter;
  skin.generateMipmaps=skin.needsUpdate=true;
  return skin;
}

// A small set of actual lamellae improves the silhouette from below.
// Long plates run into the stalk. Shorter ones fill the gaps as the
// circumference increases. A single indexed batch includes all four sizes.
export function mushroomGeometry() {
  const sides=56;
  // Radius, height, material, longitudinal coordinate.
  const rings = [
    [0,-.049,0,0],[.141,-.024,0,0],[.127,.036,0,.08],[.102,.123,0,.23],
    [.073,.277,0,.53],[.078,.418,0,.78],[.096,.484,0,.90],
    [.125,.53,1,.02],[.224,.55,1,.30],[.333,.53,1,.60],[.419,.49,1,.83],
    [.457,.459,1,.97],[.475,.449,1.6,0],[.48,.47,2,.04],
    [.465,.543,2,.14],[.427,.64,2,.29],[.372,.738,2,.44],[.304,.828,2,.58],
    [.232,.888,2,.71],[.151,.939,2,.82],[.083,.981,2,.91],[.035,.996,2,.963],[0,1,2,1],
  ] as const;
  const p:number[]=[], tissue:number[]=[], indices:number[]=[];
  function vertex(j:number,u:number,flute=0) {
    const [r,y,part,v]=rings[j]!;
    const a=(u%1)*TAU, sin=Math.sin(a),cos=Math.cos(a);
    const ripple=Math.sin(a*3+.64)+.35*Math.sin(a*8-3*y)+.2*Math.sin(a*12+1.);
    const root=Math.max(0,1-5.6*y);
    const radius=r*(1+.036*ripple+.11*root*Math.sin(a*7+.1));
    const h=y+r*r*(.154*ripple+.157*cos);
    const lean=.044*Math.sin(y*5.36);
    p.push(lean+radius*sin,h-flute*(.034+.015*sin),radius*cos);
    tissue.push(u,v,part,flute);
    return p.length/3-1;
  }

  const stride=sides+1;
  for (let j=0;j<rings.length;j++) for (let i=0;i<=sides;i++) {
    const id=vertex(j,i/sides);
    if(j===0 || i===0) continue;
    const a=id-stride-1;
    if(j>1) indices.push(a,a+1,id-1);
    if(j<rings.length-1) indices.push(a+1,id,id-1);
  }

  for(let i=0;i<sides;i++) {
    const start=(i&1) ? 9 : 7;
    const depth=.69+.31*hash(i+713);
    for(let j=start;j<=11;j++) {
      // A ridge has a convex cutting edge. Its two shoulders share
      // vertices with the ceiling of the gill cavity.
      const peak=vertex(j,(i+.5)/sides,depth*(j===11 ? .17 : j===start ? .42 : 1));
      if(j===start) continue;
      const a=stride*(j-1)+i, b=a+stride;
      indices.push(a,peak-1,b, b,peak-1,peak, peak-1,a+1,peak, peak,a+1,b+1);
    }
  }

  const geometry=new THREE.BufferGeometry();
  geometry.setAttribute('position',new THREE.Float32BufferAttribute(p,3));
  geometry.setAttribute('tissue',new THREE.Float32BufferAttribute(tissue,4));
  geometry.setIndex(indices);
  geometry.computeVertexNormals();
  const normals=geometry.getAttribute('normal') as THREE.BufferAttribute;
  const n=new THREE.Vector3(), m=new THREE.Vector3();
  // The texture needs a split at one meridian. Light it continuously.
  for(let j=0;j<rings.length;j++) {
    const a=j*stride,b=a+sides;
    if(j===0 || j===rings.length-1) {
      for(let i=a;i<=b;i++) normals.setXYZ(i,0,j ? 1 : -1,0);
    } else {
      n.fromBufferAttribute(normals,a).add(m.fromBufferAttribute(normals,b)).normalize();
      normals.setXYZ(a,n.x,n.y,n.z);
      normals.setXYZ(b,n.x,n.y,n.z);
    }
  }
  return geometry;
}
