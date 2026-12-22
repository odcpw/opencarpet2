import { spellArt } from './spell-art';
import * as THREE from 'three';
import type { OriginalHud, OriginalHudSkin, OriginalHudState } from '../original-hud';
import { Instrument, TAU, azure, brass, disc, gold, ink, ivory, jewel, label, linear, path, ruby, type Pen } from './living-ink';
import { LivingOverlays } from './living-overlays';

// Preserve the original drawing order where the marks, jewels and inner rim
// overlap the moving map. Only the shadow and brass backing are independent.
function compassFrame(target: Pen) {
  const canvas=document.createElement('canvas');
  canvas.width=target.canvas.width; canvas.height=target.canvas.height;
  const c=canvas.getContext('2d')!;
  c.setTransform(target.getTransform());
  c.translate(64,64);
  c.shadowColor='#030407dd'; c.shadowBlur=13; c.shadowOffsetY=4;
  disc(c,0,0,62,ink);
  c.shadowBlur=c.shadowOffsetY=0;
  disc(c,0,0,61,ink,brass(c,-61,122),2.5);
  return canvas;
}

function compass(c: Pen, map: HTMLCanvasElement, frame: HTMLCanvasElement) {
  c.save();
  c.resetTransform();
  c.drawImage(frame,0,0);
  c.restore();
  c.save(); c.translate(64,64);
  c.save();
  disc(c,0,0,56); c.clip();
  c.imageSmoothingEnabled=true;
  c.drawImage(map,-57,-57,114,114);
  const shade = c.createRadialGradient(-7,-12,4,0,0,55);
  shade.addColorStop(0,'#fff2bc0a');shade.addColorStop(.75,'#0c161b24');shade.addColorStop(1,'#040a13a9');
  disc(c,0,0,55,shade);
  c.restore();
  disc(c,0,0,56,undefined,'#d6b174',1.2);
  for(let i=0;i<64;i++) {
    c.fillStyle = i%4 ? '#9b8357' : ivory;
    c.fillRect(-.55,-60,1.1,i%4 ? 1.5 : 3);
    if (i%16 === 0) jewel(c,0,-60,4.6,i ? [ivory,gold,'#875129'] : azure);
    c.rotate(TAU/64);
  }
  // The source draws the player and heading into the map itself.
  c.restore();
}

// A narrow chamfer and inlaid brass edge keep the silhouette of the stone
// panels. Bake these surfaces once per size, including the quiet empty bays.
function rim(w: number, h: number, d: number) {
  return new Path2D(`M${d+3} ${d}H${w-d-3}l3 3V${h-d-3}l-3 3H${d+3}l-3 -3V${d+3}Z`);
}
function panel(w: number, h: number, empty: boolean) {
  const canvas = document.createElement('canvas');
  canvas.width=w*2; canvas.height=h*2;
  const c=canvas.getContext('2d')!;
  c.scale(2,2);
  c.fillStyle='#060a0f'; c.fill(rim(w,h,.1));
  c.fillStyle=brass(c,0,h); c.fill(rim(w,h,.7));
  c.fillStyle=linear(c,1,h,['#39505b','#15222d','#0b141e','#203039']); c.fill(rim(w,h,1.65));
  c.save();
  c.clip(rim(w,h,2));
  c.lineWidth=.6;
  c.strokeStyle=empty ? '#bacdad26' : '#9fc5c812';
  const rosette = new Path2D('M0 -9L3 -6H6V-3L9 0 6 3V6H3L0 9 -3 6H-6V3L-9 0 -6 -3V-6H-3Z M0 -5L5 0 0 5 -5 0Z');
  for(let i=-4;i<=4;i++) for(let j=-2;j<=2;j++) {
    c.save(); c.translate(w/2+i*18,h/2+j*18); c.stroke(rosette); c.restore();
  }
  if (empty) {
    c.translate(w/2,h/2); c.scale(1.62,1.62);
    c.fillStyle='#172b34'; c.fill(rosette);
    c.strokeStyle='#aa946470'; c.stroke(rosette);
    path(c,'M0 -3L3 0 0 3 -3 0Z','#af94576e');
  }
  c.restore();
  path(c,`M5 3H${w-5} M5 ${h-3}H${w-5}`,undefined,'#efd69241',.6);
  return canvas;
}

function recess(c: Pen,x:number,y:number,w:number,h:number) {
  c.fillStyle='#9f906693'; c.fillRect(x-.8,y-.8,w+1.6,h+1.6);
  c.fillStyle='#050b12'; c.fillRect(x,y,w,h);
}

function vitals(c: Pen) {
  c.save(); c.translate(8,13);
  path(c,'M0 6Q-10 -1 -5 -5Q-2 -7 0 -4Q4 -8 6 -4Q9 -1 0 6Z',
    linear(c,-6,12,ruby),'#f7bb78',.65);
  path(c,'M-5 -2Q-4 -5 -2 -4',undefined,'#ffe5bd',1);
  c.translate(0,18);
  const orb=c.createRadialGradient(-1,-2,.25,0,0,6);
  orb.addColorStop(0,'#fffce0'); orb.addColorStop(.4,'#ffda72');orb.addColorStop(1,'#b65e14');
  disc(c,0,0,5.5,orb,gold,.7);
  c.restore();
}

// The player and their holdings share the native owner's color.
function wizard(c:Pen,color:string) {
  const silk=linear(c,9,21,['#ffecbd',color,'#545277','#1a2342']);
  path(c,'M2 32Q10 30 19 31L29 28 33 29 20 35 5 36Z',
    linear(c,28,8,[color,'#412946']),gold,1);
  path(c,'M5 36L2 38M8 36L5 38M30 31L33 32',undefined,gold,.9);
  path(c,'M11 18Q6 21 6 30Q17 33 24 28L18 18Z',silk,'#f4ba78',.65);
  path(c,'M17 20Q20 28 26 24L26 21Q21 22 19 17',silk,gold,.7);
  path(c,'M12 13L20 13 22 17 20 18Q20 22 16 23L13 18Z','#bb6541');
  path(c,'M13 15Q16 19 21 18Q22 24 17 25L17 22 14 21Z',
    linear(c,15,10,['#fff7d7','#bda48c']));
  disc(c,18,15,1,ink);
  path(c,'M7 15Q5 9 13 7Q23 5 23 13L20 14 14 13 10 16Z',silk,ivory,.7);
  path(c,'M8 12Q14 8 21 12M10 14Q14 10 22 13',undefined,ivory,.8);
  jewel(c,19,10,1.8,ruby);
  disc(c,28,21,2,'#f9b575');
  path(c,'M27 18L26 15 23 14 26 13 27 9 28 13 31 14 28 15Z',ivory);
}

function holdings(c:Pen,stage:number,balloon:boolean,color:string) {
  const silk=linear(c,6,23,[ivory,color,'#48537c','#1c2541']);
  if (balloon) {
    path(c,'M10 24L14 33H20L24 24',undefined,gold,.9);
    path(c,'M14 29Q-1 14 10 8Q17 3 24 8Q35 14 20 29Z',silk,gold,.9);
    path(c,'M16 6Q8 13 16 28 M18 6Q26 13 18 28 M7 19H27',undefined,ivory,.8);
    path(c,'M13 32H21L20 37H14Z','#9a5f34',gold,.9);
  } else {
    path(c,'M17 12V4L27 7L17 9Z',color,gold,.8);
    const tower=(x:number,y:number)=>{
      c.save(); c.translate(x,y);
      path(c,`M-4 0V-4H-2V-2H2V-4H4V0L3 2V${34-y}H-3V2Z`,silk,gold,.7);
      path(c,'M0 3V7',undefined,ink,1.3);
      c.restore();
    };
    path(c,'M6 21H28V34H6Z','#877665',gold,.7);
    tower(17,15);
    if (stage>1) {tower(7,22);tower(27,22);}
    path(c,'M14 34V29Q17 23 20 29V34Z',ink,gold,.8);
  }
}

const gridY=366;

/** A skin for OriginalHud. The source painter supplies every placement,
 * including the two rows of available casts and the partial cast underneath. */
export class LivingHud implements OriginalHudSkin {
  readonly overlay: LivingOverlays;
  private readonly strip: Instrument;
  private readonly map: Instrument;
  private readonly grid: Instrument;
  private readonly pixels = new ImageData(64,64);
  private readonly chartWords = new Uint32Array(this.pixels.data.buffer);
  private readonly lastChart = new Uint32Array(64*64);
  private lastHint?: string;
  private readonly bezel: HTMLCanvasElement;
  private readonly chart = document.createElement('canvas');
  private readonly frames = new Map<string,HTMLCanvasElement>();
  private readonly art = new Map<number,HTMLCanvasElement>();
  private source?: OriginalHud;
  private stripKey?: string;
  private readonly stripPalette = new Uint8Array(768);
  reuseStatusStrip = false;
  private state!: OriginalHudState;
  private palette!: Uint8Array;

  private readonly nocturnal: boolean;

  constructor(scene: THREE.Scene, biome: string) {
    this.nocturnal = biome !== 'day';
    this.overlay = new LivingOverlays(scene,biome);
    this.chart.width=this.chart.height=64;
    this.strip = new Instrument(scene,640,48,2);
    this.map = new Instrument(scene,340,132,1.5);
    this.bezel=compassFrame(this.map.pen);
    this.grid = new Instrument(scene,640,114,2);
  }

  resize(width: number, height: number) {
    const scale=Math.min(width/640,height/480);
    const x=(width-640*scale)/2;
    this.overlay.resize(width,height);
    this.grid.place(x,height-this.grid.h*scale,scale,width,height);
    this.strip.place(x,3*scale,scale,width,height);
    this.map.place(x,3*scale,scale,width,height);
  }

  begin(hud: OriginalHud, state: OriginalHudState, palette: Uint8Array, scene: Uint8Array) {
    this.state=state;
    this.palette=palette;
    if (hud!==this.source) { this.source=hud; this.art.clear(); this.stripKey=undefined; }
    const flight=!state.world_map;
    const status=flight && !!state.hud && state.top_bar_visible!==false;
    const flash=!flight && !!state.hand_selection_flash_ticks?.some(t=>t>0);
    this.strip.visible=status || flash;
    this.grid.visible=flight && !!state.spell_menu?.open;
    this.map.visible=flight && !!state.hud && !!state.minimap;
    this.reuseStatusStrip=false;
    if (status && state.hud) {
      // The native snapshot also contains clocks and continuously cycling colours.
      // Only the castle and its optional goal marker use those palette phases.
      const h=state.hud, top=state.source_top_status, castle=top?.castle_rows[0];
      const key=JSON.stringify([
        state.panels_opaque,h.left,h.right,h.minimap_panel_selector,h.castle_panel_selector,
        h.balloon_panel_selector,h.player_panel_selector,h.player_icon_selector,h.life_mana_icon_selector,
        h.life_palette_index,h.mana_palette_index,h.mana_max_palette_index,h.global_mana_denominator,
        h.local_player_life,h.local_player_max_life,h.local_player_mana,h.local_player_max_mana,
        top?.balloon_panel_selector,castle,castle && top?.balloon_icon_selector,castle && top?.balloons,
        castle?.stage && h.color_phase_2,top?.mana_goal_percent,
        castle?.stage && top?.mana_goal_percent && top.goal_palette_index,
      ]);
      this.reuseStatusStrip=this.stripKey===key && this.stripPalette.every((v,i)=>v===palette[i]);
      if (!this.reuseStatusStrip) {
        this.stripKey=key;
        this.stripPalette.set(palette);
        this.strip.redraw();
      }
    } else {
      this.stripKey=undefined;
      if (flash) this.strip.redraw();
    }
    if (!flight) return;
    if (state.spell_menu?.open) {
      this.grid.pen.setTransform(2,0,0,2,0,0);
      this.grid.redraw().translate(0,-gridY);
    }
    if (!state.hud || !state.minimap) return;
    const data=this.pixels.data;
    for(let y=0;y<64;y++) for(let x=0;x<64;x++) {
      const i=y*64+x, index=scene[y*320+x]!, p=index*3;
      const land=index===state.minimap.terrain[i];
      data[i*4]   = land ? palette[p]!*.94+14 : palette[p]!;
      data[i*4+1] = land ? palette[p+1]!*.93+26 : palette[p+1]!;
      data[i*4+2] = land ? palette[p+2]!*.89+34 : palette[p+2]!;
      data[i*4+3] = 255;
    }
    const hint=hud.flightHint(), hintKey=hint ? JSON.stringify(hint) : '';
    if (this.lastHint===hintKey && this.chartWords.every((v,i)=>this.lastChart[i]===v)) return;
    this.lastHint=hintKey;
    this.lastChart.set(this.chartWords);
    this.chart.getContext('2d')!.putImageData(this.pixels,0,0);
    const c=this.map.redraw();
    compass(c,this.chart,this.bezel);
    if (hint) {
      const onBar=hint.row>=29 && hint.row<=35;
      const x=onBar ? hint.x : 64+(hint.x-64)*.89;
      const y=onBar ? hint.y : 64+(hint.y-64)*.89;
      const text=hint.text.replace(/\s+/g,' ').trim();
      c.font='bold 10px Georgia,serif';
      const w=Math.min(190,c.measureText(text).width+24);
      path(c,`M${x} ${y}L128 68H134`,undefined,ink,1.7);
      path(c,`M${x} ${y}L128 68H134`,undefined,ivory,.7);
      disc(c,x,y,1.8,ink,ivory,.8);
      path(c,`M131 68l5 -10h${w-10}l5 10 -5 10H136Z`,'#0a131cf0',gold,.7);
      label(c,text,131+w/2,68,10,ivory,w-15);
    }
  }

  private surface(c:Pen,w:number,h:number,empty:boolean,transparent:boolean) {
    const key=w+'/'+h+'/'+empty;
    let frame=this.frames.get(key);
    if (!frame) { frame=panel(w,h,empty);this.frames.set(key,frame); }
    c.globalAlpha=transparent ? .78 : 1;
    c.drawImage(frame,0,0,w,h);
    c.globalAlpha=1;
  }

  private icon(c:Pen,id:number,w:number,h:number,transparent:boolean,tint?:number) {
    const hand=id>=123 && id<149, grid=id>=97 && id<123;
    const tier=id>=179 && id<179+3*26;
    const family=hand ? id-123 : grid ? id-97 : tier ? Math.floor((id-179)/3) : -1;
    c.globalAlpha=transparent ? .48 : 1;
    if (family>=0) {
      // Cache at instrument resolution, including the muted discovered
      // variant. The hot menu path only composites immutable canvases.
      const key=id*257+(tint??256);
      let face=this.art.get(key);
      if(!face) {
        face=document.createElement('canvas');
        face.width=120;face.height=76;
        const pen=face.getContext('2d')!;
        pen.translate(60,38);pen.scale(2,2);
        spellArt(pen,family,tier?(id-179)%3:-1,this.nocturnal);
        if(tint!==undefined) {
          pen.globalCompositeOperation='source-in';
          pen.fillStyle='rgb('+this.palette.subarray(tint*3,tint*3+3).join(',')+')';
          pen.fillRect(-30,-19,60,38);
        }
        this.art.set(key,face);
      }
      const size=hand?.95:tier?.64:.72;
      c.translate(w/2,hand?18:tier?h/2:14);
      c.drawImage(face,-30*size,-19*size,60*size,38*size);
      return;
    }
    const key=id*257+(tint??256);
    let canvas=this.art.get(key);
    if (!canvas) {
      const row=this.source!.panelArt(id);
      if (!row) return;
      canvas=document.createElement('canvas');
      canvas.width=row.width; canvas.height=row.height;
      const img=new ImageData(row.width,row.height);
      for(let i=0;i<row.indices.length;i++) {
        const p=(tint ?? row.indices[i]!)*3;
        img.data[i*4]=this.palette[p]!;
        img.data[i*4+1]=this.palette[p+1]!;
        img.data[i*4+2]=this.palette[p+2]!;
        img.data[i*4+3]=row.mask[i] ? 255 : 0;
      }
      canvas.getContext('2d')!.putImageData(img,0,0);
      this.art.set(key,canvas);
    }
    c.imageSmoothingEnabled=false;
    c.drawImage(canvas,0,0,w,h);
  }

  sprite(id:number,x:number,y:number,w:number,h:number,transparent:boolean,tint?:number) {
    const menu=y>=gridY;
    const c=menu ? this.grid.pen : this.strip.pen;
    const hud=this.state.hud, status=this.state.source_top_status;
    c.save(); c.translate(x,y);
    if (!menu && hud) {
      const castle=status?.castle_rows[0];
      const p=hud.mana_palette_index*3;
      const color='rgb('+this.palette.subarray(p,p+3).join(',')+')';
      if (id===hud.left.frame_selector || id===hud.right.frame_selector) {
        this.surface(c,w,h,false,transparent);
        recess(c,4,36,56,4);
      } else if (id===hud.life_mana_icon_selector) {
        vitals(c);
      } else if (id===hud.player_icon_selector) {
        wizard(c,color);
      } else if (castle && (id===castle.icon_selector || id===status?.balloon_icon_selector)) {
        const balloon = id === status?.balloon_icon_selector;
        holdings(c,castle.stage,balloon,color);
        // Count live collectors, not the number of slots this stage can fill.
        const value = balloon ? status.balloons.filter(b => b.present && b.life >= 0).length : castle.stage;
        disc(c,28,32,7,ink,brass(c,25,14),1.1);
        label(c,String(value),28,32,11);
      } else if (id!==hud.minimap_panel_selector) {
        if (w===128 && h===44) {
          const empty=id!==hud.player_panel_selector && (!castle || (id===castle.panel_selector && !castle.stage));
          this.surface(c,w,h,empty,transparent);
          if (!empty) {
            recess(c,58,8,64,10); recess(c,58,26,64,10);
            path(c,'M37 5V39',undefined,'#d8b98567',.7);
          }
        } else this.icon(c,id,w,h,transparent,tint);
      }
    } else if (menu) {
      if (id===90 || id===164) {
        c.strokeStyle=ivory; c.lineWidth=1.5; c.stroke(rim(w,h,1));
        c.strokeStyle='#ffad42'; c.lineWidth=.65; c.stroke(rim(w,h,2.5));
      } else if (id===88) {
        jewel(c,4,h/2,3,[ivory,gold,'#81491c']);
      } else if (id===87 || id===89 || id===91 || (id>=161 && id<=163)) {
        this.surface(c,w,h,false,transparent);
        if (id===87) recess(c,6,28,36,4);
        if (id===91 || id===162) { c.fillStyle='#6e2c2c5e';c.fill(rim(w,h,2)); }
        if (id===163) jewel(c,w/2,h/2,3,['#657072','#323b43','#161a21']);
      } else if (id>=165 && id<=167) {
        label(c,['I','II','III'][id-165]!,w/2,h/2,10);
      } else this.icon(c,id,w,h,transparent,tint);
    }
    c.restore();
  }

  tier(level:number,x:number,y:number) {
    label(this.strip.pen,['I','II','III'][level]??'',x+3,y+5,9);
  }

  fill(x:number,y:number,w:number,h:number,index:number) {
    if (w<=0 || h<=0) return;
    const menu=y>=gridY;
    const c=menu ? this.grid.pen : this.strip.pen;
    const hud=this.state.hud;
    const rgb='rgb('+this.palette.subarray(index*3,index*3+3).join(',')+')';
    const life=!menu && index===hud?.life_palette_index;
    const mana=menu ? this.state.spell_menu?.wizard_colors : [hud?.mana_palette_index,hud?.mana_max_palette_index];
    const pip=w===2 && h===2 && (menu || x>=510);
    if (pip) {
      c.fillStyle=rgb; c.fillRect(x,y,1.75,1.75);
      c.fillStyle='#fff9'; c.fillRect(x,y,1.6,.58);
    } else if (index===mana?.[1]) {
      c.fillStyle=rgb;c.fillRect(x,y,w,h);
      c.fillStyle='#1b29436b';c.fillRect(x,y,w,h);
    } else if (life || index===mana?.[0]) {
      c.fillStyle=linear(c,y,h,life ? ruby : ['#f2fffe',rgb,'#305a7c']);c.fillRect(x,y,w,h);
      c.fillStyle='#fff5';c.fillRect(x,y,w,.68);
    } else {
      c.fillStyle=rgb;c.fillRect(x,y,w,h);
    }
  }

  dispose() { this.overlay.dispose(); this.strip.dispose(); this.map.dispose(); this.grid.dispose(); this.art.clear();this.frames.clear(); }
}
