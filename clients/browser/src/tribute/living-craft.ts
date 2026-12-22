// Small, fixed-pose props are drawn in their native coordinate systems. No
// frame selection lives here. The engine still chooses the view and mirror.
type Pen = CanvasRenderingContext2D;
type Pigment = string | CanvasGradient;

function line(c: Pen, width: number, ink: Pigment, ...points: number[]) {
  c.beginPath();
  c.moveTo(points[0]!, points[1]!);
  for (let i = 2; i < points.length; i += 2) c.lineTo(points[i]!, points[i+1]!);
  c.strokeStyle = ink;
  c.lineWidth = width;
  c.stroke();
}

function wash(c: Pen, x: number, y: number, w: number, h: number, ...colors: string[]) {
  const g = c.createLinearGradient(x, y, x+w, y+h);
  colors.forEach((color, i) => g.addColorStop(i / (colors.length - 1), color));
  return g;
}

function dot(c: Pen, x: number, y: number, radius: number, ink: Pigment) {
  c.fillStyle = ink;
  c.beginPath();
  c.arc(x, y, radius, 0, 2*Math.PI);
  c.fill();
}

const gilt = '#e8b458', bronze = '#5e3018', ivory = '#fff0ae';

// The eight team colors are in texture order, after the engine's owner mapping.
const silk = [
  ['#f9f2df','#bdc2d2','#353648'], ['#ff8c64','#df242b','#630a1c'],
  ['#f5bcca','#bb699b','#492446'], ['#98cbff','#4569d1','#16245e'],
  ['#b7d775','#469956','#153b2b'], ['#ffe6c3','#f29089','#883849'],
  ['#ffe192','#f08e2f','#893515'], ['#947767','#49383d','#140f1a'],
] as const;

function balloon(c: Pen, team: number) {
  c.translate(29,0);
  const [shine, dye, shade] = silk[team]!;
  const brass = wash(c,-26,0,52,0,bronze,gilt,ivory,'#aa642a',gilt,'#88441b');
  const hull = new Path2D('M0 9 C5 14 28 20 28.8 30 C30 38 24 42 24 53 Q11 62 5 71 H-5 Q-11 62 -24 53 C-24 42 -30 38 -28.8 30 C-28 20 -5 14 0 9Z');
  c.save();
  c.clip(hull);
  c.fillStyle = wash(c,0,9,0,62,dye,shine,dye,dye,shade,shade);
  c.fillRect(-30,8,60,65);
  // Lobed silk gores, foreshortened at the sides of the envelope.
  function gore(x: number) {
    c.moveTo(0,9);
    c.bezierCurveTo(6*x,17,35*x,19,28*x,37);
    c.bezierCurveTo(24*x,48,28*x,51,5*x,71);
  }
  for(let j=-5;j<=5;j++) {
    const x = Math.sin(j*Math.PI/10);
    c.beginPath();
    gore(x);
    c.strokeStyle = '#390e2260'; c.lineWidth = 1.65; c.stroke();
    c.strokeStyle = '#ffe4a897'; c.lineWidth = .37; c.stroke();
  }
  const velvet=c.createRadialGradient(-10,26,1,-9,27,40);
  velvet.addColorStop(0,'#fff1c862'); velvet.addColorStop(.39,'#fffced00'); velvet.addColorStop(1,'#1708269c');
  c.fillStyle=velvet; c.fillRect(-30,8,60,65);
  // Narrow woven bands follow the curvature, including the chevron border.
  for (const y of [29,37,39,51,53]) {
    c.beginPath();c.moveTo(-29,y-2);c.quadraticCurveTo(0,y+2,29,y-2);
    c.lineWidth=y===53?2:.85;c.strokeStyle=bronze;c.stroke();
    c.strokeStyle=brass;c.lineWidth=y===53?1.2:.4;c.stroke();
  }
  for(let j=-9;j<=9;j++) {
    const a=j*Math.PI/19, x=29*Math.sin(a), w=2.4*Math.cos(a), y=33-.0024*x*x;
    line(c,.53,brass,x,y-3,x+w,y,x,y+3,x-w,y,x,y-3);
    dot(c,x,y,.62,brass);
  }
  for(let j=-4;j<=4;j++) {
    const x=24*Math.sin(j*Math.PI/9);
    line(c,.36,gilt,x-3,39,x,45,x+3,39);
    dot(c,x,45,.78,brass);
    line(c,.38,brass,x,45,x,48);
  }
  c.restore();
  // Finial, suspension lines and the basket's shadowed interior.
  line(c,1.4,bronze,0,1,0,11);
  line(c,.6,ivory,-.3,1,-.3,10);
  dot(c,0,3,2,brass);dot(c,-.6,2.3,.68,ivory);
  for(const side of [-1,1]) {
    for(const x of [6,17,24]) {
      const end=x*.49;
      line(c,.96,'#30201a',side*x,52,side*end,72);
      line(c,.37,'#d6ac72',side*x-.24,52,side*end-.24,72);
      dot(c,side*x,52,1.05,bronze);dot(c,side*x-.2,51.8,.65,ivory);
    }
  }
  c.fillStyle = '#281813';
  c.fill(new Path2D('M-14 69 Q0 67 14 69 L10 82 Q0 87 -10 82Z'));
  for(let j=0;j<9;j++) {
    const w=13.3-.49*j,y=70+j*1.48;
    line(c,1.05,j%2 ? '#90522e':'#ba7744',-w,y,w,y);
    for(let k=-4;k<=4;k++) {
      const x=w*k/5;
      line(c,.97,(j+k)%2 ? '#45231c':'#ecad60',x,y-.44,x+.36,y+.55);
    }
  }
  for(const x of [-12,-6,6,12]) {
    line(c,1.8,bronze,x,69,x*.75,82);
    line(c,.53,gilt,x-.4,69,x*.75-.4,82);
  }
  line(c,1.64,brass,-13.5,70,13.5,70);
  dot(c,0,76,3.3,bronze);dot(c,0,76,2.64,brass);dot(c,0,76,1.82,dye);
}

// Tail and tip in fractional coordinates. End-on views share the same nock,
// but the head hides the shaft when the projectile is approaching the eye.
const axes = [[.48,.83,.70,.06],[.055,.76,.965,.065],[.04,.63,.98,.27],
  [.055,.25,.95,.86],[.5,.07,.5,.98]] as const;

function arrow(c: Pen, view: number, hot: boolean, width: number, height: number) {
  const [x0,y0,x1,y1]=axes[view]!;
  const dx=(x1-x0)*width,dy=(y1-y0)*height;
  const length=Math.hypot(dx,dy);
  c.translate(x0*width,y0*height);
  c.rotate(Math.atan2(dy,dx));
  const near=view===4, away=view===0;
  const wing=near ? width*.42 : away ? width*.4 : Math.min(height*.36,5);
  const socket=length*(near ? .61 : away ? .66 : .73);
  const quill=length*(near ? .47 : away ? .39 : .33);
  line(c,2.6,'#40251a',0,0,socket+1,0);
  line(c,1.55,'#ae6533',0,-.21,socket+1,-.21);
  line(c,.45,'#f8c782',0,-.69,socket+1,-.69);
  for(const side of [-1,1]) {
    c.save(); c.scale(1,side);
    c.beginPath();
    c.moveTo(.12*quill,0); c.lineTo(near ? 4 : 1.3,wing);
    c.quadraticCurveTo(quill*.79,wing*.97,quill,0);
    c.fillStyle=wash(c,0,0,0,wing,'#6c5344','#fcecd7','#a3acbe','#ebefed');c.fill();
    for(let i=1;i<11;i++){
      const u=i/11;
      line(c,.33,'#54342580',quill*u,0,quill*u*.8,wing*(1-u*u));
    }
    c.restore();
  }
  line(c,1.13,'#503425',0,0,quill+.4,0);
  line(c,.4,'#f3d091',0,-.28,quill,-.28);
  for (let i=0;i<3;i++) line(c,.47,gilt,socket-i*.86,-1,socket+.23-i*.86,1);
  c.translate(socket,0);
  const blade=length-socket, span=near?width*.48:away?3.4:3.45;
  for(const s of [-1,1]){
    c.save(); c.scale(1,s);
    c.beginPath(); c.moveTo(-.54,0); c.lineTo(near ? 1.1 : -1.3,span); c.lineTo(blade,0);
    c.fillStyle=s===1?'#394958':'#cadce6'; c.fill();
    line(c,.53,s===1?'#7b8a93':'#f4fdff',near ? 1.1 : -1.3,span,blade-.4,0);
    c.restore();
  }
  if (hot) {
    const g = wash(c,-blade,0,2*blade,0,'#ac230000','#ed4705','#ffac14','#fff7ac');
    c.fillStyle=g;
    for(let i=-4;i<=4;i++){
      const y=span*i*.23;
      c.beginPath();c.moveTo(blade*.94,0);
      c.bezierCurveTo(blade*.55,y*1.68, -.2*blade,y*.58,-blade*(.88+.61*Math.sin(i*9)),y*1.04);
      c.quadraticCurveTo(blade*.18,y*.92,blade*.94,0); c.fill();
    }
    line(c,1.24,'#fff599',0,0,blade-.7,0);
  }
}

// Guard against other games and replacement frames reusing an index.
export function flightProp(selector: number, width: number, height: number) {
  if (selector>=88 && selector<=95 && width===58 && (height===84 || height===85)) return 'balloon';
  if (selector<105 || selector>120) return;
  const fire=selector>=116;
  const view=selector-(fire ? 116 : 105);
  const matches = [
    width===18 && height===24,
    (width===35 || fire && width===36) && height===14,
    width===50 && height===12,
    width===38 && (height===18 || fire && height===17),
    (fire ? width===33 || width===34 : width===40) && height===31,
  ];
  if (matches[view]) return fire ? 'flaming' : 'arrow';
}

export function craftSurface(selector: number, width: number, height: number) {
  const kind=flightProp(selector,width,height);
  if (!kind || typeof document==='undefined') return;
  const sheet=document.createElement('canvas');
  sheet.width=width*4; sheet.height=height*4;
  const c=sheet.getContext('2d', { willReadFrequently: true });
  if (!c) return;
  c.scale(4,4);
  if (kind==='balloon') {
    c.scale(1,height/85);
    balloon(c,selector-88);
  } else {
    const hot=kind==='flaming';
    arrow(c,selector-(hot ? 116 : 105),hot,width,height);
  }
  return sheet;
}
