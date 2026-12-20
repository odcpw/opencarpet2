import { PlantPaint, plantTexture } from './plant-paint';
import { hash } from './scenery-shape';

let blades: Uint8Array | undefined;

// Vary tuft age, arc and density. The fine spikes rise well above the
// vegetative blades, even in the short, dry form.
function paintBlades() {
  const paint=new PlantPaint(4);
  for (let k=0; k<4; k++) {
    paint.page(k);
    for (let i=0; i<70; i++) {
      const seed=22531+1543*k+i*13;
      const x=44+169*hash(seed);
      const lean=(x-128)*.49+95*(hash(seed+3)-.5);
      const height=(63+111*hash(seed+2))*(1-.004*Math.abs(x-128));
      const end=Math.max(4,Math.min(251,x+lean));
      const dry=hash(seed+4)+k*.065;
      const leaf=dry<.52 ? 0x81964c : dry<.93 ? 0xa5a255 : 0xcbb26c;
      const sun=.64+.54*hash(seed+1);
      paint.arc(x,-3,x+lean*.18,height*.83,end,height-.19*Math.abs(lean),
        1.03+hash(seed+5)*2.03,leaf,.27*sun,1.27*sun);
    }
    for (let i=0; i<=k; i++) {
      const seed=9271+i*131+k;
      const x=54+122*hash(seed), dx=86*(hash(seed+1)-.45), h=143+59*hash(seed+2);
      paint.arc(x,0,x+.16*dx,.54*h,x+dx,h,.95,0xc8ae5e,.43,1.17,false);
      for (let j=0; j<13; j++) {
        const t=j/13, u=x+dx+t*dx*.27, y=h+36*t;
        const spread=(j%2 ? -1 : 1)*(1-t);
        paint.arc(u,y,u+spread*3,y+7,u+spread*8+.061*dx,y+13,
          1.74,0xf2d18a,.79,1.07);
      }
    }
  }
  return paint.pixels;
}

export function grassBlades() {
  return plantTexture(blades ??= paintBlades());
}
