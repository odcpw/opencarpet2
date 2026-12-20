import { hash } from './scenery-shape';
import { MATERIAL_SIZE as SIZE } from './mineral-surfaces';

const index=(x:number,y:number)=>(x&(SIZE-1))+(y&(SIZE-1))*SIZE;
let aggregate:Uint8Array|undefined;

// The alpha channel holds a separate radial contact print. Grow tapering
// cords from the base, forking into successively shorter lateral hyphae.
function mycelium(data:Uint8ClampedArray) {
  const mid=SIZE/2;
  function grow(x:number,y:number,angle:number,length:number,width:number,seed:number) {
    const turn=angle;
    for(let i=0;i<length;i++) {
      const key=seed+7*i;
      angle+=.21*(hash(key)-.5)+.044*(turn-angle);
      x+=Math.cos(angle);
      y+=Math.sin(angle);
      const r=width*(1-.83*i/length)*(.74+.56*hash(key+1));
      if(Math.hypot(x-mid,y-mid)>mid-7) return;
      for(let b=Math.floor(y-r);b<=y+r+1;b++) for(let a=Math.floor(x-r);a<=x+r+1;a++) {
        const p=index(a,b)*4+3;
        const cord=Math.min(1,r+.59-Math.hypot(a-x,b-y));
        data[p]=Math.max(data[p]!,255*cord);
      }
      if(width>.61 && i>6 && hash(key+2)<.068) {
        const yaw=(.24+.91*hash(key+3))*(hash(key+4)>.5 ? 1 : -1);
        grow(x,y,angle+yaw,(length-i)*(.32+.43*hash(key+5)),r*.58,key*97+2379);
      }
    }
  }
  for(let i=0;i<37;i++) {
    const angle=i*2.4;
    grow(mid,mid,angle,SIZE*(.21+.26*hash(i+9184)),.72+2.26*hash(i+1523),41+i*1771);
  }
}

// A tile of chipped basalt and scoria. Clasts have sloping broken faces
// with pits in the exposed skin. Derive the tangent normal after settling.
function bake() {
  const field=new Float32Array(SIZE*SIZE);
  const data=new Uint8ClampedArray(4*SIZE*SIZE);
  for(let i=0;i<field.length;i++) {
    field[i]=hash(i+128)*.78;
    data[i*4+2]=61+field[i]!*94;
  }
  for(let i=0;i<14800;i++) {
    const k=i*11+921;
    const x=hash(k)*SIZE, y=hash(k+1)*SIZE;
    const angle=hash(k+2)*6.283;
    const c=Math.cos(angle), s=Math.sin(angle);
    const r=1.54+15*hash(k+3)**6,w=r*(.46+.48*hash(k+4));
    const steep=hash(k+5)-.5, level=.46+.74*hash(k+6);
    const color=68+96*hash(k+7);
    for(let b=Math.floor(y-r);b<=y+r;b++) for(let a=Math.floor(x-r);a<=x+r;a++) {
      const u=((a-x)*c+(b-y)*s)/r,v=((b-y)*c-(a-x)*s)/w;
      const p=index(a,b), grit=hash(p+7375);
      const side=1-Math.max(Math.abs(u+.18*v),Math.abs(v-.23*u),.74*Math.abs(u-v),.69*Math.abs(u+v));
      if(side<0) continue;
      const top=Math.min(1,side*2.67,.63+steep*u+.29*v);
      const height=w*top*level+grit*.43;
      if(height<field[p]!) continue;
      field[p]=height;
      data[p*4+2]=color*(.57+.68*top+.29*grit);
    }
  }
  for(let i=0;i<7900;i++) {
    const k=i*3+354,x=hash(k)*SIZE,y=hash(k+1)*SIZE,r=.68+1.96*hash(k+2)**3;
    for(let b=Math.floor(y-r);b<=y+r;b++) for(let a=Math.floor(x-r);a<=x+r;a++) {
      const p=index(a,b);
      const d=Math.max(0,1-((x-a)**2+(y-b)**2)/(r*r));
      field[p]!-=1.38*d;
      data[4*p+2]!*=1-.68*d;
    }
  }
  const f=(x:number,y:number)=>field[index(x,y)]!;
  for(let y=0;y<SIZE;y++) for(let x=0;x<SIZE;x++) {
    const p=index(x,y)*4;
    const a=f(x-1,y),b=f(x+1,y),c=f(x,y-1),d=f(x,y+1);
    const shadow=Math.max(0,(a+b+c+d)*.25-f(x,y));
    data[p]=128+51*(a-b);
    data[p+1]=128+51*(c-d);
    data[p+2]!/=1+.83*shadow;
  }
  mycelium(data);
  return new Uint8Array(data.buffer);
}

export function caveFloor() {
  return aggregate ??= bake();
}

// Cool, sheltered walls can retain a thin coloured film. The mineral
// underneath still sets the relief. The carpet and nearby spells pick
// out moisture on the surface. The film itself never emits light.
export const caveStoneGlsl=`
  vec3 caveStone(vec3 p,vec3 dx,vec3 dy,vec3 surfaceN,vec4 indirect,vec4 large,vec4 small,
      vec4 rock,float granite,float stain,float dist,inout vec3 bump,out float fleck,out float film) {
    vec2 planes=vec2(p.x+p.z,p.y+.375*p.x-.125*p.z);
    vec4 vein=texture(landscape,vec3(planes/32.,0.));
    float roof=1.-smoothstep(-.91,-.17,surfaceN.y);
    float upward=smoothstep(.34,.89,surfaceN.y);
    float oxide=smoothstep(.49,.88,.64*stain+.37*large.g+.21*(small.a-.5));
    float surface=.54*large.b+.46*small.a;
    float heat=indirect.b*(1.-smoothstep(3.,28.,p.y));
    float damp=(1.-smoothstep(.06,.46,heat))*(1.-upward);
    damp*=smoothstep(.15,.52,.83*surface+.17*(1.-indirect.r));
    float bed=smoothstep(.29,.78,surface+.33*stain-.12*roof);
    float micro=vein.b+.19*(small.b-.5)+.19*(rock.b-.5);
    film=damp*smoothstep(.53,.71,.4*bed+.37*vein.a+.23*micro);
    fleck=smoothstep(.51,.87,vein.a)*(.16+.84*rock.a)*(.53+.47*damp);
    vec3 cold=mix(vec3(.118,.134,.171),vec3(.314,.35,.39),bed);
    cold=mix(cold,vec3(.292,.177,.128),oxide*.91);
    vec3 stone=cold*granite*(.56+.81*vein.b);
    // The angular fragments settle on upward facets, most densely where
    // the rock is sheltered and flat. Keep scarps clear of loose debris.
    float grit=upward*(1.-smoothstep(38.,71.,dist));
    if(grit>.01) {
      vec2 q=p.xz/4.+vec2(.25,-.125)*p.y;
      vec4 chip=textureGrad(landscape,vec3(q,4.),dx.xz*.25+dx.y*vec2(.25,-.125),dy.xz*.25+dy.y*vec2(.25,-.125));
      float deposit=smoothstep(.38,.67,.48*small.b+.4*large.a+.22*(1.-indirect.r)+.19*chip.b);
      float ash=grit*(.21+.74*deposit);
      vec3 flake=mix(vec3(.16,.145,.16),vec3(.349,.32,.291),surface);
      flake*=.19+1.58*chip.b;
      stone=mix(stone,flake*(.35+.59*rock.a),ash);
      bump=mix(bump,vec3(chip.r-.5,0.,chip.g-.5)*.78,ash);
      fleck*=1.-.87*ash;
    }
    vec3 colony=mix(vec3(.62,.395,.116),vec3(.662,.627,.49),smoothstep(.44,.72,large.g));
    colony*=.37+.82*micro;
    return mix(stone,colony*(.24+.76*rock.a),.83*film);
  }
`;
