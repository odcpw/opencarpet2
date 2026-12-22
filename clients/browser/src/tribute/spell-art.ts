import { disc, gold, ink, ivory, jewel, linear, path, type Pen } from './living-ink';

// Each emblem has a 56 × 34 drawing area. The hand and grid show the
// whole family. The upgrade panel shows the actual change in its effect.
const frost=['#ffffff','#b1edff','#5081b6','#142549'];
const flame=['#ffffec','#fff477','#ff901d','#ae2516'];
const red=['#ffac81','#fa3231','#b20e20','#530f25'];
const rock=['#ffc57d','#b27b4a','#724329','#351e20'];
const cyan='#82dbff';

function gem(c:Pen,x:number,y:number,r:number,colors:string[]) {
  const light=c.createRadialGradient(x-r*.38,y-r*.45,0,x,y,r);
  colors.forEach((v,i)=>light.addColorStop(i/(colors.length-1),v));
  disc(c,x,y,r,light,colors[1],.55);
}
function rider(c:Pen,x:number,y:number,s:number,shade='#448fde') {
  c.save(); c.translate(x,y); c.scale(s,s);
  path(c,'M-16 5Q-8 10 15 5Q11 12 -12 11Z',shade,gold,1.5);
  path(c,'M-10 6L-6 1L-2 1L-1 -5L5 -4Q5 0 10 5Z',linear(c,-5,11,frost),cyan,.55);
  disc(c,0,-6,5,'#a95625');
  path(c,'M-5 -6L-8 -4L-4 -3L-2 1L2 0L3 -6Z','#f6af68');
  path(c,'M-6 -7Q-8 -15 3 -14Q10 -13 6 -5L2 -8Z',linear(c,-14,10,frost),ivory,.7);
  path(c,'M-5 -9Q-1 -10 5 -12M-8 4L-1 2L1 -2',undefined,ivory,1.3);
  disc(c,-3,-6,1.1,ink); disc(c,-5,-10,1.6,gold);
  c.restore();
}
function fortress(c:Pen,x:number,y:number,s:number) {
  c.save(); c.translate(x,y); c.scale(s,s);
  path(c,'M-21 12V-4H-18V0H-15V-4H-12V0H-8V-9H-5V-13H5V-9H8V0H12V-4H15V0H18V-4H21V12Z',
    linear(c,-14,28,frost),cyan,.8);
  path(c,'M-7 12V-8H7V12Z',linear(c,-9,21,['#a7ddff','#385880']),ivory,.6);
  path(c,'M-4 12V6Q0 -2 4 6V12Z M-2 -5H2V-2H-2Z M-16 3H-14V7H-16Z M14 3H16V7H14Z',ink);
  path(c,'M-21 1H-8M8 1H21M-7 -8H7',undefined,gold,1.25);
  c.restore();
}
function comet(c:Pen,x:number,y:number,s:number,meteor=false) {
  c.save(); c.translate(x,y); c.scale(s,s);
  path(c,'M-8 -8Q2 -15 15 -9L8 -8Q16 -6 29 -9Q24 -3 10 -2L34 1Q24 5 11 4L24 10L5 7Q-4 15 -9 8Z',
    linear(c,-11,22,['#ff640c','#ffcb36','#fffaba','#ff9a0c','#e9470a']));
  path(c,'M-4 -7L11 -5L5 -2L23 1L5 2L10 6L-4 8Z','#fff7a5');
  gem(c,0,0,10,meteor?rock:flame);
  if(meteor){
    path(c,'M-8 -5L-1 -8L5 -4L2 2L-5 1Z M-5 3L1 4L5 8L-4 8Z','#563428');
    path(c,'M-1 -7L5 -4L2 1L6 5M2 1L-3 2',undefined,'#ffab22',1.5);
  }
  for(const [u,v] of [[22,-12],[31,-6],[17,8],[28,7]] as const) disc(c,u,v,1.2,gold);
  c.restore();
}
// The thief reaches down from a jewelled cuff. Keep the thumb clear of the
// fingers and leave room for the second sphere or the victim's castle.
function stealMana(c:Pen,t:number) {
  c.save();
  if(t===2) { fortress(c,16,6,.48); c.translate(-10,0); }
  else if(t===1) c.translate(-6,0);
  const skin=linear(c,-10,22,['#ffe3a7','#ecaa60','#bc6738','#793522']);
  const edge='#55261c';
  path(c,'M-14 -10L-1 -14Q2 -10 9 -8L16 -3Q18 0 16 4L14 7Q12 9 10 6L6 8L-8 4L-13 0Z',skin,edge,1.4);
  path(c,'M-16 -11L-3 -16L0 -11L-13 -5Z',linear(c,-16,11,frost),gold,1.25);
  path(c,'M-13 -6L-1 -11',undefined,ivory,1.25);
  jewel(c,-8,-10.5,2.6,red);

  const mana=['#fffef1','#fff49d','#e6b33f','#9b5614'];
  if(t===1) gem(c,19,7,6,mana);
  disc(c,1,7,9,edge);
  gem(c,1,7,7.8,mana);
  // Four bent fingers, with the forefinger crossing the top of the ball.
  path(c,'M9 -7L14 -3Q16 -1 14 3L12 7Q9 9 9 5L10 0L6 -3',skin,edge,1.2);
  path(c,'M4 -7L10 -3Q12 -1 11 2L9 6Q6 8 5 5L6 0L2 -2',skin,edge,1.2);
  path(c,'M-3 -5L5 -3Q8 -2 7 1L5 4Q2 6 1 3L2 1L-4 0',skin,edge,1.2);
  path(c,'M-12 -5Q-16 -1 -15 4L-10 11Q-7 14 -5 11Q-4 9 -7 6L-8 3L-3 -1Q-1 -4 -4 -6',skin,edge,1.25);
  path(c,'M-13 1L-13 4L-9 9M-3 -4L4 -2M4 -6L9 -3M10 -6L13 -3',undefined,'#ffdfa1',1.25);
  c.restore();
}
function beast(c:Pen,x:number,y:number,t:number,s:number,nocturnal:boolean) {
  c.save(); c.translate(x,y); c.scale(s,s);
  if(t<=0) {
    // Striped bee by day, luminous firefly by night and underground.
    path(c,'M-8 0Q-13 -12 -19 -9Q-21 -2 -8 2M-3 -1Q2 -16 16 -12Q20 -6 3 0Z',
      linear(c,-13,15,['#fff1bf','#b78042','#583739']),gold,.8);
    path(c,'M-8 1Q0 -6 12 1L17 6Q4 13 -8 6Z',linear(c,-2,11,['#fff5a6','#faad35','#c3450b']),ink,1.3);
    if(nocturnal) gem(c,10,5,5.8,['#ffffed','#fff684','#eac434','#c47610']);
    else path(c,'M-1 0L-2 7M6 0L5 8',undefined,ink,2.5);
    path(c,'M-9 4L-5 8L-8 12M0 6L4 10L1 13',undefined,'#44251f',2.3);
    gem(c,-11,2,5,rock);disc(c,-13,1,2,'#ff4521');
  } else if(t===1) {
    // A blue Cymmerian with crimson wings.
    path(c,'M-3 -1Q6 -16 18 -10L14 -5L18 -2L8 3Z',linear(c,-10,14,red),gold,.8);
    path(c,'M-10 -3L-15 -11L-7 -7L-3 -12L-1 -6L7 -4L11 5L18 8L10 9L3 5L0 13L-4 12L-3 4L-9 4L-12 9L-15 7L-12 1L-18 -1Z',
      linear(c,-10,22,frost),cyan,.9);
    path(c,'M0 -3L5 -9L14 -5L6 3Z',linear(c,-8,11,red),cyan,.8);
    disc(c,-10,-3,1.6,ink);
  } else {
    // The wyvern has a long snout, swept wing and a barbed tail.
    path(c,'M-20 0L-13 -5L-8 -4L-4 -10L-5 -1Q3 6 11 4L18 -1L16 -4L22 -5L21 2L19 0Q14 12 1 8L-4 12L-9 12L-6 6L-10 2L-19 3Z',
      linear(c,-5,16,rock),gold,1);
    path(c,'M-5 1Q3 -15 17 -12L11 -7L14 -6L5 4Z',linear(c,-12,16,red),gold,.9);
    path(c,'M-2 1L10 -8L4 2Z','#75192b');disc(c,-13,-2,1.4,'#ffeb72');
  }
  c.restore();
}
function eye(c:Pen) {
  path(c,'M-23 1Q-2 -24 23 1Q2 20 -23 1Z',linear(c,-12,23,['#f58292',ivory,'#d76780']),'#fbadb5',1.4);
  path(c,'M-18 1Q0 -11 18 1Q0 13 -18 1Z',ivory,'#9a4459',1);
  gem(c,0,0,7,['#efffbb','#95d676','#196346','#09253a']);disc(c,0,0,4,ink);disc(c,-2,-3,1.9,'white');
}
function arrow(c:Pen,x:number,y:number,d:number) {
  c.save(); c.translate(x,y); c.scale(d,1);
  path(c,'M-10 0L-2 -6V-2H11V2H-2V6Z',linear(c,-5,10,red),'#ff9567',.8); c.restore();
}
function mountain(c:Pen,f:number,t:number) {
  c.save();
  if(f===20) c.scale(1,-1);
  const mouth=f===16||f===18||f===20;
  const top=mouth?-6:-10;
  const earth=linear(c,-10,25,rock);
  path(c,'M-24 8L-15 2L-11 -4L-5 '+top+'H6L15 1L24 8Q0 17 -24 8Z',earth,'#cf9054',.8);
  path(c,'M-21 8L-9 -4L-15 7L-5 0L-8 9L-4 12L-15 10Z','#ffd49573');
  path(c,'M4 -4L8 2L7 10L4 12L3 5L-2 10Z M11 9L9 0L20 8Z','#3116229e');
  if(mouth) path(c,'M-9 -5Q0 -12 9 -5Q0 2 -9 -5Z',f===18?'#fff26a':'#2b1821',gold,1.1);
  if(f===15) for(let j=0;j<=Math.max(0,t);j++){
    const y=7-4*j;
    path(c,`M-23 ${y}Q0 ${y+10} 23 ${y}`,undefined,'#ffdb89',1.2);
  }
  if(f===17) path(c,'M-4 -9L3 -4L-3 1L7 4L1 13L2 6L-9 3L-3 -3Z','#170e19','#ffaa55',.85);
  if(f===18) path(c,'M-6 -4L-13 -15L-5 -11L-2 -6L1 -17L4 -7L13 -13L6 -3L3 -4L7 5L3 2L0 -4L-6 7L-5 -1Z',
    linear(c,-16,24,['#ff7726','#fff99d','#ff7b13','#cc2112']));
  if(f===25) for(let i=0;i<10;i++) gem(c,Math.sin(i*9)*17,-14+i%4*2,1.2+i%3,rock);
  c.restore();
}

export function spellArt(c:Pen,f:number,t=-1,nocturnal=false) {
  const level=t<0?2:t;
  c.lineJoin='round'; c.lineCap='round';
  if(t>=0 && [5,6,9,15,16,17,18,20,21,25].includes(f)){
    const scale=.69+.15*t;c.scale(scale,scale);
  }
  switch(f) {
    case 0:
      if(t===1) for(let j=-1;j<=1;j++) comet(c,j*16-4,0,.58);
      else if(t===2) {
        path(c,'M-19 8Q-3 -23 21 -1',undefined,'#ff8826',7);
        path(c,'M-19 8Q-3 -23 21 -1',undefined,ivory,3);
        gem(c,-18,6,8,flame);
      } else comet(c,-11,0,1);
      break;
    case 1:
      if(t===2) path(c,'M-19 -13H19V13H-19Z M-11 -13V13M11 -13V13',undefined,cyan,2);
      if(t===1) {
        for(let i=0;i<5;i++) gem(c,Math.cos(i*2.51)*13,Math.sin(i*2.51)*7,5,flame);
      } else {
        path(c,'M-24 0Q-10 -3 0 -15Q9 -3 24 0Q8 4 0 15Q-8 4 -24 0Z','#a750ad','#ffacd3',1);
        gem(c,0,0,10,['white','#ffdf63','#ff8e26','#a4367c']);
      }
      break;
    case 2:
      fortress(c,0,0,t>0?.78:1);
      if(t>0) for(const x of [-20,20]) {
        path(c,`M${x} 10v-13`,undefined,gold,2);
        gem(c,x,-4,5,t===1?flame:frost);
      }
      break;
    case 3:
      for(let j=level+1;j>0;j--){
        c.save();c.globalAlpha*=.48/j; rider(c,-8+j*7,0,.95); c.restore();
      }
      path(c,'M0 -9H24L6 -7Z M4 0H28L9 2Z M2 8H25L-4 10Z',cyan);
      rider(c,-10,0,1.03);
      break;
    case 4: case 10:
      rider(c,16,0,.68);
      if(f===4) beast(c,-16,0,t,.58,nocturnal);
      else if(t>0) fortress(c,-16,0,.44);
      else path(c,'M-22 10V-7L-17 -13L-13 -7V10Z',linear(c,-12,24,frost),cyan,1);
      arrow(c,1,t>0&&f===10?-5:0,.82);
      if(t>0&&f===10) arrow(c,1,5,-.82);
      break;
    case 5:
      path(c,'M-5 -3Q-6 -11 -10 -12M3 -5L5 -14M5 -8L11 -10',undefined,'#ac1c29',4);
      path(c,'M-14 -1Q-14 -9 -6 -9Q1 -5 5 -9C23 -12 12 9 -1 15Q-13 11 -14 -1Z',
        linear(c,-10,23,red),'#ff6b55',.9);
      path(c,'M-10 1Q-11 -5 -6 -5M6 -5L1 0L4 4M1 0L-4 4',undefined,'#ffab79',1.3);
      break;
    case 6:
      path(c,'M-16 -11Q-6 -9 0 -15Q6 -9 16 -11Q16 7 0 15Q-16 7 -16 -11Z',linear(c,-13,28,frost),ivory,1.4);
      path(c,'M0 -11L12 -8Q12 4 0 12Z','#1d346998');
      path(c,'M0 -11V11M-11 -6L0 -8L11 -6',undefined,'#f7ffff',1.1);
      break;
    case 7:
      for(const k of [-1,1]){
        c.save();c.scale(k,1);
        const bolt='M3 -13L15 -3L9 -2L19 6L12 5L16 14';
        path(c,bolt,undefined,'#3278be',5);
        path(c,bolt,undefined,'#efffff',2.5);c.restore();
        if(t>0 && (t===2||k===1)) gem(c,t===1?0:k*10,-6,8,frost);
      }
      break;
    case 8:
      rider(c,6,1,.91);
      path(c,'M-16 -13Q-5 -2 -17 12',undefined,t===2?gold:cyan,2+level);
      gem(c,-19,-6,4+level,flame);break;
    case 9: comet(c,-11,0,1,true);break;
    case 11:
      c.save(); c.globalAlpha*=.56; rider(c,t>0?7:0,0,1);c.restore();
      path(c,'M-12 9L6 9M-8 3L8 3M-6 -11L9 -11',undefined,'#b0e7ff9e',.96);
      if(t>0) gem(c,-14,-4,6,['white',gold,'#ed8a31','#bc429b']);
      if(t===2) comet(c,-17,7,.37);
      break;
    case 12:
      eye(c);
      if(t===1) rider(c,12,4,.71);
      if(t===2) beast(c,-10,0,0,.74,nocturnal);
      break;
    case 13: stealMana(c,t);break;
    case 14:
      rider(c,-14,4,.73);rider(c,14,-4,.72,'#b22226');
      path(c,'M-12 -2Q-8 -10 0 1T12 -6',undefined,gold,1.9);
      if(t>0) gem(c,0,0,6,t===1?flame:red);break;
    case 15: case 16: case 17: case 18: case 20: case 25: mountain(c,f,t);break;
    case 19: beast(c,0,0,t,1.22,nocturnal);break;
    case 21:
      for(let i=6;i>=0;i--){
        const x=Math.sin(i*.86)*4,y=i*4-12,r=16-i*2.02;
        path(c,`M${x-r} ${y-2}q${r} 6 ${2*r} -3q${-r*.4} 8 ${-r*1.65} 7Z`,linear(c,y-2,7,frost));
      }
      break;
    case 22:
      gem(c,16,4,6,['white','#87e36e','#339459','#14375a']);gem(c,4,-2,11,flame);gem(c,-11,2,10,red);
      if(t===2) {
        for(const x of [-8,5]) path(c,'M'+x+' -14l-5 14h6l-5 13 15 -18h-7l4 -9Z',ivory,'#408bd4',1);
      } else if(t>=0) {
        comet(c,-13,0,.42);
        if(t===1) comet(c,4,0,.42);
      }
      break;
    case 23:
      gem(c,t>=0?-10:0,0,12,frost);
      if(t>=0) {
        const count=1<<t;
        for(let j=0;j<count;j++) comet(c,7,(j-(count-1)/2)*(t===2?7:10),t===2?.34:.45);
      }
      break;
    case 24:
      rider(c,11,0,.86,'#b72133');
      path(c,'M-23 -10H-4L-8 9L-14 14L-21 9Z',linear(c,-12,24,red),gold,1.8);
      jewel(c,-14,0,4,t===1?flame:red);break;
  }
}
