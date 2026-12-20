import { QuakeConsole } from './src/quake-console';
import { GamepadPoller, gamepadMenu } from './src/gamepad';
import './src/authored-console.css';

const screen = document.querySelector('#screen');
const context = screen.getContext('2d');
const status = document.querySelector('#status');
const controls = document.querySelector('#controls');
let state, token, busy = false, lastStep = 0, controlsKey = '', castPending = false;
const keys = new Set();
const queuedActions = [];
const pageLifetime = new AbortController();

const gamepad = new GamepadPoller();
let timescale = 1, lastLife, recoveryPending = false, stopPending = false;
let spellRows = [], spellIndex = 0;
let missionList = [], spellCommand = null;
const spellPicker = Object.assign(document.createElement('section'), {id: 'authored-spells', hidden: true});
const consolePanel = new QuakeConsole({
  getMissions: () => missionList.map((level_id, index) => ({level_id, index: index + 1, label: level_id.split('.').at(-1)})),
  warpToLevel: level_id => schedule(() => action({action: 'debug_warp', level_id})),
  command: request => schedule(async () => {
    await action({action: 'console', request});
    return state.console;
  }),
  setTimescale: scale => { timescale = scale; },
  boot: async () => {
    const value = new URLSearchParams(location.search).get('launcher');
    const origin = new URL(value || location.origin, location.href);
    if (!value) {
      const response = await request('/launcher/start', {method:'POST', headers:{'X-Game-Token':token}});
      origin.port = String((await response.json()).port);
    }
    if (origin.hostname === location.hostname && origin.protocol === location.protocol) location.href = origin.origin;
  },
  onToggle: () => { keys.clear(); castPending = recoveryPending = stopPending = false; },
});
document.body.append(spellPicker);

function schedule(fn) {
  return new Promise((resolve, reject) => invoke(async () => {
    try { resolve(await fn()); } catch (error) { reject(error); }
  }));
}

function showSpells() {
  spellPicker.replaceChildren();
  for (const [index, row] of spellRows.entries()) {
    const label = document.createElement('p');
    label.textContent = `${index === spellIndex ? '› ' : ''}${row.display_name} · ${row.hand}`;
    spellPicker.append(label);
  }
}

function pollGamepad() {
  gamepad.poll();
  if (gamepad.consolePressed) { consolePanel.toggle(); return; }
  if (consolePanel.isOpen()) {
    if (gamepad.pressed('b')) consolePanel.toggle(false);
    else gamepadMenu(gamepad, document.getElementById('quake-console'));
    return;
  }
  if (state?.identity.mode !== 'playing') {
    gamepadMenu(gamepad, controls);
    if (state?.identity.mode === 'paused' && (gamepad.pressed('b') || gamepad.pressed('start'))) invoke(() => action({action:'resume'}));
    return;
  }
  if (gamepad.pressed('start')) { invoke(() => action({action:'pause'})); return; }
  if (gamepad.pressed('x')) {
    spellPicker.hidden = false;
    void request('/api/spells').then(response => response.json()).then(({spells}) => {
      spellRows = spells.filter(row => row.acquired);
      spellIndex = Math.max(0, spellRows.findIndex(row => row.selected));
      showSpells();
    }).catch(error => { status.textContent = error.message; });
  }
  if (gamepad.released('x') || (gamepad.pressed('b') && !spellPicker.hidden)) {
    spellPicker.hidden = true;
    return;
  }
  if (!spellPicker.hidden) {
    const direction = gamepad.direction(true);
    if (direction && spellRows.length) {
      spellIndex = (spellIndex + spellRows.length + (direction === 'left' || direction === 'up' ? -1 : 1)) % spellRows.length;
      showSpells();
    }
    const row = spellRows[spellIndex];
    if (row) {
      for (const [trigger, hand] of [['lt', 'left'], ['rt', 'right']]) {
        if (gamepad.pressed(trigger)) spellCommand = {assign_spell: {spell_id: row.id, tier: row.tier, hand}};
      }
      if (gamepad.pressed('y')) spellCommand = {mark_spell: {
        spell_id: row.id, hand: row.marked_hand === 'none' ? 'left' : 'none',
      }};
    }
    return;
  }
  recoveryPending ||= gamepad.pressed('a');
  stopPending ||= gamepad.pressed('b') || gamepad.pressed('l3');
  for (const [bumper, hand] of [['lb', 'left'], ['rb', 'right']])
    if (gamepad.pressed(bumper)) spellCommand = {cycle_marked_spell: {hand, direction:'next'}};
  if (gamepad.pressed('lt') || gamepad.pressed('rt')) gamepad.rumble(.18, 0, 40);
}

async function request(path, options) {
  const response = await fetch(path, {cache: 'no-store', signal: AbortSignal.timeout(15000), ...options});
  if (!response.ok) throw new Error((await response.json()).error || `HTTP ${response.status}`);
  return response;
}
async function action(value) {
  const response = await request('/api/action', {method:'POST', headers:{'Content-Type':'application/json', 'X-Game-Token':token}, body:JSON.stringify(value)});
  const previousLevel = state?.identity.active_runtime_flow?.bound_level_id;
  state = await response.json();
  const level = state.identity.active_runtime_flow?.bound_level_id;
  if (level && previousLevel && level !== previousLevel) gamepad.rumble(.18, .08, 200);
  for (const wav of state.audio_clips || []) new Audio(`data:audio/wav;base64,${wav}`).play().catch(() => {});
  renderControls();
}
function button(label, fn) {
  const element = document.createElement('button'); element.textContent = label;
  element.onclick = () => invoke(fn); controls.append(element);
}
function invoke(fn) { queuedActions.push(fn); void runActions(); }
async function runActions() {
  if (busy || !queuedActions.length) return;
  busy = true;
  try { await queuedActions.shift()(); } catch (error) { status.textContent = error.message; }
  finally { busy = false; void runActions(); }
}
function renderControls() {
  const identity = state.identity, mode = identity.mode;
  const nextKey = JSON.stringify([mode, identity.campaign_menu, state.has_save]);
  if (nextKey === controlsKey) return;
  controlsKey = nextKey;
  document.title = state.title; document.querySelector('#title').textContent = state.title;
  controls.replaceChildren();
  if (mode === 'title') button('New game', () => action({action:'new_game'}));
  if (mode === 'campaign') {
    const menu = identity.campaign_menu;
    if (menu.available_levels?.length) missionList = menu.available_levels;
    if (menu.phase === 'results') {
      status.textContent = `Completed ${menu.completed_level_id}`;
      button('Continue', () => action({action:'start'}));
    } else {
      status.textContent = 'Choose a mission';
      for (const level of menu.available_levels) button(level, () => action({action:'start', level_id:level}));
    }
  }
  if (mode === 'playing') button('Pause', () => action({action:'pause'}));
  if (mode === 'paused') button('Resume', () => action({action:'resume'}));
  if (mode === 'playing' || mode === 'paused' || mode === 'campaign') button('Save', () => action({action:'save'}));
  if (state.has_save) button('Load', () => action({action:'load'}));
  if (mode === 'playing' || mode === 'paused') button('Leave mission', () => action({action:'title'}));
}
function observation(buffer) {
  const view = new DataView(buffer), bytes = new Uint8Array(buffer);
  if (bytes.length < 64 || String.fromCharCode(...bytes.slice(0,4)) !== 'MCPO' || view.getUint32(4,true) !== 5 || view.getUint32(8,true) !== bytes.length) throw Error('Invalid render publication');
  let pos = 29;
  function string() { const length=view.getUint32(pos,true); pos+=4; if (length > bytes.length-pos) throw Error('Invalid render string'); pos+=length; }
  string(); string(); string();
  pos += 8 + 8 + 8;
  const tick=view.getBigUint64(pos,true); pos += 8 + 8;
  const publicationTick=view.getBigUint64(pos,true); pos += 8 + 8 + 14 + 6;
  if (tick !== publicationTick || tick !== BigInt(state.identity.session.tick)) throw Error('Stale render publication');
  const life=view.getInt32(pos,true), maxLife=view.getInt32(pos+4,true), mana=view.getInt32(pos+8,true), maxMana=view.getInt32(pos+12,true);
  return `Turn ${tick} · Life ${life}/${maxLife} · Mana ${mana}/${maxMana}`;
}
async function draw() {
  const publication = await (await request('/api/observation')).arrayBuffer();
  const text = observation(publication);
  const frame = new Uint8Array(await (await request('/api/frame')).arrayBuffer());
  const presentation = await (await request('/api/hud')).json();
  if (frame.length !== 64768) throw Error('Invalid indexed frame');
  const image = context.createImageData(320, 200);
  for (let i=0; i<64000; i++) { const color=64000+frame[i]*3, pixel=i*4; image.data[pixel]=frame[color]; image.data[pixel+1]=frame[color+1]; image.data[pixel+2]=frame[color+2]; image.data[pixel+3]=255; }
  context.putImageData(image,0,0);
  const icon = presentation.spell_icon;
  const art = icon?.image;
  if (icon?.spell?.selected && art && Number.isInteger(art.width) && Number.isInteger(art.height) &&
      art.width > 0 && art.height > 0 && art.width <= 64 && art.height <= 64 &&
      Array.isArray(art.indices) && art.indices.length >= art.width * art.height && Array.isArray(art.palette_rgba8)) {
    const canvas = document.createElement('canvas'); canvas.width=art.width; canvas.height=art.height;
    const surface=canvas.getContext('2d'), bitmap=surface.createImageData(art.width,art.height);
    for (let i=0; i<art.width*art.height; i++) { const source=art.indices[i]*4; bitmap.data.set(art.palette_rgba8.slice(source,source+4),i*4); }
    surface.putImageData(bitmap,0,0);
    const scale=24/Math.max(art.width,art.height), width=Math.max(1,Math.floor(art.width*scale)), height=Math.max(1,Math.floor(art.height*scale));
    context.fillStyle='rgba(0,0,0,.75)'; context.fillRect(314-width,2,width+4,height+4);
    context.imageSmoothingEnabled=false; context.drawImage(canvas,316-width,4,width,height);
  }
  const hud = presentation.hud, font = presentation.font, vitals = presentation.vitals;
  if (hud && vitals) {
    if (lastLife !== undefined && vitals.life < lastLife) gamepad.rumble(.12, .62, 160);
    lastLife = vitals.life;
    const lines = [`${hud.health_label || 'Life'} ${vitals.life}/${vitals.max_life}`, `${hud.mana_label || 'Mana'} ${vitals.mana}/${vitals.max_mana}`];
    if (presentation.objective_text) lines.push(presentation.objective_text);
    context.fillStyle = 'rgba(0,0,0,.75)'; context.fillRect(0, 200-lines.length*12, 320, lines.length*12);
    if (font && hud.font_glyphs && hud.glyph_width && hud.glyph_height) {
      const atlas = document.createElement('canvas'); atlas.width=font.width; atlas.height=font.height;
      const atlasContext=atlas.getContext('2d'), bitmap=atlasContext.createImageData(font.width,font.height);
      for (let i=0; i<font.width*font.height; i++) { const source=font.indices[i]*4, dest=i*4; bitmap.data.set(font.palette_rgba8.slice(source,source+4),dest); }
      atlasContext.putImageData(bitmap,0,0); context.imageSmoothingEnabled=false;
      lines.forEach((line,row) => { let x=4; const y=200-lines.length*12+row*12+1;
        for (const char of line.toUpperCase()) { const slot=hud.font_glyphs.indexOf(char);
          if (slot>=0) context.drawImage(atlas,slot*hud.glyph_width,0,hud.glyph_width,hud.glyph_height,x,y,hud.glyph_width*2,hud.glyph_height*2);
          else { context.fillStyle='white'; context.font='10px monospace'; context.fillText(char,x,y+9); }
          x+=hud.glyph_width*2;
        }
      });
    } else { context.fillStyle='white'; context.font='10px monospace'; lines.forEach((line,row)=>context.fillText(line,4,200-lines.length*12+row*12+10)); }
    status.textContent = `${text}${presentation.objective_text ? ' · '+presentation.objective_text : ''}`;
  } else status.textContent=text;
}
window.addEventListener('keydown', event => { keys.add(event.code); if (event.code === 'Space' && !event.repeat && state?.identity.mode === 'playing') castPending=true; if (['Space','Escape'].includes(event.code)) event.preventDefault(); if (event.code === 'Escape' && !event.repeat && state && ['playing','paused'].includes(state.identity.mode)) { castPending=false; invoke(() => action({action:state.identity.mode === 'playing'?'pause':'resume'})); } }, {signal:pageLifetime.signal}); // ubs:ignore — pagehide aborts these document-lifetime listeners.
window.addEventListener('keyup', event => keys.delete(event.code), {signal:pageLifetime.signal}); // ubs:ignore — pagehide aborts this document-lifetime listener.
window.addEventListener('blur', () => { keys.clear(); castPending=false; }, {signal:pageLifetime.signal}); // ubs:ignore — pagehide aborts this document-lifetime listener.
window.addEventListener('pagehide', () => pageLifetime.abort(), {once:true}); // ubs:ignore — this one-shot listener removes itself on pagehide.
async function loop(now) {
  pollGamepad();
  if (!consolePanel.isOpen() && state?.identity.mode === 'playing' && !busy && !queuedActions.length && now-lastStep >= 1000/(30*timescale)) {
    busy=true; lastStep=now;
    try {
      const cast=keys.has('Space') || castPending; castPending=false;
      const steering = spellPicker.hidden;
      const [strafe, throttle] = steering ? gamepad.left : [0, 0];
      const [roll, pitch] = steering ? gamepad.right : [0, 0];
      const command = {
        longitudinal: throttle < 0 || keys.has('KeyW') ? 'accelerate' : throttle > 0 || keys.has('KeyS') ? 'decelerate' : 'coast',
        lateral: strafe < 0 ? 'negative' : strafe > 0 ? 'positive' : 'neutral',
        roll_axis: roll !== 0 ? Math.round(roll * 64) : keys.has('KeyA') ? -32 : keys.has('KeyD') ? 32 : 0,
        pitch_axis: Math.round(-pitch * 64), cast_selected:false,
        cast_left: steering && (cast || gamepad.held('lt')), cast_right: steering && gamepad.held('rt'),
        ...(spellCommand || {recover_player:recoveryPending, full_stop:stopPending}),
      };
      spellCommand = null; recoveryPending = stopPending = false;
      await action({action:'step', command});
      if (state.identity.mode === 'playing') await draw();
    } catch (error) { status.textContent=error.message; }
    finally { busy=false; void runActions(); }
  }
  requestAnimationFrame(loop);
}
try { state=await (await request('/api/state')).json(); token=state.token; renderControls(); requestAnimationFrame(loop); } catch (error) { status.textContent=error.message; }
