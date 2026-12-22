// Run directly with Node. The native saves and art packs belong in private/.
// AUDIT_PACK selects the pack, AUDIT_OUTPUT selects the artifact directory,
// and AUDIT_FLIGHT=1 times a six-second flight. AUDIT_CAVE_PASS=1 or dolmen
// casts a single real Fireball from the lava bank or the dolmen approach.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { expect, chromium, type APIRequestContext, type Browser, type Page } from '@playwright/test';
import type { Camera, Mesh, Object3D, PerspectiveCamera, ShaderMaterial, Vector3, WebGLRenderer } from 'three';
import { decodeWorldFrame } from '../src/original-world-data.ts';
import { decodeRenderPublication } from '../src/render-publication.ts';

const root = resolve(import.meta.dirname, '../../..');
const out = resolve(process.env.AUDIT_OUTPUT ?? join(root, 'target/gfx-mode-audit-v2'));
const poses: Record<string, number[]> = {
  day_buildings: [117, 22528, 28160, 3184, 0, 0, 0],
  day_coast: [130, 22144, 21120, 1472, 0, 42, 0],
  day_land: [228, 39680, 6144, 2112, 316, 56, 3],
  night_vista: [159, 35712, 54800, 686, 495, 0, 3],
  fire_night: [216, 32642, 42374, 5602, 992, 30, -3],
  cave_arachnium: [33, 3890, 49870, 1372, 0, 0, 0],
};
type CaveExposure = { png: string; tick: string; eye: number[]; lensShift: number; time: number; light?: number[] };
type Probe = {
  renderer?: WebGLRenderer; packedDraw: boolean; lens: number[]; record: boolean; times: number[]; mirrors: number; caveStage?: string; caveFrames?: Record<string, CaveExposure>; shotPath?: number[][];
};
declare global {
  interface Window {
    gfxAudit: Probe; __THREE_DEVTOOLS__: EventTarget;
    originalMetrics?: { render_tick: string; gpu: string; playing: boolean; paused: boolean };
    originalState?: { paused: boolean; voxel?: unknown };
  }
}

async function observation(api: APIRequestContext, url: string) {
  const response = await api.get(url + '/original-api/observation');
  assert.ok(response.ok(), 'native observation ' + response.status());
  const bytes = await response.body();
  const { value, runtime_mode } = decodeRenderPublication(bytes);
  const { x, y, z, yaw, pitch, roll } = value.source_camera_pose;
  return { pose: [Number(value.tick), x, y, z, yaw, pitch, roll], fov: value.source_camera_fov,
    runtime_mode, hash: createHash('sha256').update(bytes).digest('hex') };
}

async function probe(page: Page, timing: boolean, cave: string | undefined, mode: string) {
  await page.addInitScript(({ timing, cave, mode }) => {
    let lighting: ShaderMaterial['uniforms'] | undefined;
    let repaintedWorld: Object3D | undefined;
    const audit: Probe = window.gfxAudit = { packedDraw: false, lens: [], record: false, times: [], mirrors: 0 };
    if (!timing) {
      // Prove actual drawing from the pack, including on drivers that compile both shader variants.
      const proto = WebGL2RenderingContext.prototype;
      function checkAlbedo(gl: WebGL2RenderingContext) {
        if (audit.packedDraw) return;
        const program = gl.getParameter(gl.CURRENT_PROGRAM);
        const uniform = program && gl.getUniformLocation(program, 'albedoTiles');
        if (!uniform) return;
        const active = gl.getParameter(gl.ACTIVE_TEXTURE);
        gl.activeTexture(gl.TEXTURE0 + gl.getUniform(program, uniform));
        audit.packedDraw = !!gl.getParameter(gl.TEXTURE_BINDING_2D_ARRAY);
        gl.activeTexture(active);
      }
      const indexed = proto.drawElements, plain = proto.drawArrays;
      proto.drawElements = function (...args) { checkAlbedo(this); indexed.apply(this, args); };
      proto.drawArrays = function (...args) { checkAlbedo(this); plain.apply(this, args); };
    }
    window.__THREE_DEVTOOLS__ = new EventTarget();
    window.__THREE_DEVTOOLS__.addEventListener('observe', event => {
      const renderer = (event as CustomEvent).detail as WebGLRenderer & { isWebGLRenderer?: boolean };
      if (!renderer.isWebGLRenderer) return;
      audit.renderer = renderer;
      const draw = renderer.render.bind(renderer);
      renderer.render = (scene, camera: Camera) => {
        if ((camera as PerspectiveCamera).isPerspectiveCamera) {
          const target = renderer.getRenderTarget();
          if (audit.record) {
            if (mode === 'repainted') {
              if (!repaintedWorld && scene.children.some(object => {
                const uniforms = ((object as Mesh).material as ShaderMaterial | undefined)?.uniforms;
                return uniforms?.albedoTiles && !uniforms.reflectedPass?.value;
              })) repaintedWorld = scene;
              if (scene === repaintedWorld) audit.times.push(performance.now());
            // Living World renders the main camera into a depth-textured target.
            } else if (target && !target.depthTexture) audit.mirrors++;
            else audit.times.push(performance.now());
          } else if (camera.position.y > 0) {
            const p = camera.projectionMatrix.elements;
            audit.lens = [p[0], p[5], p[8], p[9]];
          }
        }
        const target = renderer.getRenderTarget();
        const perspective = (camera as PerspectiveCamera).isPerspectiveCamera;
        if (cave && audit.caveStage && perspective && (!target || target.depthTexture || mode === 'repainted')) {
          if (!lighting) scene.traverse(object => {
            const material = (object as Mesh).material as ShaderMaterial | undefined;
            if (material?.uniforms?.activeLights && material.uniforms?.lightingTime && material.uniforms.albedoTiles &&
                !material.uniforms.reflectedPass?.value) {
              lighting = material.uniforms;
              repaintedWorld = scene;
            }
          });
        }
        const capture = cave && audit.caveStage && lighting && scene === repaintedWorld && perspective;
        // Lower only the capture's framing. The native position, aiming and
        // projectile simulation still use the playing session's camera.
        if (capture) camera.projectionMatrix.elements[9]! -= cave === 'dolmen' ? .27 : .44;
        draw(scene, camera);
        if (!capture || !lighting) return;
        const frames = audit.caveFrames ??= {};
        const stage = audit.caveStage;
        const count = lighting.activeLights!.value as number;
        const colors = lighting.spellLightColor!.value as Vector3[];
        const positions = lighting.spellLightPos!.value as Vector3[];
        const fire = positions.find((_, i) => i < count && colors[i]!.y === .30);
        function encodeWorld(): string {
          if (!target) return renderer.domElement.toDataURL('image/png').split(',')[1]!;
          // Repainted draws its terrain to an off-screen color target before
          // submitting native sprites and HUD. Capture the receiving rock there.
          const { width, height } = target;
          const bytes = new Uint8Array(width * height * 4);
          renderer.readRenderTargetPixels(target, 0, 0, width, height, bytes);
          const canvas = document.createElement('canvas');
          canvas.width = width; canvas.height = height;
          const context = canvas.getContext('2d')!;
          const image = context.createImageData(width,height);
          for (let y = 0; y < height; y++) {
            image.data.set(bytes.subarray((height-1-y)*width*4,(height-y)*width*4),y*width*4);
          }
          context.putImageData(image,0,0);
          return canvas.toDataURL('image/png').split(',')[1]!;
        }
        const exposure = (): CaveExposure => ({
          png: encodeWorld(),
          tick: window.originalMetrics?.render_tick ?? '',
          eye: camera.position.toArray(), lensShift: camera.projectionMatrix.elements[9]!, time: lighting!.lightingTime!.value, light: fire?.toArray(),
        });
        if (stage === 'quiet' && !count && !frames.quiet) frames.quiet = exposure();
        if (stage === 'flicker' && !count && !frames.flicker) frames.flicker = exposure();
        if (stage === 'fireball' && fire) {
          const path = audit.shotPath ??= [];
          if (path.length < 200 && path.at(-1)?.[0] !== fire.x) path.push(fire.toArray());
          const lead = cave === 'dolmen' ? fire.z < 745 && fire.z > 735 : fire.x < 81 && fire.x > 71;
          const pass = cave === 'dolmen' ? fire.z <= 734 && fire.z > 726 : fire.x <= 68 && fire.x > 64;
          if (!frames.approach && lead) frames.approach = exposure();
          if (!frames.pass && pass) {
            frames.pass = exposure();
            // Re-render the identical world, with its projectile art, clock and camera
            // held fixed. This measures changes on receivers caused by the live light.
            lighting.activeLights!.value = 0;
            try {
              renderer.clear(true,true,false);
              draw(scene,camera);
              frames.ablated = exposure();
            } finally {
              lighting.activeLights!.value = count;
              renderer.clear(true,true,false);
              draw(scene,camera);
            }
          }
        }
        if (stage === 'after' && !count && !frames.after) frames.after = exposure();
      };
    });
  }, { timing, cave, mode });
}

async function stageCaveCamera(api: APIRequestContext, url: string, dolmen: boolean) {
  async function post(endpoint: string, data: object) {
    const { next_sequence: sequence } = await (await api.get(url + '/original-api/status')).json();
    const response = await api.post(url + '/original-api/' + endpoint, { headers: { Origin: url }, data: { sequence, ...data } });
    assert.ok(response.ok(), await response.text());
  }
  const command = { longitudinal: 'coast', lateral: 'neutral', roll_axis: -64, pitch_axis: 0,
    cast_selected: false, cast_left: false, cast_right: false };
  await post('control', { action: 'timescale', scale: .4 });
  await post('control', { action: 'resume' });
  await post('control', { action: 'debug_command', request: { operation: 'execute',
    line: dolmen ? 'tp 4128 48128 720' : 'tp 6016 48000 580' } });
  for (let i = 0; !dolmen && i < 65; i++) {
    const { pose } = await observation(api, url);
    if (pose[4]! < 1765 && pose[4]! > 1550) break;
    await post('input', { command });
    await new Promise(done => setTimeout(done, 85));
  }
  await post('input', { command: { ...command, roll_axis: 0 } });
  await expect.poll(async () => Math.abs((await observation(api, url)).pose[6]!), { timeout: 3000 }).toBeLessThan(5);
  await new Promise(done => setTimeout(done, 430));
  await post('control', { action: 'pause' });
  await post('control', { action: 'timescale', scale: .1 });
}

async function cavePass(page: Page, url: string, dolmenPass: boolean) {
  const request = page.request;
  const resume = page.getByRole('button', { name: 'Resume', exact: true });
  if (await resume.isVisible()) await resume.click();
  await page.waitForFunction(() => window.originalMetrics?.playing && !window.originalMetrics.paused);
  await page.evaluate(() => { window.gfxAudit.caveStage = 'quiet'; });
  await page.waitForFunction(() => !!window.gfxAudit.caveFrames?.quiet);
  await page.waitForTimeout(250);
  await page.evaluate(() => { window.gfxAudit.caveStage = 'flicker'; });
  await page.waitForFunction(() => !!window.gfxAudit.caveFrames?.flicker);
  await page.evaluate(() => { window.gfxAudit.caveStage = 'fireball'; });
  await page.mouse.click(640, 360, { delay: 60 });
  try {
    await page.waitForFunction(() => !!window.gfxAudit.caveFrames?.ablated, undefined, { timeout: 11000 });
  } catch (error) {
    const probe = await page.evaluate(() => ({ quiet: window.gfxAudit.caveFrames?.quiet, path: window.gfxAudit.shotPath }));
    if (probe.quiet) {
      await writeFile(join(out,'arachnium-camera-check.png'),Buffer.from(probe.quiet.png,'base64'));
      const { png, ...metadata } = probe.quiet;
      console.error({ metadata, path: probe.path });
    }
    throw error;
  }
  await page.evaluate(() => { window.gfxAudit.caveStage = 'after'; });
  await page.waitForFunction(() => !!window.gfxAudit.caveFrames?.after);
  await page.keyboard.press('KeyP');
  await page.waitForFunction(() => window.originalState?.paused);
  const frames = (await page.evaluate(() => window.gfxAudit.caveFrames))!;
  const travelAxis = dolmenPass ? 2 : 0;
  assert.ok(frames.approach?.light && frames.pass?.light &&
    frames.pass.light[travelAxis]! < frames.approach.light[travelAxis]!);
  assert.deepEqual(frames.pass.eye, frames.ablated?.eye);
  assert.equal(frames.pass.time, frames.ablated?.time);
  assert.deepEqual(frames.quiet?.eye, frames.flicker?.eye);
  for (const [stage, frame] of Object.entries(frames)) {
    const name = stage === 'pass' ? 'fireball-pass' : stage;
    const png = Buffer.from(frame.png,'base64');
    await writeFile(join(out,(dolmenPass ? 'arachnium-dolmen-' : 'arachnium-')+name+'.png'), png);
    frame.png = createHash('sha256').update(png).digest('hex');
  }
  const { sprites } = decodeWorldFrame(await (await request.get(url + '/original-api/world-frame')).body());
  const dolmen = sprites.find(row => row.baseTmap === 79 && Math.abs(row.x / 64 - 54) < .1);
  return { frames, dolmen };
}

async function runScene(browser: Browser, scene: string, url: string) {
  const api = await browser.newContext({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 });
  try {
    await expect.poll(async () => {
      const response = await api.request.get(url + '/original-api/status');
      const status = await response.json();
      if (status.error) throw new Error(status.error);
      return status.ready;
    }, { timeout: 30000 }).toBe(true);
    const snapshot = await observation(api.request, url);
    assert.deepEqual(snapshot.pose, poses[scene]);
    assert.equal(snapshot.fov, 128);
    assert.equal(snapshot.runtime_mode, 'paused');
    const timing = process.env.AUDIT_FLIGHT === '1';
    const caveMode = process.env.AUDIT_CAVE_PASS;
    const captureCave = scene === 'cave_arachnium' && (caveMode === '1' || caveMode === 'dolmen') ? caveMode : undefined;
    const modes = captureCave ? [process.env.AUDIT_MODES === 'repainted' ? 'repainted' : 'tribute'] : process.env.AUDIT_MODES?.split(',') ??
      (timing ? ['tribute'] : ['classic', 'repainted', 'tribute', ...(scene === 'cave_arachnium' ? ['voxel'] : [])]);
    const records = [];
    let repaintedLens: number[] | undefined;
    for (const mode of modes) {
      const status = await (await api.request.get(url + '/original-api/status')).json();
      const control = await api.request.post(url + '/original-api/control', { headers: { Origin: url },
        data: { sequence: status.next_sequence, action: 'visual_preset', preset: mode } });
      assert.ok(control.ok(), await control.text());
      if (captureCave) await stageCaveCamera(api.request, url, captureCave === 'dolmen');
      const page = await api.newPage();
      const errors: string[] = [], banks = new Set<string>();
      try {
        let screenshotHash: string | undefined;
        page.on('pageerror', e => errors.push(e.message));
        page.on('console', m => {
          if (m.type() === 'error' || /GL_INVALID|WebGL:.*error|could not load|using fallback/i.test(m.text())) errors.push(m.text());
        });
        page.on('response', r => {
          const bank = /visual-pack\/terrain\/([^/]+)\/albedo.png/.exec(r.url());
          if (bank && r.ok()) banks.add(bank[1]!);
        });
        await probe(page, timing, captureCave, mode);
        if (!timing && !captureCave) await page.routeWebSocket(/\/original-api\/stream$/, socket => socket.close());
        if (!timing && !captureCave) await page.route(/\/original-api\/(control|input)(\?|$)/, route => route.fulfill({ json: status }));
        await page.goto(url + '/original.html?automation=1&visual=' + mode);
        await page.locator('#play').click({ timeout: 60000 });
        if (captureCave) {
          records.push(await cavePass(page, url, captureCave === 'dolmen'));
        } else if (timing) {
          const resume = page.getByRole('button', { name: 'Resume', exact: true });
          if (await resume.isVisible()) await resume.click();
          await page.waitForFunction(() => window.originalMetrics?.playing && !window.originalMetrics.paused);
          await page.waitForTimeout(2500);
          const start = await observation(api.request, url);
          await page.keyboard.down('ArrowUp');
          await page.evaluate(() => { window.gfxAudit.record = true; });
          await page.waitForTimeout(6000);
          await page.evaluate(() => { window.gfxAudit.record = false; });
          await page.keyboard.up('ArrowUp');
          const end = await observation(api.request, url);
          assert.ok(end.pose[0]! > start.pose[0]!);
          assert.notDeepEqual(start.pose.slice(1, 4), end.pose.slice(1, 4), 'carpet moved during flight');
          records.push({ start, end });
        } else {
          await page.waitForFunction(tick => window.originalMetrics?.render_tick === String(tick) && window.originalState?.paused, snapshot.pose[0]);
          if (mode !== 'classic') await page.waitForFunction(() => window.gfxAudit.lens.length === 4 && window.gfxAudit.packedDraw);
          if (mode === 'voxel') await page.waitForFunction(() => !!window.originalState?.voxel);
          const suffix = mode === 'tribute' ? 'living-world' : mode === 'voxel' ? 'living-world-voxel' : mode;
          const png = await page.screenshot({ path: join(out, scene + '-' + suffix + '.png'),
            style: '#curtain,#menu,#hint,#look-hint,#touch,#fps{visibility:hidden!important}' });
          screenshotHash = createHash('sha256').update(png).digest('hex');
          assert.deepEqual(await observation(api.request, url), snapshot);
        }
        const evidence = await page.evaluate(() => {
          const { renderer, times, mirrors, lens, packedDraw } = window.gfxAudit;
          const gl = renderer?.getContext();
          return { gpu: window.originalMetrics?.gpu, glError: gl?.getError(), size: gl && [gl.drawingBufferWidth, gl.drawingBufferHeight],
            lens, times, mirrors, packedDraw };
        });
        assert.deepEqual(errors, []);
        assert.equal(evidence.glError, 0);
        if (mode !== 'classic') {
          const bank = scene === 'night_vista' ? 'BL32N0-0' : scene === 'fire_night' ? 'BL32F0-0' :
            scene === 'cave_arachnium' ? 'BL32C0-0' : 'BLOCK32';
          assert.deepEqual([...banks], [bank]);
          if (!timing && mode === 'repainted') repaintedLens = evidence.lens;
          if (!timing && mode === 'tribute' && repaintedLens) assert.deepEqual(evidence.lens, repaintedLens);
        }
        if (timing) assert.ok(evidence.times.length > 30, 'main world timing samples');
        records.push({ mode, screenshotHash, ...evidence, banks: [...banks], errors });
      } catch (error) {
        console.error({ mode, errors, state: await page.evaluate(() => window.originalMetrics) });
        throw error;
      } finally { await page.close(); }
    }
    const name = scene + (captureCave ? (captureCave === 'dolmen' ? '-dolmen-pass' : '-spell-pass') : timing ? '-flight' : '-frames') + '.json';
    await writeFile(join(out, name), JSON.stringify({ scene, snapshot, records }, null, 2));
    console.log(name);
  } finally { await api.close(); }
}

const scenes = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(poses);
for (const scene of scenes) assert.ok(Object.hasOwn(poses, scene), 'unknown audit scene');
await mkdir(out, { recursive: true });
const scratch = await mkdtemp(join(tmpdir(), 'carpet-gfx-'));
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, headless: true,
  args: ['--use-gl=angle', '--use-angle=gl', '--disable-dev-shm-usage'] });
try {
  for (const scene of scenes) {
    const bridge = spawn('python3', ['clients/browser/original_bridge.py', '--host', '127.0.0.1', '--port', '0',
      '--renderer', 'geometry', '--library', 'target/release/libsim_capi.so', '--web-root', 'clients/browser/dist',
      '--pack', process.env.AUDIT_PACK ?? 'private/experiments/mc2-4bank-repainted.carpetpack', '--replay', 'private/gfx-v2-poses/' + scene + '.json',
      '--profile', join(scratch, 'profile'), '--save', join(scratch, 'session.json')],
    { cwd: root, env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' }, stdio: ['ignore', 'pipe', 'inherit'] });
    const done = once(bridge, 'exit');
    const lines = createInterface({ input: bridge.stdout });
    try {
      let url: string | undefined;
      for await (const line of lines) {
        url = /^Original native bridge: (http:\/\/127\.0\.0\.1:\d+)$/.exec(line)?.[1];
        if (url) break;
      }
      assert.ok(url, 'bridge exited before announcing its loopback port');
      await runScene(browser, scene, url);
    } finally { lines.close(); bridge.kill('SIGINT'); await done; }
  }
} finally { await browser.close(); await rm(scratch, { recursive: true, force: true }); }
