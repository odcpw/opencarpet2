import * as THREE from 'three';

export const vec = (x: number, y: number, z: number) => new THREE.Vector3(x, y, z);
export const radial = (radius: number, y: number, angle: number) => vec(radius*Math.cos(angle), y, radius*Math.sin(angle));

export function hash(seed: number): number {
  let n = Math.imul(seed ^ (seed >>> 16), 0x21f0aaad);
  n = Math.imul(n ^ (n >>> 15), 0x735a2d97);
  return ((n ^ (n >>> 15)) >>> 0) / 4294967296;
}

/** Build reusable, vertex-tinted shapes once. The fourth channel is wind response. */
export class Shape {
  private readonly points: number[] = [];
  private readonly pigment: number[] = [];
  private readonly uv: number[] = [];
  private readonly indices: number[] = [];

  vertex(p: THREE.Vector3, u: number, v: number, color: number, flex = 0): number {
    this.uv.push(u,v);
    this.pigment.push(color >> 16, (color >> 8) & 255, color & 255, flex);
    return this.points.push(p.x,p.y,p.z)/3 - 1;
  }

  quad(a: number, b: number, c: number, d: number): void {
    this.indices.push(a,b,c,a,c,d);
  }

  face(a: THREE.Vector3, b: THREE.Vector3, c: THREE.Vector3, color: number, flex = 0): void {
    const facing = b.clone().sub(a).cross(c.clone().sub(a));
    const nx = Math.abs(facing.x), ny = Math.abs(facing.y), nz = Math.abs(facing.z);
    for (const p of [a,b,c]) {
      const u = nx > ny && nx > nz ? p.z : p.x;
      const v = Math.max(nx,nz)>ny ? p.y : p.z;
      this.indices.push(this.vertex(p,u,v,color,flex));
    }
  }

  stone(center: THREE.Vector3, size: THREE.Vector3, seed: number) {
    const hull = new THREE.IcosahedronGeometry(1,size.x>.33 ? 1 : 0);
    const pos = hull.getAttribute('position');
    const at = (i: number) => {
      const p=vec(pos.getX(i),pos.getY(i),pos.getZ(i));
      // Fracture in object space, so adjacent facets retain a common edge.
      const wear=hash(seed+Math.round(p.x*171+p.z*701+p.y*503));
      p.multiplyScalar(.81+.39*wear);
      p.y=Math.min(p.y,.63+.27*p.x-.13*p.z)+.069*wear;
      p.x+=p.y*.23;
      return p.multiply(size).add(center);
    };
    for (let i=0; i<pos.count; i+=3) {
      const base = at(i), b = at(i+1), c = at(i+2);
      const warm = hash(seed+i);
      this.face(base,b,c,warm<.5 ? 0x968475 : 0x827c68);
    }
    hull.dispose();
  }

  finish(): THREE.BufferGeometry {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(this.points,3));
    geometry.setAttribute('pigment', new THREE.Uint8BufferAttribute(this.pigment,4,true));
    geometry.setAttribute('uv', new THREE.Float32BufferAttribute(this.uv,2));
    geometry.setIndex(this.indices);
    geometry.computeVertexNormals();
    return geometry;
  }
}
