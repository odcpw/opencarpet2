// From clients/browser run CHROME=/path/to/chrome node tests/living-ridge.mjs.
// Use a real WebGL2 device for driver verification. No game data required.
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';
import { build } from 'vite';

const entry=fileURLToPath(new URL('living-ridge-scenario.ts',import.meta.url));
const result=await build({configFile:false,logLevel:'error',build:{
  write:false,lib:{entry,name:'Ridge',formats:['iife']},
}});
const script=[result].flat()[0].output.find(o=>o.type==='chunk'&&o.isEntry).code;
const software=process.argv.includes('--software');
const args=software?['--use-gl=angle','--use-angle=swiftshader','--enable-unsafe-swiftshader',
  '--disable-gpu-compositing','--disable-vulkan','--disable-accelerated-video-decode','--disable-accelerated-video-encode']:['--enable-gpu'];
const browser=await chromium.launch({executablePath:process.env.CHROME,args});
try{
  const page=await browser.newPage();
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',e=>{if(e.type()==='error')errors.push(e.text())});
  await page.addScriptTag({content:script});
  const info=await page.evaluate(cycles=>Ridge.run(cycles),software?1:4);
  if(!software)assert.doesNotMatch(info.gpu,/swiftshader|llvmpipe|software/i,'Hardware required. Pass --software for a CPU smoke test.');
  const cave=await page.evaluate(()=>Ridge.cavern());
  const plants=await page.evaluate(()=>Ridge.pasture());
  console.log(plants);
  assert.deepEqual(errors,[]);
  assert.ok(plants.swayed>500,'Changing the wind did not move the meadow');
  assert.ok(plants.lit>500,'A passing light did not reach the meadow');
  assert.ok(plants.left>200 && plants.right>200,'The burned patch broke at the world seam');
  assert.equal(plants.wrongHeight,0,'A different elevation burned');
  assert.equal(plants.residual,0,'Expired marks left dead plants');
  assert.ok(cave.stable>.999*cave.pixels, 'Lava drifted while its clock was stopped');
  assert.ok(cave.moved>.05*cave.pixels, 'Lava did not move when its clock advanced');
  assert.equal(cave.mismatches,0,'Lava depth changed the colour of the bank');
  assert.ok(cave.lit>300, 'The gills did not illuminate the rock without their sprite');
  assert.ok(cave.facets>100, 'The colony illuminated the floor but missed the loose rock');
  assert.ok(cave.count>300, 'The dense bank did not exercise a second large GPU upload');
  console.log(cave);
  assert.equal(info.losses,0);
  assert.ok(info.mirror>0&&info.shadow>0&&info.eye>0);
  console.log(info);
}finally{
  await browser.close();
}
