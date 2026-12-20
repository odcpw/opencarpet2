// Record a real native flight once, then feed its exact publications to each display treatment.
import { chromium } from '@playwright/test';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { createHash } from 'node:crypto';

const [base, out] = process.argv.slice(2);
if (!base || !out) throw Error('Pass the isolated gameplay bridge URL and an output directory.');
await mkdir(out,{recursive:true});
const browser = await chromium.launch({executablePath:'/opt/google/chrome/chrome',args:[
  '--use-gl=angle','--use-angle=vulkan','--enable-features=Vulkan','--disable-vulkan-surface',
  '--ignore-gpu-blocklist','--autoplay-policy=no-user-gesture-required',
]});
const packets = [], packetTimes = [], assets = new Map(), pending=[];
const pathOf = u => new URL(u).pathname + new URL(u).search;
const viewport = {width:1440,height:1080};
const setup = async (search, playback) => {
  const page=await browser.newPage({viewport,deviceScaleFactor:1});
  const errors=[];
  page.on('pageerror', e=>errors.push(e.message));
  page.on('console', m=>{if(m.type()==='error' && /WebGL|shader|TypeError/.test(m.text()))errors.push(m.text());});
  let index=0, startTime=0;
  if(playback){
    await page.route('**/original-api/**',async route=>{
      const r=route.request(), key=pathOf(r.url()), pname=new URL(r.url()).pathname;
      if(r.method()==='POST')return route.fulfill({json:{ok:true,running:true,next_sequence:r.postDataJSON().sequence+1}});
      if(pname.endsWith('/world-packet')){
        if (!startTime && index) return route.fulfill({status:204,headers:{'X-Scene-Pending':'1'}});
        const at=Math.min(index,packets.length-1);
        if(startTime && index<packets.length){
          const target=startTime+packetTimes[at]-packetTimes[0];
          await new Promise(resolve=>setTimeout(resolve,Math.max(0,target-performance.now())));
        }
        const packet=packets[at];
        if(index<packets.length)index++;
        return route.fulfill({body:packet,contentType:'application/octet-stream'});
      }
      const stored=assets.get(key) ?? assets.get(pname);
      if(stored)return route.fulfill(stored);
      return route.continue();
    });
  }else{
    page.on('response', res=>{
      const url=res.url();
      if(!url.includes('/original-api/')||res.status()!==200||res.request().method()!=='GET')return;
      const key=pathOf(url),pname=new URL(url).pathname;
      const at=pname.endsWith('/world-packet')?packets.push(null)-1:-1;
      if(at>=0)packetTimes[at]=performance.now();
      pending.push((async()=>{
        const body=await res.body();
        if(at>=0){packets[at]=body;return;}
        const response={body,contentType:res.headers()['content-type']??'application/octet-stream'};
        assets.set(key,response); if(!assets.has(pname))assets.set(pname,response);
      })().catch(()=>{}));
    });
  }
  await page.goto(base+'/?visual=voxel&'+search);
  await page.waitForFunction(()=>window.voxelMetrics && window.originalState?.player_pose,undefined,{timeout:120000});
  const gpu=await page.evaluate(()=>window.voxelMetrics.gpu);
  if(!/Intel/i.test(gpu)||/SwiftShader/i.test(gpu))throw Error('Expected hardware-accelerated Intel WebGL, got '+gpu);
  return {page,errors,packetCount:()=>index,start:()=>{startTime=performance.now();}};
};
try{
  const {page,errors}=await setup('aa=off',false);
  await page.keyboard.down('KeyW');await page.waitForTimeout(700);
  await page.keyboard.down('ArrowRight');await page.waitForTimeout(800);
  await page.keyboard.up('ArrowRight');await page.waitForTimeout(650);
  await page.keyboard.up('KeyW');await page.waitForTimeout(2200);
  await page.keyboard.press('KeyP');await page.waitForTimeout(250);
  await Promise.allSettled(pending); await page.close();
  if(errors.length)throw Error(errors.join('\n'));
  for(let i=packets.length-1;i>=0;i--)if(!packets[i]){packets.splice(i,1);packetTimes.splice(i,1);}
  const state = p=>{const at=16+p.readUInt32LE(4);return JSON.parse(p.subarray(at,at+p.readUInt32LE(8)).toString());};
  const start=state(packets[0]),end=state(packets.at(-1));
  if(packets.length<25 || JSON.stringify(start.player_pose)===JSON.stringify(end.player_pose))throw Error('Need an actual moving flight');
  const hash=createHash('sha256');packets.forEach(p=>hash.update(p));
  const flight={packets:packets.length,ticks:[start.tick,end.tick],pose:[start.player_pose,end.player_pose],sha256:hash.digest('hex')};
  const studies=[
    ['source','aa=off&hdr=0&grade=0&relief=0&parallax=0&sourceShade=0&contact=0&mist=0&shafts=0&reflection=0'],
    ['fxaa','aa=fxaa'],['msaa','aa=msaa'],['off','aa=off'],['temporal','aa=temporal'],['upscale','aa=upscale'],
    ['without-hdr','hdr=0'],['without-bloom','bloom=0'],['without-grade','grade=0'],['grain','grain=1'],
  ];
  const rows=[];
  for(const [name,params] of studies){
    const {page,errors,packetCount,start}=await setup(params,true);
    await page.locator('#original').screenshot({path:join(out,name+'-village.png')});
    await page.evaluate(()=>{window.sampleTimes=[];let prev=0;function sample(t){if(prev)window.sampleTimes.push(t-prev);prev=t;window.measureId=requestAnimationFrame(sample);}window.measureId=requestAnimationFrame(sample);});
    start();
    await page.waitForFunction(target=>BigInt(window.originalState?.tick??0)>=BigInt(target),String(end.tick),{timeout:60000});
    const result=await page.evaluate(()=>{cancelAnimationFrame(window.measureId);return {times:window.sampleTimes,metrics:window.voxelMetrics,tick:window.originalState.tick};});
    await page.locator('#original').screenshot({path:join(out,name+'.png')});
    await page.close();
    const t=result.times.slice(1).sort((a,b)=>a-b);
    if(errors.length||t.length<10)throw Error(name+': '+errors.join('\n')+' samples '+t.length);
    const row={name,frames:t.length,fps:1000*t.length/t.reduce((a,b)=>a+b,0),p95:t[Math.floor(t.length*.95)],gpu:result.metrics.gpu,width:result.metrics.width,height:result.metrics.height,calls:result.metrics.calls,triangles:result.metrics.triangles,packets:packetCount(),tick:result.tick};
    rows.push(row);console.log(JSON.stringify(row));await writeFile(join(out,'review.json'),JSON.stringify({flight,rows},null,2));
  }
}finally{await browser.close();}
