import { DataTexture, RedIntegerFormat, UnsignedIntType } from 'three';

const SIZE=64, CELL=1024/SIZE, CAPACITY=32;

// The burn list is short but evaluating every entry on every terrain pixel
// scales with screen area times the number of impacts. Use a conservative
// broad phase instead. One bit per active mark, including torus crossings.
export class ScorchGrid {
  private readonly bits=new Uint32Array(SIZE*SIZE);
  private readonly bounds=new Int32Array(4*CAPACITY);
  private count=-1;
  readonly texture=new DataTexture(this.bits,SIZE,SIZE,RedIntegerFormat,UnsignedIntType);

  update(count:number, centers:Float32Array, radii:Float32Array) {
    if (count>CAPACITY) throw Error('Scorch list exceeds grid capacity');
    const box=this.bounds;
    let dirty=this.count!==count;
    for (let i=0;i<count;i++) {
      const x=centers[2*i]!, z=centers[2*i+1]!, r=radii[i]!;
      const x0=Math.floor((x-r)/CELL), x1=Math.floor((x+r)/CELL);
      const z0=Math.floor((z-r)/CELL), z1=Math.floor((z+r)/CELL);
      const k=4*i;
      if (x0===box[k] && x1===box[k+1] && z0===box[k+2] && z1===box[k+3]) continue;
      box[k]=x0; box[k+1]=x1; box[k+2]=z0; box[k+3]=z1;
      dirty=true;
    }
    if (!dirty) return;
    this.count=count;
    this.bits.fill(0);
    for (let i=0;i<count;i++) {
      const k=4*i;
      for (let z=box[k+2]!;z<=box[k+3]!;z++) {
        for (let x=box[k]!;x<=box[k+1]!;x++) {
          const cell=(z&(SIZE-1))*SIZE+(x&(SIZE-1));
          this.bits[cell]=this.bits[cell]! | (1<<i);
        }
      }
    }
    this.texture.needsUpdate=true;
  }
}

export const scorchGridGlsl=`
  uniform highp usampler2D scorchGrid;
  highp uint scorchNear(vec2 world) {
    ivec2 cell=ivec2(floor(world/${CELL}.)) & ivec2(${SIZE-1});
    return texelFetch(scorchGrid,cell,0).r;
  }
  int nextScorch(inout highp uint bits) {
    // GLSL ES 3.00 lacks findLSB. The isolated bit is exactly a power
    // of two, so rounding log2 is sufficient even for the high bit.
    highp uint low=bits & (~bits + 1u);
    bits ^= low;
    return int(round(log2(float(low))));
  }
`;
