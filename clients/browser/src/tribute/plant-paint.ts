import * as THREE from 'three';

const SIZE = 256;

/** Draw curved blades, seed and florets in a 256-unit square. Light is
 * premultiplied by area so a distant stem keeps its colour through the mips. */
export class PlantPaint {
  readonly pixels: Uint8Array;
  private layer = 0;

  constructor(layers: number) {
    this.pixels = new Uint8Array(SIZE*SIZE*4*layers);
  }

  page(layer: number): void {
    this.layer = layer;
  }

  spot(x: number, y: number, r: number, rgb: number, value: number, fold=0): void {
    const data=this.pixels;
    for (let j=Math.max(0,Math.ceil(y-r-.5)); j<=y+r+.5 && j<SIZE-1; j++) {
      for (let i=Math.max(1,Math.ceil(x-r-.5)); i<=x+r+.5 && i<SIZE-1; i++) {
        const a=Math.min(1,r+.5-Math.sqrt((i-x)**2+(j-y)**2));
        if (a<=0) continue;
        const at=4*((this.layer*SIZE+j)*SIZE+i);
        const pigment=value*a*(i<x ? 1-fold : 1+fold);
        const keep=1-a;
        data[at]=Math.min(255,data[at]!*keep+(rgb>>16)*pigment);
        data[at+1]=Math.min(255,data[at+1]!*keep+((rgb>>8)&255)*pigment);
        data[at+2]=Math.min(255,data[at+2]!*keep+(rgb&255)*pigment);
        data[at+3]=Math.min(255,data[at+3]!*keep+255*a);
      }
    }
  }

  /** Quadratic midrib. A blade broadens and then tapers. The culm and
   * flower stalks retain their width almost to the tip. */
  arc(x:number,y:number,u:number,v:number,tx:number,ty:number,
      radius:number,color:number,shade:number,light:number,blade=true): void {
    const count=Math.ceil(Math.hypot(u-x,v-y)+Math.hypot(tx-u,ty-v));
    for (let i=0; i<count; i++) {
      const t=i/count, s=1-t;
      const width=blade ? (.33+2.9*t)*s+.061 : 1-.39*t;
      this.spot(s*s*x+2*s*t*u+t*t*tx,s*s*y+2*s*t*v+t*t*ty,
        radius*width,color,shade+(light-shade)*t,blade ? .185 : .055);
    }
  }
}

export function plantTexture(data:Uint8Array): THREE.DataArrayTexture {
  const texture=new THREE.DataArrayTexture(data,SIZE,SIZE,data.length/(SIZE*SIZE*4));
  texture.magFilter=THREE.LinearFilter;
  texture.minFilter=THREE.LinearMipmapLinearFilter;
  texture.anisotropy=4;
  texture.generateMipmaps=texture.needsUpdate=true;
  return texture;
}
