import { PlantPaint } from './plant-paint';
import { hash } from './scenery-shape';

// Ling. A mat of woody, spreading shoots with opposite scale leaves.
// The short, mostly one-sided racemes keep their faded papery bells.
export function heather(p:PlantPaint) {
  for(let shoot=0;shoot<21;shoot++) {
    const k=shootKey(shoot),x=128+(hash(k)-.5)*139;
    const tip=128+(hash(k+1)-.5)*204;
    const rise=89+111*hash(k+2)-.39*Math.abs(tip-128);
    const bend=(hash(k+3)-.5)*53;
    const middle=(x+tip)*.5+bend;
    const lit=.47+.44*hash(k+4);
    p.arc(x,-4,middle,.22*rise,tip,rise,2.33,0x715243,.29,lit,false);
    for(let j=1;j<=7;j++) {
      const t=.17+j*.107, s=1-t;
      const a=k+j*73;
      const root=s*s*x+2*t*s*middle+t*t*tip;
      const level=t*(.44+.56*t)*rise;
      const ascent=(22+29*hash(a))*(1-.42*t);
      const dx=(j%2 ? 1 : -1)*(8+13*hash(a+1));
      const end=Math.max(7,Math.min(249,root+dx));
      const hue=hash(a+2)>.48 ? 0x647941 : 0x405d3e;
      p.arc(root,level,end,level+.47*ascent,end,level+ascent,1.43,hue,.28,lit,false);
      for(let q=0;q<9;q++) {
        const u=q/9,px=root+(end-root)*u*(2-u),py=level+ascent*u;
        p.arc(px,py,px+3,py+3,px+3,py+6,1.27,hue,.5,lit+.28);
        p.arc(px,py,px-2,py+2,px-4,py+5,1.25,hue,.42,lit);
      }
      if(j<5 || hash(a+4)<.47)continue;
      const side=hash(a+3)<.5 ? -1 : 1;
      for(let h=0;h<8;h++) {
        const u=(h+1)/10,levelY=level+ascent*u;
        const px=root+(end-root)*u*(2-u)+side*(2+2*hash(a+41+h));
        const color=h%3 ? 0xab5b80 : 0xbd85a1;
        p.spot(px,levelY,2.99-u,color,lit*.71);
        p.spot(px+.74*side,levelY+1.36,2.14-u,0xe99bb9,lit+.19);
        p.spot(px+.74*side,levelY-1.36,1.21,0xeeb4c9,lit+.21);
      }
    }
  }
}

// Tufts of narrow green blades carry drooping clusters of pale, fibrous
// seed heads. The smaller tufts stay nestled below the tall culms.
export function cottonGrass(p:PlantPaint) {
  for(let i=0;i<87;i++) {
    const k=shootKey(i),start=128+(hash(k+7)-.5)*116;
    const end=128+211*(hash(k+1)-.5), rise=64+hash(k+2)*93;
    p.arc(start,-3,(start+end)*.5,rise*1.25,end,rise*(.41+.51*hash(k+3)),
      1.27+hash(k+8),i%3 ? 0x849052 : 0x879980,.33,1.06);
  }
  for(let j=0;j<4;j++) {
    const k=shootKey(8+j),x=72+j*37;
    const tip=x+(hash(k)-.5)*62,rise=169+58*hash(k+1);
    p.arc(x,-4,tip-7,rise*.53,tip,rise,1.38,0x97a465,.4,1.1,false);
    for(let h=0;h<3;h++) {
      const lean=(h-1)*(.64+.43*hash(k+2+h));
      const a=tip+lean*17,b=rise+4-Math.abs(lean)*19;
      p.arc(tip,rise-11,tip+lean*18,rise+4,a,b,1.28,0x917a4b,.64,.91,false);
      const centre=a+lean*5;
      p.spot(centre,b,6,0xc5bbac,.82);
      for(let q=0;q<34;q++) {
        const u=k+h*85+q;
        const dx=hash(u)*2-1;
        p.arc(a,b-3,centre+dx*10,b+6,centre+dx*8+lean*4,
          b+5+(12-7*dx*dx)*hash(u+37)-6*Math.abs(lean),.91,
          0xebe6d6,.67,.77+.44*hash(u+207));
      }
    }
  }
}

function shootKey(i:number) {return 4377+i*903;}
