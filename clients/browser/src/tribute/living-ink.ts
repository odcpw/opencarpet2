import * as THREE from 'three';

export type Pen = CanvasRenderingContext2D;
export type Paint = string | CanvasGradient;
export const TAU = Math.PI * 2;
export const gold = '#eac47e', ivory = '#fff1c2', ink = '#10161c';
export const ruby = ['#ffac86','#ee493a','#8a1829'];
export const azure = ['#adffff','#33c4dc','#155986'];


export function linear(c: Pen, y: number, h: number, stops: string[]) {
  const grad = c.createLinearGradient(0,y,0,y+h);
  stops.forEach((s,i) => grad.addColorStop(i/(stops.length-1),s));
  return grad;
}
export function brass(c: Pen, y: number, h: number) {
  return linear(c,y,h,['#fff5ce','#cf944e','#895d31','#f2d395','#916330']);
}
export function path(c: Pen, d: string, fill?: Paint, edge?: Paint, width = 1) {
  const p = new Path2D(d);
  if (fill) { c.fillStyle = fill; c.fill(p); }
  if (edge) { c.strokeStyle = edge; c.lineWidth = width; c.stroke(p); }
}
export function disc(c: Pen, x: number, y: number, r: number, fill?: Paint, edge?: Paint, width = 1) {
  c.beginPath(); c.arc(x,y,r,0,TAU);
  if (fill) { c.fillStyle = fill; c.fill(); }
  if (edge) { c.strokeStyle = edge; c.lineWidth = width; c.stroke(); }
}
export function label(c: Pen, text: string, x: number, y: number, size: number, color = ivory, max = 320) {
  c.save();
  c.textAlign = 'center'; c.textBaseline = 'middle';
  c.font = 'bold '+size+'px Georgia, "Liberation Serif", serif';
  c.shadowColor = '#03070a'; c.shadowBlur = 4; c.shadowOffsetY = 1.4;
  c.fillStyle = color; c.fillText(text,x,y,max);
  c.restore();
}
export function jewel(c: Pen, x: number, y: number, size: number, tones: string[]) {
  c.save(); c.translate(x,y); c.scale(size,size);
  path(c,'M-1 0 0 -1.28 1 0 0 1.28Z',ink,brass(c,-1,2),.23);
  path(c,'M-.78 0 0 -1 .78 0 0 1Z',linear(c,-.8,1.6,tones));
  path(c,'M-.78 0 0 -1 0 .19Z','#fff6');
  path(c,'M0 .19 .78 0 0 1Z','#0005');
  c.restore();
}

// A narrow texture per instrument keeps uploads independent of viewport size.
// The bottom strip shares the source's 640-wide interaction coordinates.
export class Instrument {
  readonly pen: Pen;
  private readonly texture: THREE.CanvasTexture;
  private readonly mesh: THREE.Mesh<THREE.PlaneGeometry,THREE.MeshBasicMaterial>;
  readonly w: number;
  readonly h: number;
  constructor(scene: THREE.Scene, w: number, h: number, scale: number, order = 1) {
    this.w=w; this.h=h;
    const canvas = document.createElement('canvas');
    canvas.width = w*scale; canvas.height = h*scale;
    this.pen = canvas.getContext('2d')!;
    this.pen.scale(scale,scale);
    this.texture = new THREE.CanvasTexture(canvas);
    this.texture.colorSpace = THREE.SRGBColorSpace;
    this.texture.generateMipmaps = false;
    this.texture.minFilter = THREE.LinearFilter;
    this.mesh = new THREE.Mesh(new THREE.PlaneGeometry(2,2),new THREE.MeshBasicMaterial({
      map: this.texture, transparent:true, depthTest:false, depthWrite:false, toneMapped:false,
    }));
    this.mesh.renderOrder = order;
    this.mesh.visible = false;
    scene.add(this.mesh);
  }
  set visible(value: boolean) { this.mesh.visible = value; }
  redraw(): Pen {
    this.texture.needsUpdate = true;
    this.pen.clearRect(0,0,this.w,this.h);
    return this.pen;
  }
  place(x: number,y: number,scale: number,width: number,height: number,vertical = scale) {
    const sx = scale*this.w/width, sy = vertical*this.h/height;
    this.mesh.scale.set(sx,sy,1);
    this.mesh.position.set(-1 + 2*x/width + sx,1 - 2*y/height - sy,0);
  }
  dispose() {
    this.mesh.removeFromParent(); this.mesh.material.dispose();
    this.mesh.geometry.dispose(); this.texture.dispose();
  }
}
