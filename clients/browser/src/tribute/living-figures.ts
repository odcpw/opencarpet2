// Costume accents in the coordinate system of the original walk strips.
// The moving indexed frame still supplies the pose, outline, hands and feet.
type Pen = CanvasRenderingContext2D;
type Color = string | CanvasGradient;
type Direction = 'back' | 'profile' | 'front';
const ink='#2d191c', walnut='#713827', copper='#b97335', honey='#f4c775', pearl='#fff2bc';

function stroke(c:Pen, path:string, color:Color, width:number) {
  c.strokeStyle=color; c.lineWidth=width; c.stroke(new Path2D(path));
}

function fill(c:Pen, path:string, color:Color) {
  c.fillStyle=color; c.fill(new Path2D(path));
}

function oval(c:Pen, x:number, y:number, rx:number, ry:number, color:Color) {
  c.beginPath(); c.ellipse(x,y,rx,ry,0,0,Math.PI*2);
  c.fillStyle=color; c.fill();
}

function across(c:Pen, half:number, ...stops:string[]) {
  const gradient=c.createLinearGradient(-half,0,half,0);
  stops.forEach((s,i)=>gradient.addColorStop(i/(stops.length-1),s));
  return gradient;
}

function portrait(c:Pen, dir:Direction, beard:boolean, skeleton=false) {
  if (dir==='back') return;
  c.save();
  if(dir==='profile') { c.translate(1.65,0); c.scale(.72,1); }
  const skin=skeleton ? across(c,3,'#554337','#efdaa8','#958570','#493b3b')
    : across(c,3,'#5d3028','#e49858','#bd6741','#612c27');
  fill(c,'M-3.7 2 Q-1 0 3.3 2 L3 7 Q1.8 10 -1 9 L-3 7Z',skin);
  const shadow=skeleton?'#261b1b':ink;
  for(const side of [-1,1]){
    if (dir==='profile' && side<0) continue;
    c.save(); c.scale(side,1);
    stroke(c,'M.5 4.9 Q1.85 4.12 2.9 4.61',shadow,.63);
    oval(c,1.66,5.28,skeleton?1.14:.73,skeleton ? .89 : .45,shadow);
    oval(c,1.45,5.19,.22,.21,skeleton?'#ff5e19':pearl);
    c.restore();
  }
  fill(c,'M.15 4.74 L.9 6.8 L-.39 6.73Z',skeleton?ink:'#f9b570');
  if (beard) {
    fill(c,'M-3.41 5.59 L-1.9 7.06 L0 6.68 L2.38 7.03 L3.2 5.26 Q3.4 10 0 11.09 Q-3.72 9.37 -3.41 5.59Z',
      across(c,3.5,ink,'#61372b','#321c1b','#21151c'));
    for(let x=-2;x<=2;x++) stroke(c,'M'+x+' 8 l.23 1.19','#cc885d77',.23);
  }
  stroke(c,'M-.78 7.58 Q0 7.82 1.24 7.44',beard?'#c67755':walnut,.32);
  c.restore();
}

function turban(c:Pen, dir:Direction, dark=false) {
  const cloth=dark ? ['#17203a','#496080','#11172c'] : ['#6c6680','#f2e4ca','#9babc7','#504662'];
  const dye=across(c,5.6,...cloth);
  if(dir==='back') oval(c,0,5.3,4.25,4.8,dye);
  oval(c,0,2.8,5.55,2.84,dye);
  for(let i=0;i<3;i++){
    c.save();c.translate(0,1.9+.89*i);
    stroke(c,i===1?'M-5 .2 Q-.2 1.4 5 -.9':'M-5 -.6 Q1 1.4 5 -.1',dark?'#121829':'#4f49667d',.57);
    stroke(c,'M-4.72 -.89 Q-1 .4 3.8 -.13',dark?'#9ca9be':'#fff6ed',.29);
    c.restore();
  }
  if(dir!=='back'){
    const x=dir==='profile'?3.74:.55;
    oval(c,x,2.81,.92,1.3,honey);oval(c,x,2.81,.6,.84,'#11696c');
    oval(c,x-.14,2.5,.21,.28,pearl);
  }
}

function braid(c:Pen, path:string) {
  stroke(c,path,'#321416c9',1.47);
  stroke(c,path,copper,.97);
  stroke(c,path,honey,.48);
  c.setLineDash([.5,1.26]);stroke(c,path,pearl,.71);c.setLineDash([]);
}

function robe(c:Pen, dir:Direction, h:number) {
  const lower=h*.86;
  if(dir==='front'){
    braid(c,'M-8 10 Q0 22 8 10');
    braid(c,'M0 16 Q-1 28 0 '+lower);
    for(let y=17;y<24;y+=2.17) oval(c,1.22,y,.52,.56,honey);
    oval(c,0,16,1.47,1.76,copper);oval(c,0,16,.86,1.12,'#04717c');
  } else if(dir==='back'){
    braid(c,'M-8 11 Q0 19 8 11');
  } else braid(c,'M-5 9 Q0 15 4 15');
  c.save(); c.translate(0,lower);
  braid(c,'M-18 -1 Q0 1 18 -1');
  stroke(c,'M-18 -4 Q0 -2 18 -4','#f6d98699',.48);
  for(let x=-15;x<17;x+=3){
    stroke(c,'M'+x+' -1.76 l1.4 -1.38 l1.4 1.38 l-1.4 1.29Z','#f8d58bcd',.41);
  }
  c.restore();
}

function carrier(c:Pen) {
  const clay=across(c,9,'#4e2820','#b35b32','#ecaa67','#ba6338','#683327','#412121');
  fill(c,'M-6.24 .7 Q-5 2 -7 3 C-12 9 -8 14 -4 14.5 H4 C8 14 12 9 7 3 Q5 2 6.24 .7Z',clay);
  oval(c,0,1,6.34,.98,'#eda96d');oval(c,0,.7,5.46,.62,'#572c28');
  stroke(c,'M-8.6 6 Q0 8 8.6 6 M-9 9 Q0 11 9 9','#612321',.76);
  for(let x=-9;x<9;x+=3) stroke(c,'M'+x+' 7.36 l1.49 1.92 l1.49 -1.92',pearl,.45);
  stroke(c,'M-3 3 Q-7 7 -4 12','#ffe2a258',1.39);
}

function archer(c:Pen, dir:Direction, shooting:boolean) {
  if (dir==='back') {
    stroke(c,'M5 10 L-7 26','#271918',4.9);
    stroke(c,'M5 10 L-7 26','#8c5029',3.35);
    stroke(c,'M3 9 L-8 24',honey,.57);
    braid(c,'M2 11 l4 3');
  } else if(!shooting) {
    stroke(c,'M-9 10 Q-1 14 7 21',ink,1.79);
    stroke(c,'M-9 10 Q-1 14 7 21',copper,.76);
  }
  if(shooting && dir==='profile'){
    // Segmented leather guard along the extended arm.
    fill(c,'M11 11 L18 10 L18.5 14 L12 15Z',walnut);
    for(let i=11;i<19;i+=2) stroke(c,'M'+i+' 10.56 l.86 4.31',honey,.59);
  }
  stroke(c,'M-8 23 Q1 24.7 8 23',walnut,2.64);
  braid(c,'M-8 22 Q1 23.7 8 22');
  if(dir==='front'){oval(c,0,23,1.98,1.57,honey);oval(c,0,23,1.23,1.03,walnut);}
}

// Recover the rolling lower edge from the actual pose. The runner uses the
// width and foreshortening of that view and cannot extend below the rug.
function carpet(c:Pen, k:number, width:number, height:number, pixels:Uint8Array) {
  const bottom=new Float32Array(width);
  for(let x=0;x<width;x++){
    for(let y=height-1;y>height*.68;y--){
      if(pixels[y*width+x]) { bottom[x]=y+1; break; }
    }
  }
  const owner=k<8 ? 0 : 1+Math.floor((k-203)/8);
  const view=k<8 ? k : (k-203)%8;
  const dye=['#6d3820','#412651','#8f241d','#402738','#793421','#8d2331','#5d2133','#1b533a'][owner]!;
  const span=[15,14,11,7,7,12,14,16][view]!;
  c.save();
  const path=new Path2D();
  const rib=(u:number)=>{
    for(let x=0;x<width;x++) {
      const y=(bottom[Math.max(0,x-1)]! + 2*bottom[x]! +bottom[Math.min(width-1,x+1)]!)*.25;
      const t=Math.min(1,Math.min(x,width-x-1)/(width*.25));
      const py=y-.8-u*span*(.22+.78*t);
      if(!x)path.moveTo(x,py);
      else path.lineTo(x,py);
    }
  };
  rib(.19); rib(.74);
  c.lineWidth=2.6; c.strokeStyle=dye; c.stroke(path);
  c.lineWidth=.77; c.strokeStyle='#f7c971'; c.stroke(path);
  for(let j=-3;j<=3;j++){
    const x=width*(.5+j*.125), y=bottom[Math.floor(x)]!;
    if(y===0)continue;
    const scale=span*(j===0 ? .38 : .25);
    c.save(); c.translate(x,y-.50*span);
    c.scale(j===0?width*.135:width*.062,scale);
    fill(c,'M-1 0 L0 -1 L1 0 L0 1Z',dye);
    fill(c,'M-.82 0 L0 -.84 L.82 0 L0 .84Z','#d89b52');
    fill(c,'M-.64 0 L0 -.66 L.64 0 L0 .66Z',dye);
    fill(c,'M-.38 0 L0 -.41 L.38 0 L0 .41Z',pearl);
    c.restore();
  }
  c.restore();
  // The white-turbaned rider has an exposed face. Other wizards retain
  // their hoods, skulls, masks and heraldry.
  const x=headCenter(pixels,width);
  c.translate(x,1);
  if(owner===0){
    const dir=view<4?'back':view<6?'profile':'front';
    c.scale(1.28,1.32);
    portrait(c,dir,false);
    turban(c,dir);
    if(dir==='front')braid(c,'M-5 9 L-3 19 M5 9 L3 19');
  } else if(view>=5) {
    c.translate(0,6);
    stroke(c,'M-4 5 Q0 9 4 5',honey,.63);
    oval(c,0,7,1.1,1.27,dye);
    oval(c,-.27,6.74,.48,.56,pearl);
  }
}

function headCenter(pixels:Uint8Array,width:number) {
  const top=Math.floor(pixels.findIndex(x=>x!==0)/width);
  let sum=0,count=0;
  for(let i=top*width;i<(top+5)*width;i++) {
    if(pixels[i]) { sum+=i%width+.5; count++; }
  }
  return count ? sum/count : width*.5;
}

// A footfall moves the top of the sheet down by one texel. A uniform
// translates the same brushwork without allocating a new canvas per tick.
export function stepOffset(pixels:Uint8Array,width:number) {
  for(let i=0;i<width;i++) if(pixels[i]) return 0;
  return 1;
}

export function figureSurface(k:number,width:number,height:number,pixels:Uint8Array) {
  const rider=(k<8 || k>=203 && k<=258) && width>=74 && width<=120;
  if(typeof document==='undefined' || width<16 || (!rider && width>48) || height<36 || height>76) return;
  const archerPose=k>=8 && k<=13 || k>=121 && k<=123;
  const dead=k>=110 && k<=115;
  const trader=k>=138 && k<=140;
  const builder=k>=141 && k<=143;
  const veiled=k>=135 && k<=137;
  const porter=k>=199 && k<=201;
  const brown=k>=155 && k<=157;
  const robed=k>=132 && k<=134 || k>=180 && k<=185;
  if(!(rider || archerPose || dead || trader || builder || veiled || porter || brown || robed)) return;
  const base=archerPose ? (k>=121?121:8) : dead?110 : porter?199 : brown?155:0;
  const dir=(['back','profile','front'] as const)[(k-base)%3]!;
  const sheet=document.createElement('canvas');
  const scale=rider ? 2 : 4;
  sheet.width=width*scale;sheet.height=height*scale;
  const c=sheet.getContext('2d', { willReadFrequently: true });
  if(!c) return;
  c.scale(scale,scale);
  if(rider){ carpet(c,k,width,height,pixels); return sheet; }
  const x=headCenter(pixels,width);
  c.translate(trader ? width*(k===139 ? .77 : .57) : x,0);
  c.lineCap='round';
  if(porter) {
    carrier(c);
    c.translate(0,14);turban(c,'back');
    robe(c,dir,height-14);
  } else if(archerPose) {
    archer(c,dir,k>=11);
    portrait(c,dir,true);
    turban(c,dir,true);
  } else if(builder) {
    portrait(c,dir,true);
    oval(c,-.15,1.34,3.48,1.19,'#583422');
    if(dir==='front') braid(c,'M-6 10 Q-2.8 16 -5.7 21 M6 10 Q3.2 16 6 20');
  } else if(trader) {
    if(dir!=='back'){
      c.translate(0,8.65);
      portrait(c,dir,false);turban(c,dir,true);
      braid(c,'M-7 10 L0 17 L5 11');
    } else braid(c,'M-10 5 L2 23 L9 10');
  } else if(dead) {
    portrait(c,dir,false,true);
    braid(c,'M-7 10 Q0 16 7 10');
  } else {
    robe(c,dir,height);
    if(veiled) {
      if(dir!=='back') stroke(c,'M0 4 h3',honey,.6);
    } else {
      if(brown) { c.translate(0,1.1); c.scale(.75,.78); }
      portrait(c,dir,!brown);
      if(brown) {
        fill(c,'M-5 3 Q-5 -2 2 -.9 L5 2 L1 1 Q-3 3 -4 7Z','#332023');
        stroke(c,'M-4.5 2.3 Q-1 .2 4 .86','#865a39',.68);
      } else turban(c,dir);
    }
  }
  return sheet;
}

// Small still lifes share the figures' materials. Preserve the original
// contours and let the stone and wood underneath show through the washes.
export function ornamentSurface(k:number, width:number, height:number) {
  if (typeof document==='undefined') return;
  const scroll=k===259 && width===32 && height===12;
  const barrel=k===422 && width===26 && height===27;
  const amphora=k===423 && width===20 && height===25;
  const boulder=k===61 && width===32 && height===31;
  if (!(scroll || barrel || amphora || boulder)) return;
  const sheet=document.createElement('canvas');
  sheet.width=width*4;
  sheet.height=height*4;
  const c=sheet.getContext('2d', { willReadFrequently: true });
  if (!c) return;
  c.scale(4,4);
  c.lineCap='round';
  if (scroll) {
    const paper=c.createLinearGradient(0,1,0,12);
    ['#783d1d','#efc06d','#e0a453','#ae6835','#66331f'].forEach((s,i)=>paper.addColorStop(i/4,s));
    fill(c,'M0 1 H29 V12 H0Z',paper);
    stroke(c,'M0 7 Q9 8 24 7 M3 8.2 L24 8.6','#7d4525',.32);
    oval(c,27.8,6.35,3.62,5.29,honey);
    oval(c,27.8,6.5,2.97,4.56,walnut);
    stroke(c,'M26 10 Q30 12 30 6 Q30 1 27 3 Q24 6 27 8 Q29 8 28 5',honey,.54);
    stroke(c,'M13 10 C10 5 13 1 18 1 Q20 1 20 3','#801631',2.3);
    stroke(c,'M13 10 Q10 6 14 2','#ff676b',.61);
    oval(c,13,6,2.56,2.64,copper);
    oval(c,13,6,1.96,2.05,'#941325');
    stroke(c,'M13 4.45 l.48 1.1 1 .32 -1 .42 -.48 1.2 -.53 -1.2 -1 -.42 1 -.32Z',honey,.33);
  } else if (barrel) {
    c.translate(13,0);
    c.fillStyle=across(c,13,'#2e1a19','#b06934','#d18c49','#a85d26','#482416');
    c.globalAlpha=.59; c.fillRect(-13,0,26,27); c.globalAlpha=1;
    for (let x=-10;x<=10;x+=4) {
      const seam='M'+x+' 0 q'+x*.37+' 14 0 27';
      stroke(c,seam,'#432220',.52);
      c.translate(.54,0);stroke(c,seam,'#ffc46f88',.43);c.translate(-.54,0);
    }
    for (const y of [6,21]) {
      const hoop='M-13 '+(y-1.2)+' Q0 '+(y+1.2)+' 13 '+(y-1.2);
      stroke(c,hoop,'#2c191b',4.06);
      stroke(c,hoop,across(c,13,'#292026','#838497','#efe4ca','#787685','#36313d'),2.97);
      for(let x=-10;x<=10;x+=5){
        const py=y-.0069*x*x;
        oval(c,x,py,.59,.66,'#412d26');oval(c,x-.13,py-.21,.36,.32,pearl);
      }
    }
  } else if (amphora) {
    c.translate(10,0);
    c.fillStyle=across(c,10,'#472422','#bc6337','#e4a060','#bc663a','#532a23');
    c.globalAlpha=.74;c.fillRect(-10,0,20,25);c.globalAlpha=1;
    oval(c,0,1,6,1.63,honey);oval(c,0,.84,4.41,.86,walnut);
    braid(c,'M-6 3 Q0 4 6 3 M-9 18 Q0 20 9 18');
    fill(c,'M-10 8 Q0 10 10 8 V13 Q0 15 -10 13Z','#79362b');
    for(let x=-10;x<10;x+=4) {
      const y=11.5-.009*(x+2)**2;
      stroke(c,'M'+x+' '+y+' l2 -1.98 2 1.98 -2 1.9Z',honey,.46);
      oval(c,x+2,y,.63,.65,'#6ed0c1');
    }
    stroke(c,'M-2 5 Q-8 8 -4 17','#fff8ce4d',1.56);
  } else {
    // The Castle projectile is a cluster of rounded ochre stones.
    for (const path of [
      'M5 3 Q12 4 12 8 Q19 5 23 11 L30 8',
      'M1 11 Q6 13 7 17 Q8 23 18 20 L24 14 L23 11',
      'M12 8 L7 13 M7 17 L2 21 M18 20 L20 26 L17 31 M20 26 L29 22 M24 14 L32 17',
    ]) {
      stroke(c,path,'#43231862',1.83);
      stroke(c,path,'#3b201ab0',.62);
      c.translate(0,1); stroke(c,path,'#ffe19862',.45); c.translate(0,-1);
    }
  }
  return sheet;
}
