import { esparto, rockrose } from './dry-scrub';
import { PlantPaint, plantTexture } from './plant-paint';
import { cottonGrass, heather } from './heathland';
import { hash } from './scenery-shape';

export const REED=0, SEDGE=1, UMBEL=2, KNAPWEED=3, FERN=4, DRY_REED=5, HEATHER=6, COTTON=7;
// Both atlases share the shore pages. Only one is uploaded per landscape.
export const ESPARTO=2, ROCKROSE=3, BRUSH=4;
let atlas: Uint8Array | undefined, dryAtlas: Uint8Array | undefined;

// Culms with alternating strap leaves and a branched, drooping panicle.
// Retain a few straw-coloured stems at the base of the stand.
function reed(p: PlantPaint, autumn:boolean) {
  for (let i=0; i<5; i++) {
    const x=41+i*43, dx=(x-128)*.23;
    const dry=autumn ? i===0 || i===3 : i===1;
    const h=dry ? 89+hash(i+74)*59 : 117+hash(i+(autumn?573:561))*61;
    const stem=dry ? 0xaf7844 : 0x8c9f54;
    p.arc(x,-6,x+dx*.5,h*.5,x+dx,h,1.4,stem,.32,1.15,false);
    for (let j=0; j<7; j++) {
      const t=.16+j*.104, seed=476+i*31+j, side=(i+j)%2 ? 1 : -1;
      const u=x+dx*t, v=t*h;
      const bend=side*(24+hash(seed)*34)*(1-.49*t);
      const leaf=dry || j===0 ? 0xac8048 : j%2 ? 0x7a853e : 0x668247;
      p.arc(u,v,u+bend*.67,v+27+22*hash(597+seed),u+bend,v-21+48*t+49*hash(794+seed),
        2.68,leaf,.39+t*.37,.84+.45*t);
    }
    // Old sheaths, lower blades and young shoots collect round the culm.
    for(let j=0;j<12;j++) {
      const n=63*i+j+413;
      const u=x+hash(n)*24-12, span=(hash(n+381)-.5)*93;
      const rise=17+hash(n+19)*72;
      p.arc(u,-3,u+span*.36,rise,u+span,hash(n+291)*rise,1.93,
        j%3 ? 0x767d37 : 0xad8741,.34,.96);
    }
    if (dry || (!autumn && i%2===0)) continue;
    const top=x+dx;
    const lean=hash(563+i)*48-23;
    p.arc(top,h,top+lean*.29,h+41,top+lean,h+59,1.07,0xaf8954,.68,1.14,false);
    for (let j=0; j<21; j++) {
      const t=j/21, side=j%2 ? 1 : -1;
      const u=top+t*lean*(.58+.42*t), v=h+t*(82-23*t);
      const sway=(1-t)*side*(13+hash(i*41+j)*12);
      const color=autumn ? 0xc19665 : 0x995e56;
      const tip=v+16*hash(i*31+j+27)-5;
      p.arc(u,v,u+sway*.54,v+8,u+sway,tip,.82,color,.81,1.13,false);
      for(let k=0;k<5;k++) {
        const n=13*j+k, a=k*.2;
        p.spot(u+sway*a,v+16*a*(1-a)+(tip-v)*a*a,
          .48+1.2*hash(n+54),color,.84+.52*hash(n+874));
      }
    }
  }
}

function sedge(p: PlantPaint) {
  for(let i=0; i<64; i++) {
    const a=hash(i+261)-.5;
    const x=127+84*a, dx=a*141;
    const high=99+112*hash(i+942);
    p.arc(x,-4,x+dx*.52,high,x+dx,high*(.88-1.35*Math.abs(a)),
      2.6+hash(21+i)*2.39,i%5===0 ? 0xb5a757 : 0x728849,.29,1.04+hash(i+43)*.23);
  }
  for (let i=0; i<5; i++) {
    const top=172+52*hash(57+i), x=59+i*33;
    p.arc(128,-4,122,top*.8,x,top,1.52,0xb4a357,.41,1.07,false);
    for (let j=0; j<3; j++) {
      const dx=(x-122)*.21, y=top-j*9;
      p.arc(x-j*dx*.21,y,x+dx,y+8,x+2*dx,y-24,3.3,0xae8248,1.3,.83);
    }
  }
}

// A pinnate frond in plan. The leaflet pairs shorten toward both ends.
// Bending the whole frond in the mesh keeps it readable from above.
function fern(p: PlantPaint) {
  p.arc(128,1,119,160,141,249,2.1,0xc6be6b,.48,1.07,false);
  for(let i=0; i<16; i++) {
    const t=i/16, v=24+t*210, u=127-14*t+27*t*t;
    const span=90*Math.pow(Math.sin((.115+.884*t)*Math.PI),.78)*(1.18-.65*t);
    for(const sign of [-1,1]) {
      const end=u+sign*span;
      p.arc(u,v,u+sign*span*.67,v+8,end,v+26,2.73,0x99ab4b,.71,1.11);
      for(let j=0; j<15; j++) {
        const s=j/15, x=u+sign*s*span, y=v+s*(15+11*s);
        const side=j%2 ? 1 : -1;
        const tone=hash(i*19+j+731);
        p.arc(x,y,x+sign*4,y+side*4,x+sign*7,y+side*(7-4*s),2.26,
          tone<.33 ? 0x6a903e : 0x83a244,.37+.55*t,.70+.49*t+.19*tone);
      }
    }
  }
}

function wildflowers(p: PlantPaint, umbel:boolean) {
  for (let i=0; i<4; i++) {
    const x=54+i*49, y=133+hash(722+i)*91;
    const colour=umbel ? 0x789148 : 0x657d48;
    p.arc(126,0,109,y*.55,x,y,2.13,colour,.34,1.18,false);
    for (let j=0; j<7; j++) {
      const t=.125+.095*j;
      const u=126*(1-t)**2+218*t*(1-t)+x*t*t, v=y*t*(1.1-.1*t);
      const side=(j+i)%2 ? 1 : -1;
      const span=side*(53-31*t);
      p.arc(u,v,u+span*.47,v+29,u+span,v+21,umbel ? 2.35 : 6.27,colour,.67,1.24);
      if (umbel) for(let k=0; k<6; k++) {
        const px=u+span*k/6, py=v+k*(9.4-k);
        p.arc(px,py,px+side*7,py+3,px+side*11,py+(k%2 ? 13 : -6),2.46,colour,.8,1.19);
      }
    }
    if (umbel) {
      // Small secondary umbels radiate to form a nearly level flowering head.
      for(let j=0; j<13; j++) {
        const lean=(j-6)/6, u=x+27*lean, v=y+18-7*lean*lean+hash(i*13+j+76)*5;
        p.arc(x,y,u,v-6,u,v,1.13,0xb9bc77,.86,1.17,false);
        for (let k=0; k<10; k++) {
          const n=i*511+j*23+k;
          p.spot(u+hash(n)*9-4,v+hash(n+77)*7,1.58,0xfff4d4,.74+.42*hash(n+82));
        }
      }
    } else {
      p.spot(x,y,8,0x543927,1);
      for (let j=0; j<36; j++) {
        const lean=hash(127+i*47+j)-.5;
        const h=11+17*hash(i*71+j+41);
        p.arc(x+lean*12,y+1,x+lean*18,y+15,x+lean*38,y+h,
          2.13,j%3 ? 0xd051a1 : 0xff8ecd,.55,1.31);
      }
    }
  }
}

function paintPlants(dry:boolean) {
  const p=new PlantPaint(dry ? 6 : 8);
  p.page(REED); reed(p,false);
  p.page(DRY_REED); reed(p,true);
  p.page(SEDGE); sedge(p);
  if (dry) {
    p.page(ESPARTO); esparto(p);
    p.page(ROCKROSE); rockrose(p,true);
    p.page(BRUSH); rockrose(p,false);
    return p.pixels;
  }
  p.page(UMBEL); wildflowers(p,true);
  p.page(KNAPWEED); wildflowers(p,false);
  p.page(FERN); fern(p);
  p.page(HEATHER); heather(p);
  p.page(COTTON); cottonGrass(p);
  return p.pixels;
}

export function fieldPlants(dry=false) {
  if(dry) return plantTexture(dryAtlas ??= paintPlants(true));
  return plantTexture(atlas ??= paintPlants(false));
}
