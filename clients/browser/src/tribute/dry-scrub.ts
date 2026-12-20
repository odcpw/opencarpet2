import type { PlantPaint } from './plant-paint';
import { hash } from './scenery-shape';

// A loose clump of rolled blades. The older leaves fold back round the
// outside of the tussock, leaving its centre open for upright seed stems.
export function esparto(p: PlantPaint) {
  for (let i=0; i<93; i++) {
    const n=31*i+1829, lean=2*hash(n)-1;
    const x=128+lean*41, reach=lean*(46+34*hash(n+1));
    const arch=(1-.38*Math.abs(lean))*(102+104*hash(n+2));
    const dry=i<24 || Math.abs(lean)>.79;
    const tip=arch*(1-.44*Math.abs(lean)-(dry ? .27 : 0));
    const straw=hash(n+3)<.47 ? 0xb98a4c : 0xd7af67;
    p.arc(x,-5,x+reach*.22,arch,x+reach,tip,1.3+1.31*hash(n+4),
      dry ? straw : i%3 ? 0x928647 : 0x686d36,.26,.87+.36*hash(n+5));
  }
  for (let i=0; i<7; i++) {
    const n=421+i*11, x=125+(hash(n)-.5)*58;
    const top=165+hash(n+1)*51, dx=1.55*(x-125);
    p.arc(x,-4,x+dx*.2,top*.66,x+dx,top,1.05,0xc5a662,.46,1.15,false);
    for (let k=0; k<12; k++) {
      const v=top-k*2.4, u=x+dx*(1-k*.019);
      const d=(k%2 ? -1 : 1)*(1+hash(n*4+k)*4);
      p.arc(u,v,u+d,v+8,u+d+.16*dx,v+18+hash(n+k)*14,1.39,0xdcb873,.73,1.34);
    }
  }
}

// Opposite pairs of wrinkled leaves on short woody shoots. The open
// five-petalled flowers sit at the ends, with a ring of yellow stamens.
export function rockrose(p: PlantPaint, blossom: boolean) {
  for (let j=0; j<12; j++) {
    const k=93*j+117, side=(hash(k)-.5)*147;
    const start=126+side*.33, top=(1-.0048*Math.abs(side))*(148+71*hash(k+1));
    const at=(t:number)=>start+side*t*(1.24-.51*t);
    p.arc(start,-3,start+.62*side,top*.5,at(1),top,3.24,0x825738,.43,1.1);
    for (let pair=0; pair<8; pair++) {
      const t=.23+.101*pair, y=top*t;
      for (const sign of [-1,1]) {
        const key=k+pair*9+sign, x=at(t), u=x+sign*(12+21*hash(key));
        const v=y+hash(key+3)*39-12+10*t;
        const pigment=hash(key+2)<.42 ? 0x868549 : 0x5b6939;
        p.arc(x,y,(x+u)*.5,y+18,u,v,6.31,pigment,.46+.26*t,.91+.41*hash(key+1));
        p.arc(x,y,(x+u)*.5,y+18,u,v,.74,0xa9ad78,.73,1.);
      }
    }
    if (!blossom || j%4!==1) continue;
    const x=at(1), y=top+4;
    for (let a=0; a<5; a++) {
      const theta=j+a*2*Math.PI/5;
      for (let i=-4; i<=4; i++) {
        const r=11+3*hash(k+i+a*9), u=theta+i*.094;
        p.spot(x+r*Math.cos(u),y+.81*r*Math.sin(u),4.8,
          j===5 ? 0xf7bead : 0xfff5df,.85+.27*hash(k+23*i));
      }
    }
    p.spot(x,y,5,0xce7924,1);
    for(let i=0;i<13;i++) p.spot(x+3.6*Math.cos(i*2.4),y+3*Math.sin(i*2.4),1.3,0xffc438,1.1);
  }
}
