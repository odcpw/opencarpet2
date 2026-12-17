import type { Scene } from 'three';
import type { TerrainPlanes } from '../original-world-data';
import { mapTileColor, type splitMapProjection } from '../original-split-map';
import type { ChartPainter } from '../original-hud';
import { Instrument, TAU, brass, disc, gold, ink, ivory, jewel, label, path, ruby, type Pen } from './living-ink';

export const MAP_WIDTH = 386;

// The native chart has 191 by 200 terrain samples and two divider columns.
// Keep the same click space and give spare widescreen pixels to the live view.
export function chartWidth(width: number, height: number) {
  return Math.min(width / 640, height / 480) * MAP_WIDTH;
}

export function chartPoint(x: number, y: number, width: number, height: number): [number,number] {
  const w = chartWidth(width,height);
  if (x<0 || x>=w || y<0 || y>=height) return [-1,-1];
  return [x * MAP_WIDTH / w, y * 480 / height];
}

export interface ChartSurface {
  planes: TerrainPlanes;
  colors: Uint8Array;
  shades: Uint8Array;
  cave: boolean;
  projection: ReturnType<typeof splitMapProjection>;
}

// Align the middle of each 2 × 2.4 chart pixel with its native tile sample.
// A tile spans 256 map units. The same basis rotates the view across seams.
export function chartToTile({rowX,rowY,stepX,stepY,sin,cos}: ChartSurface['projection']) {
  return [stepX/(2*256),stepY/(2*256),-sin/(2.4*256),cos/(2.4*256),
    (rowX-(stepX-sin)/2)/256,(rowY-(stepY+cos)/2)/256];
}

const W = 256, H = 256;
function canvas(width: number, height: number) {
  const sheet = document.createElement('canvas');
  sheet.width = width;
  sheet.height = height;
  return sheet;
}

function drawFrame(c: Pen) {
  const finish = brass(c,0,480);
  c.lineWidth = 4;
  c.strokeStyle = ink;
  c.strokeRect(1,1,384,478);
  c.lineWidth = 1.2;
  c.strokeStyle = finish;
  c.strokeRect(2,2,382,476);
  c.lineWidth = .55;
  c.strokeStyle = '#edce8eaa';
  c.strokeRect(6,6,374,468);
  for (let i=0;i<4;i++) {
    c.save();
    c.translate(i&1 ? MAP_WIDTH : 0, i&2 ? 480 : 0);
    c.scale(i&1 ? -1 : 1, i&2 ? -1 : 1);
    c.fillStyle = '#f1cf8ed9';
    for (let j=4;j<30;j++) {
      const length = j%5===0 ? 3.3 : 1.45;
      if (j<24) c.fillRect(j*8,3,.65,length);
      c.fillRect(3,j*8,length,.65);
    }
    path(c,'M2 2H33L20 7 15 7 7 15 7 20 2 33Z',ink,finish,.9);
    path(c,'M6 6L12 6 6 12Z',ivory);
    path(c,'M9 23L13 13 23 9 17 17Z',ink,gold,.7);
    c.restore();
  }
}

// Work in the current level palette. A narrow contour between different
// materials and directional relief keep shorelines legible while rotating.
class Survey {
  readonly image = canvas(W,H);
  private readonly pixels = new ImageData(W,H);
  private readonly luma = new Float32Array(W*H);
  private readonly last = new Uint8Array(W*H);
  private readonly colors = new Uint8Array(768);
  private pattern?: CanvasPattern;

  draw(c: Pen, surface: ChartSurface, palette: Uint8Array, biome: string) {
    const { planes, shades, colors, cave } = surface;
    let changed = !this.pattern;
    for (let i=0;!changed && i<768;i++) changed = this.colors[i]!==palette[i];
    for (let i=0;i<W*H;i++) {
      const index=mapTileColor(i,planes,shades,colors,cave);
      if (this.last[i]!==index) changed=true;
      this.last[i]=index;
    }
    if (changed) {
      this.paint(palette,biome);
      this.pattern=c.createPattern(this.image,'repeat')!;
    }
    this.pattern!.setTransform(new DOMMatrix(chartToTile(surface.projection)).inverse());
    c.fillStyle=this.pattern!;
    c.fillRect(0,0,382,480);
  }

  private paint(palette: Uint8Array, biome: string) {
    this.colors.set(palette);
    const l=this.luma, rgba=this.pixels.data;
    for (let i=0;i<l.length;i++) {
      const p=3*this.last[i]!;
      l[i]=palette[p]!*.27+palette[p+1]!*.61+palette[p+2]!*.12;
    }
    for (let i=0;i<l.length;i++) {
      const x=i%W, p=this.last[i]!*3;
      const r=palette[p]!,g=palette[p+1]!,b=palette[p+2]!;
      const up=l[(i-W)&65535]!, down=l[(i+W)&65535]!;
      const left=l[x?i-1:i+W-1]!, right=l[x<W-1?i+1:i-W+1]!;
      const slope=Math.min(32,Math.max(-32,(down+right-left-up)*.28));
      const contour=Math.min(1,Math.max(0,Math.abs(l[i]!-(up+down+left+right)*.25)-13)/28);
      const grain=((i*2137%431)/431-.5)*5;
      const shade=slope-15*contour+grain;
      let red,green,blue;
      if (biome==='cave') {
        const heat=r>g*1.5 && r>24;
        red=heat ? 133+r*.84 : 8+l[i]!*.97;
        green=heat ? 36+r*.45 : 17+l[i]!*1.24;
        blue=heat ? 15+r*.12 : 24+l[i]!*1.31;
      } else if (biome==='fire_night') {
        red=29+r*1.27; green=15+g*1.10; blue=27+b*1.04;
      } else if (biome==='night') {
        red=12+r*1.42; green=27+g*1.31; blue=35+b*1.14;
      } else if (b>r*1.16 && b>g*1.07) {
        const water=(l[i]!+(up+down+left+right)*.46)/2.84;
        red=5+water*.30; green=32+water*.73; blue=49+water*.63;
      } else {
        red=r*.95+g*.11+15; green=g*.96+13; blue=b*.81+16;
      }
      rgba[i*4]=red+shade;
      rgba[i*4+1]=green+shade*.9;
      rgba[i*4+2]=blue+shade*.67;
      rgba[i*4+3]=255;
    }
    this.image.getContext('2d')!.putImageData(this.pixels,0,0);
  }
}

export class LivingChart implements ChartPainter {
  readonly layer: Instrument;
  private readonly survey = new Survey();
  private readonly symbols = new Map<number, HTMLCanvasElement>();
  private readonly frame = canvas(MAP_WIDTH*2,960);
  private readonly palette = new Uint8Array(768);
  private level = '';
  private get c() { return this.layer.pen; }

  private readonly biome: string;

  constructor(scene: Scene, biome: string) {
    this.biome = biome;
    this.layer=new Instrument(scene,MAP_WIDTH,480,2);
    const c=this.frame.getContext('2d')!;
    c.scale(2,2);
    const gradient=c.createRadialGradient(193,240,84,193,240,303);
    gradient.addColorStop(0,'#06152100');
    gradient.addColorStop(.67,'#04132222');
    gradient.addColorStop(1,'#03091796');
    c.fillStyle=gradient;
    c.fillRect(0,0,386,480);
    drawFrame(c);
  }

  resize(width: number, height: number) {
    this.layer.place(0,0,chartWidth(width,height)/MAP_WIDTH,width,height,height/480);
  }

  begin(surface: ChartSurface, palette: Uint8Array, level: string) {
    this.layer.visible=true;
    if (this.palette.some((v,i)=>palette[i]!==v)) {
      this.palette.set(palette);
      this.symbols.clear();
    }
    this.level=level;
    const c=this.layer.redraw();
    c.fillStyle=ink;
    c.fillRect(0,0,MAP_WIDTH,480);
    this.survey.draw(c,surface,palette,this.biome);
    this.decorate(c);
    c.save();
    c.beginPath();
    c.rect(0,0,382,480);
    c.clip();
    c.lineJoin='round';
  }

  private color(index:number) {
    const p=index*3;
    return 'rgb('+this.palette[p]+','+this.palette[p+1]+','+this.palette[p+2]+')';
  }

  dot(x:number,y:number,size:number,index:number,blended:boolean) {
    const c=this.c;
    c.globalAlpha=blended ? .54 : 1;
    disc(c,(x+size*.5)*2,(y+size*.5)*2.4,Math.max(1.25,size),this.color(index),'#070e16bd',.65);
    c.globalAlpha=1;
  }

  name(x:number,y:number,text:string,index:number) {
    this.dot(x,y,1,index,false);
    const c=this.c;
    c.font='bold 10px Georgia,serif';
    const width=Math.min(143,c.measureText(text).width+12);
    const cx=Math.min(376-width/2,Math.max(6+width/2,2*x+6+width/2));
    const cy=Math.min(465,Math.max(15,y*2.4+5));
    c.fillStyle='#08121de8';
    c.fillRect(cx-width/2,cy-7,width,14);
    c.fillStyle=this.color(index);
    c.fillRect(cx-width/2,cy-7,2,14);
    label(c,text,cx,cy,10,ivory,width-6);
  }

  symbol(id:number,x:number,y:number,w:number,h:number,indices:Uint8Array,mask:Uint8Array) {
    let art=this.symbols.get(id);
    if (!art) {
      art=canvas(w,h);
      const pixels=new ImageData(w,h);
      for(let i=0;i<w*h;i++) {
        const p=indices[i]!*3;
        pixels.data[i*4]=this.palette[p]!;
        pixels.data[i*4+1]=this.palette[p+1]!;
        pixels.data[i*4+2]=this.palette[p+2]!;
        pixels.data[i*4+3]=mask[i]?255:0;
      }
      art.getContext('2d')!.putImageData(pixels,0,0);
      this.symbols.set(id,art);
    }
    this.c.drawImage(art,x*2,y*2.4,w*2,h*2.4);
  }

  arrow(vertices: readonly {x:number;y:number}[], index:number) {
    const c=this.c;
    const shape=vertices.map(({x,y},i)=>(i?'L':'M')+(x*2)+' '+(y*2.4)).join('')+'Z';
    c.save();
    c.globalAlpha=.23;
    path(c,shape,this.color(index));
    c.globalAlpha=1;
    path(c,shape,undefined,ink,2.8);
    path(c,shape,undefined,this.color(index),1.65);
    c.restore();
  }

  mark(x:number,y:number,index:number) {
    disc(this.c,x*2,y*2.4,3.4,undefined,ink,2.1);
    disc(this.c,x*2,y*2.4,3.4,undefined,this.color(index),1.15);
  }

  finish() {
    const c=this.c;
    c.restore();
    // Preserve the source sight at (94,100), including when the player turns.
    c.save();
    c.translate(188,240);
    for (let i=0;i<4;i++) {
      path(c,'M0 8V21',undefined,ink,2);
      path(c,'M0 8V21',undefined,ivory,.92);
      c.rotate(TAU/4);
    }
    disc(c,0,0,7.4,'#11161dad',gold,.8);
    path(c,'M0 -6L4 4 0 2 -4 4Z',ivory);
    c.restore();
  }

  private decorate(c: Pen) {
    c.drawImage(this.frame,0,0,386,480);
    if (this.level) {
      c.save();
      c.translate(193,0);
      c.font='bold 13px Georgia,serif';
      const half=Math.min(120,Math.ceil(c.measureText(this.level).width*.5)+26);
      path(c,`M${-half-8} 2H${half+8}L${half} 10V23L${half-7} 30H${7-half}L${-half} 23V10Z`,
        '#101d26f7',brass(c,0,30),1.15);
      jewel(c,-half+10,16,3,ruby);
      jewel(c,half-10,16,3,ruby);
      label(c,this.level,0,16,13,ivory,2*half-36);
      c.restore();
    }
  }
}
