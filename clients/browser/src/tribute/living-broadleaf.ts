import * as THREE from 'three';
import { hash, radial, Shape, vec } from './scenery-shape';

const TURN = Math.PI * 2;
const ANGLE = Math.PI * (3 - Math.sqrt(5));

/** One branchlet in plan view, including the fine woody stems.
 * A pair of alternate lateral shoots divide again into sprays. Each blade
 * folds along the midrib. Premultiply by coverage to keep the mips clean. */
export function leafTexture(olive=false): THREE.DataTexture {
  const size = 384;
  const pixels = new Uint8Array(size * size * 4);
  function mark(x:number, y:number, angle:number, length:number, width:number, light:number, wood=false) {
    const dx = Math.cos(angle), dy = Math.sin(angle);
    const r = length * .5;
    x += dx*r;
    y += dy*r;
    const w = Math.abs(dx)*r + Math.abs(dy)*width + 1;
    const h = Math.abs(dy)*r + Math.abs(dx)*width + 1;
    for (let j=Math.max(0,Math.floor(y-h)); j<Math.min(size,y+h); j++) {
      for (let i=Math.max(0,Math.floor(x-w)); i<Math.min(size,x+w); i++) {
        const u=((i-x)*dx+(j-y)*dy)/r, v=((j-y)*dx-(i-x)*dy)/width;
        if (Math.abs(u)>1 || Math.abs(v)>1) continue;
        const lobe = olive ? 0 : Math.cos(17*(u-.27*Math.abs(v)));
        if (!wood && v*v > (1-u*u)*(.74+.19*lobe+.24*u)) continue;
        const k=(j*size+i)*4;
        pixels[k]=255;
        pixels[k+1]=wood ? 86 : Math.min(255,light + 22*u + (v>0 ? 39 : 0) + 9*lobe);
        pixels[k+2]=wood ? 255 : 0;
        pixels[k+3]=wood ? 0 : Math.abs(v)<.12 ? 205 : lobe>0.86 ? 87 : 0;
      }
    }
  }
  function shoot(x:number,y:number,angle:number,length:number,key:number,order:number) {
    const count = [7,5,olive ? 10 : 7][order]!;
    mark(x,y,angle,length,[2.9,1.53,.85][order]!,0,true);
    for (let i=0; i<count; i++) {
      const id=key*11+i, t=olive && order===2 ? ((i>>1)+1)/5 : (i+2)/(count+1);
      const a=angle+(i%2 ? -1 : 1)*(.71+.66*hash(id+626))*(i===count-1 ? .26 : 1);
      const px=x+Math.cos(angle)*t*length, py=y+Math.sin(angle)*t*length;
      if (order<2) {
        const span=order===0 ? (120-67*t) : (53-24*t);
        shoot(px,py,a,span*(.79+.41*hash(id+421)),id,order+1);
      } else {
        const len=17+11*hash(id+31);
        const width=olive ? .157 : .245;
        mark(px,py,a,len,len*(width+.08*hash(id+78)),64+81*hash(id+801)+32*t);
      }
    }
  }
  shoot(191,5,1.49,246,50,0);
  const leaves = new THREE.DataTexture(pixels,size,size);
  leaves.anisotropy=4;
  leaves.minFilter=THREE.LinearMipmapLinearFilter;
  leaves.magFilter=THREE.LinearFilter;
  leaves.generateMipmaps=leaves.needsUpdate=true;
  return leaves;
}

/** Parallel transport the bark grain through a bend. A single shared ring
 * on the inside of the elbow prevents daylight leaking through the trunk. */
function bough(shape:Shape, points:THREE.Vector3[], radii:number[], sides:number, seed:number) {
  if (sides>5) {
    // Retain the fork points, rounding off the spaces between them. Reduce
    // the number of sections in the distant mesh, where a limb spans pixels.
    const path=new THREE.CatmullRomCurve3(points.slice());
    for (let i=points.length-1; i>0; i--) {
      const t=(i-.5)/(path.points.length-1);
      points.splice(i,0,path.getPoint(t));
      radii.splice(i,0,(radii[i]!+radii[i-1]!)*.5);
    }
  }
  let arc=0;
  const u=vec(0,0,1);
  for (let k=0; k<points.length; k++) {
    const point=points[k]!;
    const before=points[k-1] ?? point, after=points[k+1] ?? point;
    const axis=after.clone().sub(before).normalize();
    if (k===0 && Math.abs(u.dot(axis))>.9) u.set(1,0,0);
    u.addScaledVector(axis,-axis.dot(u)).normalize();
    const v=axis.clone().cross(u);
    arc+=point.distanceTo(before);
    for (let j=0; j<=sides; j++) {
      const angle=TURN*j/sides;
      const furrow=hash(seed+(j%sides));
      const r=radii[k]!*(.86+.26*furrow);
      const p=point.clone().addScaledVector(u,Math.cos(angle)*r).addScaledVector(v,Math.sin(angle)*r);
      const color=furrow>.62 ? 0x80644c : furrow<.2 ? 0x604d40 : 0x705942;
      const i=shape.vertex(p,j/sides,arc+hash(seed),color);
      if (k && j) shape.quad(i-sides-2,i-sides-1,i,i-1);
    }
  }
}

// Grow the woody midrib of every spray out from a real fork. Outer leaves
// droop on horizontal limbs, shoot upward at the top and turn toward gaps.
function sprays(shape:Shape, base:THREE.Vector3, azimuth:number, seed:number, radius:number, near:boolean) {
  for (let i=0; i<(near ? 13 : 6); i++) {
    const a=azimuth+i*ANGLE;
    const incline=(hash(seed+i*19)-.44)*1.91+Math.max(0,base.y-.48);
    const span=radius*(.83+.57*hash(seed+i+719))*(near ? 1 : 1.14);
    const out=radial(Math.cos(incline),Math.sin(incline),a);
    const rise=out.clone().multiplyScalar(span);
    const side=radial(1,0,a+Math.PI/2)
      .applyAxisAngle(out,(hash(seed+i+27)-.5)*2.57).multiplyScalar(span*.56);
    const start=base.clone().addScaledVector(rise,-.055);
    const tip=base.clone().add(rise);
    const warm=hash(seed+i+531);
    const leaf=warm<.25 ? 0x737944 : warm<.76 ? 0x4d6234 : 0x81863d;
    const l=shape.vertex(start.clone().sub(side),0,0,leaf,204);
    const r=shape.vertex(start.clone().add(side),1,0,leaf,204);
    const t=shape.vertex(tip.clone().add(side),1,1,leaf,255);
    const s=shape.vertex(tip.clone().sub(side),0,1,leaf,255);
    shape.quad(l,r,t,s);
  }
}

export function broadleaf(near:boolean): THREE.BufferGeometry {
  const shape=new Shape();
  const stem=[vec(0,-.11,0),vec(0,.029,0),vec(-.018,.137,.015),vec(-.003,.243,.032),
    vec(.038,.337,.02),vec(.061,.453,-.013),vec(.015,.57,-.006),vec(-.016,.725,.046)];
  bough(shape,stem,[.106,.069,.045,.038,.03,.022,.014,.004],near ? 11 : 5,76);
  for (let i=0; i<7; i++) {
    const a=i*ANGLE;
    if (near) {
      const knee=radial(.075,.014+hash(i+119)*.029,a);
      bough(shape,[stem[2]!,knee,radial(.113+hash(i+841)*.058,-.051,a+.17)],[.024,.023,.004],5,i+9);
    }
    const fork=stem[3+(i>>1)]!;
    const reach=(.32+.136*hash(91+i))*(1-i*.067);
    const elbow=radial(reach*.44,fork.y+.093+hash(i+812)*.035,a-.17);
    const end=radial(reach,.472+.051*i+.067*hash(i+21),a);
    const wrist=end.clone().lerp(elbow,.4).add(radial(.036,-.017,a+1.24));
    bough(shape,[fork,elbow,wrist,end],[.021,.015,.009,.0025],near ? 6 : 3,57*i);
    sprays(shape,end,a,633*i+41,.204,near);
    if (near) {
      // Epicormic shoots and the smaller side twigs break the smooth
      // underside of each crown, leaving open space beneath the low forks.
      sprays(shape,wrist,a+.21,469+i,.118,true);
      if (i%3===0) sprays(shape,elbow,a-.34,251+i,.103,true);
    }
    for (let j=0; j<3; j++) {
      const from=j===0 ? wrist : elbow;
      const angle=a+[-.5,.63,-.36][j]!;
      const reach2=reach*(j===0 ? 1.025 : j===1 ? .89 : .62);
      const tip=radial(reach2,Math.min(.876,end.y+.126*hash(i*31+j+198)+(j===0 ? -.113 : .074)),angle);
      const bend=from.clone().lerp(tip,.58).add(radial(.019,.021,angle+.58));
      if (near) bough(shape,[from,bend,tip],[.009,.005,.0015],4,181*i+j);
      else bough(shape,[from,tip],[.009,.0015],3,181*i+j);
      sprays(shape,tip,angle,123*i+j+463,j===0 ? .166 : .20,near);
    }
  }
  sprays(shape,stem[7]!,1.93,946,.22,near);
  return shape.finish();
}
