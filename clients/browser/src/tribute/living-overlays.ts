import type { Scene } from 'three';
import type { HudOverlays, OriginalHudState, SorcererWorldLabel } from '../original-hud';
import { LivingChart, type ChartSurface } from './living-chart';
import { Instrument, azure, brass, disc, gold, ink, ivory, jewel, label, linear, path, type Pen } from './living-ink';

function plaque(c: Pen, x:number, y:number, w:number, h:number) {
  c.save();
  c.translate(x,y);
  const notch=Math.min(6,h*.27);
  const outline=`M${notch} 0H${w-notch}L${w} ${notch}V${h-notch}L${w-notch} ${h}H${notch}L0 ${h-notch}V${notch}Z`;
  path(c,outline,linear(c,0,h,['#243643fa','#0e1821f7','#0c131cf7']),ink,2.4);
  path(c,outline,undefined,brass(c,0,h),.92);
  path(c,`M${notch+2} 2H${w-notch-2}`,undefined,'#ffebb438',.65);
  c.restore();
}

export function wrapCaption(text:string, width:number, measure:(word:string)=>number) {
  const lines:string[]=[];
  let line='';
  for (const word of text.trim().split(/\s+/)) {
    const next=line ? line+' '+word : word;
    if (line && measure(next)>width) { lines.push(line); line=word; }
    else line=next;
  }
  if (line) lines.push(line);
  return lines;
}

// Labels and messages are uploaded only when the original painter actually
// draws one. The moving split chart gets its own smaller texture.
export class LivingOverlays implements HudOverlays {
  surface?: ChartSurface;
  private chart?: LivingChart;
  private text?: Instrument;
  private needsClear=true;
  private width=640;
  private height=480;
  private palette!: Uint8Array;
  private split=false;
  private noticeY=0;

  private readonly scene: Scene;
  private readonly biome: string;

  constructor(scene: Scene, biome: string) {
    this.scene = scene;
    this.biome = biome;
  }

  resize(w:number,h:number) {
    this.width=w;
    this.height=h;
    this.chart?.resize(w,h);
    const scale=Math.min(w/640,h/480);
    this.text?.place((w-640*scale)/2,0,scale,w,h,this.split?h/480:scale);
  }

  begin(state: OriginalHudState, palette: Uint8Array) {
    this.palette=palette;
    this.needsClear=true;
    if (this.text) this.text.visible=false;
    this.split=!!state.world_map;
    this.noticeY=this.split || state.death_view ? 53 : 96;
    if (!state.world_map || !state.hud) {
      if (this.chart) this.chart.layer.visible=false;
      return;
    }
    if (!this.chart) {
      this.chart=new LivingChart(this.scene,this.biome);
      this.chart.resize(this.width,this.height);
    }
    if (!this.surface) throw new Error('Missing chart terrain');
    this.chart.begin(this.surface,palette,state.levelName ?? '');
    return this.chart;
  }

  private pen() {
    if (!this.text) this.text=new Instrument(this.scene,640,480,2,3);
    if (this.needsClear) {
      this.resize(this.width,this.height);
      this.text.redraw();
      this.text.visible=true;
      this.needsClear=false;
    }
    return this.text.pen;
  }

  private color(index:number) {
    const p=index*3;
    return 'rgb('+this.palette[p]+','+this.palette[p+1]+','+this.palette[p+2]+')';
  }

  hint(text:string,x:number,y:number) {
    const c=this.chart!.layer.pen;
    c.font='bold 11px Georgia,serif';
    const lines=wrapCaption(text,164,s=>c.measureText(s).width);
    const width=Math.ceil(Math.max(32,...lines.map(l=>c.measureText(l).width)))+28;
    const height=12+lines.length*13;
    const left=Math.max(12,Math.min(373-width,x-width*.5));
    // Keep the player sight clear when the subject is just below it.
    const top=y>218 && y<335 ? y+52 : y>152 ? y-height-52 : y+52;
    const pinX=Math.min(left+width-10,Math.max(left+10,x));
    const pinY=top>y ? top : top+height;
    const leader=`M${x} ${y}L${pinX} ${pinY}`;
    path(c,leader,undefined,ink,2.6);
    path(c,leader,undefined,ivory,.93);
    disc(c,x,y,5.2,undefined,ink,2.1);
    disc(c,x,y,5.2,undefined,gold,1.1);
    disc(c,x,y,1.75,ivory,ink,.8);
    plaque(c,left,top,width,height);
    lines.forEach((l,i)=>label(c,l,left+width/2,top+13+i*13,11,ivory,width-12));
  }

  notice(text:string) {
    const c=this.pen();
    c.font='bold 11px Georgia,serif';
    const w=Math.min(366,Math.ceil(c.measureText(text).width)+38);
    const x=320-w/2;
    plaque(c,x,this.noticeY,w,21);
    jewel(c,x+10,this.noticeY+10.5,3,azure);
    label(c,text,325,this.noticeY+11,11,ivory,w-26);
    this.noticeY+=24;
  }

  objective(text:string) {
    const c=this.pen();
    c.font='bold 13px Georgia,serif';
    const lines=wrapCaption(text,367,s=>c.measureText(s).width);
    const h=lines.length*17+30;
    const y=Math.max(54,337-h/2);
    const w=Math.min(434,Math.max(170,Math.ceil(Math.max(...lines.map(l=>c.measureText(l).width)))+54));
    plaque(c,320-w/2,y,w,h);
    path(c,`M${338-w/2} ${y+7}H302 M338 ${y+7}H${302+w/2}`,undefined,'#d3a36188',.75);
    jewel(c,320,y+5,5,azure);
    lines.forEach((l,i)=>label(c,l,320,y+24+i*17,13,ivory,w-28));
  }

  nameplate(row:SorcererWorldLabel,x:number,y:number,count:number) {
    const c=this.pen();
    const name=row.display_name.slice(0,count);
    c.font='bold 10px Georgia,serif';
    const w=Math.min(638-x,Math.ceil(c.measureText(name).width)+18);
    const accent=this.color(row.owner_palette_index);
    plaque(c,x,y,w,19);
    label(c,name,x+w/2,y+8,10,ivory,w-7);
    c.fillStyle='#04090e';
    c.fillRect(x+4,y+14,w-8,2);
    if (row.life!==null && row.max_life!==null && row.max_life>0) {
      c.fillStyle=accent;
      c.fillRect(x+4,y+14,(w-8)*Math.max(0,Math.min(1,row.life/row.max_life)),2);
    }
  }

  standings(players:NonNullable<OriginalHudState['player_information']>['players']) {
    const c=this.pen(), n=players.length;
    const w=n===1 ? 188 : 198+36*n, header=n===1 ? 29 : 46;
    const h=header+11+n*35;
    // The solo panel fits in the live view without covering the map.
    const center=n===1 && this.split ? 513 : 320;
    const x=center-w/2, y=240-h/2;
    plaque(c,x,y,w,h);
    if (n>1) label(c,'Sorcerers',center,y+15,14);
    label(c,n===1?'Sorcerer':'Name',x+74,y+header-11,10,gold);
    label(c,'Max mana',x+149,y+header-11,10,gold);
    players.forEach((r,i)=>{
      const yy=y+header+i*35;
      c.fillStyle=i%2 ? '#fff1' : '#050c1277';
      c.fillRect(x+8,yy,w-16,34);
      const color=this.color(r.outline_palette_index);
      disc(c,x+20,yy+17,4,color,gold,.7);
      if (n>1) disc(c,x+191+i*36,y+35,4,color,gold,.7);
      label(c,r.display_name,x+74,yy+17,11,ivory,87);
      label(c,String(r.max_mana),x+149,yy+17,11,ivory,47);
      if (n>1) players.forEach((opponent,j)=>{
        const own=opponent.source_slot===r.source_slot;
        const kills=r.kills8[opponent.source_slot]!;
        label(c,own?'–':String(kills),x+191+j*36,yy+17,11,own?gold:ivory,33);
      });
    });
  }

  dispose() {
    this.text?.dispose();
    this.chart?.layer.dispose();
  }
}
