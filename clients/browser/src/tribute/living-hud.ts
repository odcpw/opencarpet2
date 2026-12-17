import * as THREE from 'three';
import type { OriginalHud, OriginalHudSkin, OriginalHudState } from '../original-hud';
import { Instrument, TAU, azure, brass, disc, gold, ink, ivory, jewel, label, linear, path, ruby, type Pen } from './living-ink';
import { LivingOverlays } from './living-overlays';

function compass(c: Pen, map: HTMLCanvasElement, x:number, y:number) {
  c.save(); c.translate(x,y);
  c.shadowColor='#030407dd'; c.shadowBlur=13; c.shadowOffsetY=4;
  disc(c,0,0,62,ink);
  c.shadowBlur=c.shadowOffsetY=0;
  disc(c,0,0,61,ink,brass(c,-61,122),2.5);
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

function magic(c: Pen, family: number) {
  // Hand, grid and tier placements share a single emblem for each family.
  if (family === 0) {
    path(c,'M21 -14 Q17 -6 9 -8 Q13 -10 14 -15 Q5 -8 -7 -9 C-23 -9 -23 10 -12 13 Q-4 18 7 6 L2 7 Q16 4 19 -5 L10 0Z',
      linear(c,-11,24,['#ffbc31','#fb5614','#ab1f10']),'#ffdc82',.7);
    path(c,'M10 -6 Q5 1 -2 -1 L0 -5 Q-14 -10 -16 3 Q-13 17 0 8 L-4 8 Q9 6 10 -6','#ffd24a');
    disc(c,-9,4,5.6,'#fffcd7');
    disc(c,10,8,1.2,'#ffab29');disc(c,-10,-13,1.1,'#fff1ad');
  } else if (family===1) {
    path(c,'M-22 0Q0 -22 22 0Q0 21 -22 0Z','#351945','#f0b2f1',1.2);
    disc(c,0,0,10,linear(c,-10,20,['#ffe7ab','#e477be','#6923ab']),'#ffbbec',1);
    jewel(c,0,0,5,[ivory,'#ffc752','#d84a27']);
    path(c,'M0 -21L2 -13 0 -11 -2 -13Z M0 21L-2 13 0 11 2 13Z M-14 -14L-8 -11 -10 -10Z M14 -14L8 -11 10 -10Z',gold);
  } else if (family===2) {
    c.translate(-17,-21);
    holdings(c,2,false,'#95bedc');
  } else if (family===3) {
    path(c,'M-23 -7H-7L-10 -4Z M-22 1H-4L-8 4Z M-18 9H2L-2 11Z',gold);
    path(c,'M-7 -10Q3 -8 9 -12L5 -4 8 3Q19 3 19 9L14 11H-5L-9 6 -4 -1Z',
      linear(c,-12,24,['#ffe3ab','#c47d3b','#712b30']),ivory,1);
    path(c,'M1 -6Q-7 -7 -15 -13Q-11 1 -4 3L2 0Z',linear(c,-12,15,['#edfffd','#83bde2']),ivory,.7);
    path(c,'M-6 8H17 M-11 -6L-4 -2',undefined,gold,1.4);
  } else if (family===5) {
    path(c,'M0 14C-26 -2 -10 -18 0 -8C10 -18 26 -2 0 14Z',linear(c,-12,25,ruby),gold,1);
    path(c,'M-2 -7H2V-3H6V1H2V5H-2V1H-6V-3H-2Z',ivory);
  } else if (family===6) {
    path(c,'M0 -15Q5 -10 14 -11Q16 8 0 15Q-16 8 -14 -11Q-5 -10 0 -15Z',
      linear(c,-14,29,['#ceeaff','#6185cd','#29376d']),ivory,1.3);
    path(c,'M0 -11L11 -8Q11 4 0 11Z','#29316599');
    jewel(c,0,-1,5.5,azure);
  } else if (family===11) {
    path(c,'M-17 -14Q-7 -8 3 -11L2 0Q19 2 18 10L4 12H-10L-14 7 -9 2Z','#989aca45','#c1b2e1',.9);
    path(c,'M-21 6H-14M-19 -1H-4M-20 -6H-8M-9 7H6',undefined,ivory,1.1);
    jewel(c,10,-6,2.8,azure);
  } else if (family===12) {
    path(c,'M-22 2Q0 -19 22 2Q3 21 -22 2Z',ivory,gold,1.1);
    disc(c,0,1,9,linear(c,-8,18,['#95fce4','#3d8079','#1e3143']),ink,.8);
    disc(c,0,1,4,ink);disc(c,3,-2,2,ivory);
    path(c,'M0 -11V-16 M-10 -9L-13 -13 M10 -9L13 -13',undefined,gold,1.4);
  }
}

const emblems = new Set([0,1,2,3,5,6,11,12]);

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
  private readonly chart = document.createElement('canvas');
  private readonly frames = new Map<string,HTMLCanvasElement>();
  private readonly art = new Map<number,HTMLCanvasElement>();
  private source?: OriginalHud;
  private state!: OriginalHudState;
  private palette!: Uint8Array;

  constructor(scene: THREE.Scene, biome: string) {
    this.overlay = new LivingOverlays(scene,biome);
    this.chart.width=this.chart.height=64;
    this.strip = new Instrument(scene,640,48,2);
    this.map = new Instrument(scene,340,132,1.5);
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
    if (hud!==this.source) { this.source=hud; this.art.clear(); }
    const flight=!state.world_map;
    const status=flight && !!state.hud && state.top_bar_visible!==false;
    const flash=!flight && !!state.hand_selection_flash_ticks?.some(t=>t>0);
    this.strip.visible=status || flash;
    this.grid.visible=flight && !!state.spell_menu?.open;
    this.map.visible=flight && !!state.hud && !!state.minimap;
    if (status || flash) this.strip.redraw();
    if (!flight) return;
    if (state.spell_menu?.open) {
      this.grid.pen.setTransform(2,0,0,2,0,0);
      this.grid.redraw().translate(0,-gridY);
    }
    if (!state.hud || !state.minimap) return;
    const c=this.map.redraw(), data=this.pixels.data;
    for(let y=0;y<64;y++) for(let x=0;x<64;x++) {
      const i=y*64+x, index=scene[y*320+x]!, p=index*3;
      const land=index===state.minimap.terrain[i];
      data[i*4]   = land ? palette[p]!*.94+14 : palette[p]!;
      data[i*4+1] = land ? palette[p+1]!*.93+26 : palette[p+1]!;
      data[i*4+2] = land ? palette[p+2]!*.89+34 : palette[p+2]!;
      data[i*4+3] = 255;
    }
    this.chart.getContext('2d')!.putImageData(this.pixels,0,0);
    compass(c,this.chart,64,64);
    const hint=hud.flightHint();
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
    if (emblems.has(family) && tint===undefined) {
      const size=hand ? .91 : tier ? .54 : .68;
      c.translate(w/2,hand ? 18 : tier ? h/2 : 15);
      if (tier && (id-179)%3) {
        for(let i=0;i<(id-179)%3;i++) jewel(c,15,i*7-4,2.1,azure);
      }
      c.scale(size,size);
      magic(c,family);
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
        holdings(c,castle.stage,id===status?.balloon_icon_selector,color);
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
