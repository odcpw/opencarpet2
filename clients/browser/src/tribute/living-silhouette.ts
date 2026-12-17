function sameMask(pixels: Uint8Array, data: Uint8Array): boolean {
  for (let i=0; i<pixels.length; i++) if (!!pixels[i] !== !!data[4*i+3]) return false;
  return true;
}

// Only animations participate. The same pose often returns under a different
// selector or palette. Check every coverage bit before trusting the hash.
export class SilhouetteFrames {
  private readonly frames = new Map<number, {width: number; data: Uint8Array}>();
  private readonly limit: number;
  private bytes = 0;

  constructor(limit = 4 * 1024 * 1024) { this.limit = limit; }

  /** A miss returns the computed key so insertion needs no second hash. */
  restore(pixels: Uint8Array, width: number, data: Uint8Array): number | undefined {
    let key = width;
    for (let i=0; i<pixels.length; i++) key = Math.imul(key ^ Number(!!pixels[i]), 16777619);
    const found = this.frames.get(key);
    if (found && found.width === width && found.data.length === data.length && sameMask(pixels, found.data)) {
      this.frames.delete(key);
      this.frames.set(key, found);
      data.set(found.data);
      return undefined;
    }
    return key;
  }

  remember(key: number, width: number, data: Uint8Array): void {
    if (!data.length || data.length > this.limit || this.frames.has(key)) return;
    // Very small frames need a count bound as well as the byte budget.
    while (this.bytes + data.length > this.limit || this.frames.size >= 512) {
      const oldest = this.frames.keys().next().value!;
      this.bytes -= this.frames.get(oldest)!.data.length;
      this.frames.delete(oldest);
    }
    this.frames.set(key, { width, data: data.slice() });
    this.bytes += data.length;
  }
}

// Inflate a cut-out by solving -Δu = 4 with u=0 along its outline. For a disc
// the exact solution is R²-r², so sqrt(u) is the front of a sphere. Narrow
// antennae, disconnected limbs and holes each get their own local curvature.
// Only coverage enters the solve. Palette cycling and native shade changes
// never turn painted details into dents.
export class SilhouetteField {
  private coarse?: SilhouetteField;
  private mask=new Uint8Array(0);
  private depth = new Float32Array(0);
  private diagonal = new Float32Array(0);

  // RGBA stores a premultiplied, biased unit normal and the original binary
  // coverage. The latter also lets us skip unchanged animation silhouettes.
  write(pixels: Uint8Array, width: number, height: number, rgba: Uint8Array, frames?: SilhouetteFrames): boolean {
    const count=width*height;
    if (pixels.length!==count || rgba.length!==count*4) throw Error('Sprite relief dimensions disagree');
    if (sameMask(pixels, rgba)) return false;
    const key = frames?.restore(pixels, width, rgba);
    if (frames && key === undefined) return true;
    this.solve(pixels,width,height);
    const stride=width+2, z=this.depth, weight=this.diagonal;
    rgba.fill(0);
    for (let y=0, k=0;y<height;y++) {
      let j=(y+1)*stride+1;
      for (let x=0;x<width;x++,j++,k+=4) {
        if (!weight[j]) continue;
        const center=Math.max(0,z[j]!);
        const nx=(weight[j-1]?z[j-1]!: -center)-(weight[j+1]?z[j+1]!: -center);
        const ny=(weight[j+stride]?z[j+stride]!: -center)-(weight[j-stride]?z[j-stride]!: -center);
        const nz=4*Math.sqrt(center);
        const scale=127.5/Math.sqrt(.0001+nx*nx+ny*ny+nz*nz);
        rgba[k]=Math.round(127.5+nx*scale);
        rgba[k+1]=Math.round(127.5+ny*scale);
        rgba[k+2]=Math.round(127.5+nz*scale);
        rgba[k+3]=255;
      }
    }
    if (key !== undefined) frames?.remember(key, width, rgba);
    return true;
  }

  private solve(pixels:Uint8Array,width:number,height:number) {
    const stride=width+2, size=stride*(height+2);
    if (this.depth.length<size) {
      this.depth=new Float32Array(size);
      this.diagonal=new Float32Array(size);
    }
    const z=this.depth, weight=this.diagonal;
    z.fill(0,0,size);
    weight.fill(0,0,size);
    // The silhouette crosses a texel halfway to its empty neighbour. A
    // mirrored negative ghost value imposes zero at that crossing, adding
    // one to the diagonal for each missing side. Keep an empty outer ring.
    for (let y=0, k=0;y<height;y++) {
      let j=(y+1)*stride+1;
      for (let x=0;x<width;x++,j++,k++) {
        if (!pixels[k]) continue;
        const neighbours=Number(x>0 && !!pixels[k-1])+Number(x+1<width && !!pixels[k+1])
          +Number(y>0 && !!pixels[k-width])+Number(y+1<height && !!pixels[k+width]);
        weight[j]=1/(8-neighbours);
      }
    }
    // Nested iteration propagates the broad volume all the way to the
    // centre of a large sprite. Doubling the grid spacing scales u by four.
    const reduce=Math.min(width,height)>9;
    if (reduce) {
      const w=(width+1)>>1, h=(height+1)>>1;
      if (this.mask.length<w*h) this.mask=new Uint8Array(w*h);
      for (let y=0,k=0;y<height;y+=2) for(let x=0;x<width;x+=2,k++) {
        const j=y*width+x;
        const left=Number(!!pixels[j])+Number(y+1<height && !!pixels[j+width]);
        const right=x+1<width ? Number(!!pixels[j+1])+Number(y+1<height && !!pixels[j+width+1]) : 0;
        this.mask[k]=left+right>=2 ? 1 : 0;
      }
      const coarse=this.coarse ??= new SilhouetteField();
      coarse.solve(this.mask,w,h);
      const low=coarse.depth, row=w+2;
      for (let y=0;y<height;y++) {
        const origin=((y>>1)+1)*row+1, dy=(y&1) ? row : -row;
        for(let x=0,j=(y+1)*stride+1;x<width;x++,j++) {
          if (!weight[j]) continue;
          const a=origin+(x>>1), b=a+((x&1) ? 1 : -1);
          z[j]=.25*(9*low[a]!+3*(low[b]!+low[a+dy]!)+low[b+dy]!);
        }
      }
    }
    // Symmetric successive over-relaxation. Opposing sweeps avoid biasing
    // one side of an animated frame. Bound the work even for a full mask.
    const first=stride+1, last=size-first-1;
    const iterations=reduce ? 8 : 16;
    for (let sweep=0;sweep<iterations;sweep++) {
      const backwards=sweep%2!==0, step=backwards ? -1 : 1;
      const omega=sweep<2 || sweep>=iterations-2 ? 1 : 1.55;
      for (let j=backwards?last:first; j>=first && j<=last; j+=step) {
        if (!weight[j]) continue;
        const value=(4+z[j-1]!+z[j+1]!+z[j-stride]!+z[j+stride]!)*weight[j]!;
        z[j]=z[j]! + omega*(value-z[j]!);
      }
    }
  }
}
