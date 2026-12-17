import { ArenaWasm } from './arena-wasm';
import { completion, routes, route } from './gates';
import './gates-menu.css';

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const query = new URLSearchParams(location.search);
const incoming = query.get('room')?.toUpperCase();
const network = Boolean(incoming || query.get('friends') === '1');
const form = $<HTMLFormElement>('modes');
const pilot = $<HTMLInputElement>('pilot');
const status = $('status');
let island = Number(query.get('island')) || 1;
if (!routes[island - 1]) island = 1;
let revision = 0;
let socket: WebSocket | undefined;
let mode = 'solo';
type Player = { name: string; ready: boolean; host: boolean; slot: number };
type Info = { code: string; map: string; mode: string; game: string };
const nav = $('routes');
const done = completion();
$('history').textContent = `${routes.filter((_, i) => done & (1 << i)).length} of 5 islands cleared`;
if (network) {
  $('home').setAttribute('href', 'gates.html?friends=1');
  for (const node of document.querySelectorAll<HTMLElement>('.network')) node.hidden = false;
  form.querySelector<HTMLInputElement>('[value="coop"]')!.checked = true;
} else {
  form.querySelector('fieldset')!.hidden = true;
  const relay = document.body.dataset.relay;
  if (relay) {
    $('friends').hidden = false;
    $('friends').setAttribute('href', relay);
  }
}
const buttons = routes.map((r, i) => {
  const b = document.createElement('button'),
    label = document.createElement('small');
  label.textContent = `0${i + 1}   ${done & (1 << i) ? '✓' : '✦'}`;
  b.append(label, r.name);
  nav.append(b);
  b.onclick = () => select(i + 1);
  return b;
});

function select(id: number) {
  island = id;
  const r = route(id);
  $('title').textContent = r.name;
  $('location').textContent = `0${id} / ${r.land}`;
  buttons.forEach((b, i) => b.setAttribute('aria-current', String(i + 1 === id)));
  if (document.body.dataset.relay) {
    const link = new URL(document.body.dataset.relay, location.href);
    link.searchParams.set('island', String(id));
    $('friends').setAttribute('href', link.href);
  }
  renderMode();
  void chart(id, ++revision).catch(() => {
    status.textContent = 'Island chart unavailable. Check your connection and reload.';
  });
}
function renderMode() {
  mode = String(new FormData(form).get('mode'));
  $('name-row').hidden = mode === 'solo';
  pilot.required = mode !== 'solo';
  $('note').textContent =
    mode === 'pvp'
      ? 'Last pilot standing wins. Fortify your terrace, gather mana and hunt your rivals before time runs out.'
      : route(island).note;
  $('legend').textContent =
    mode === 'pvp' ? '◆   Rival launch terraces' : '◆   Launch terrace   ·   ◇   First gate';
  $('play').textContent = incoming ? 'Join room' : mode === 'solo' ? 'Take flight' : 'Create room';
}

// The preview is an illuminated relief of the actual simulation heightfield.
async function chart(id: number, generation: number) {
  const r = route(id);
  const arena = await ArenaWasm.load(
    {
      seed: BigInt(id),
      coop: mode !== 'pvp',
      humans: mode === 'pvp' ? 4 : 1,
      wingmen: 0,
      rivals: mode === 'pvp' ? 0 : 1,
      biome: r.biome,
      tier: 0,
      voyage: id,
    },
    './sim_arena_wasm.wasm',
  );
  try {
    if (generation !== revision) return;
    const canvas = $<HTMLCanvasElement>('atlas');
    const ctx = canvas.getContext('2d')!;
    const { heights, hazards } = arena.terrain();
    const image = ctx.createImageData(256, 256);
    const at = (x: number, y: number) => heights[(x & 255) + 256 * (y & 255)]!;
    for (let i = 0; i < 65536; i++) {
      const x = i % 256,
        y = i >> 8,
        h = at(x, y),
        wet = hazards[i];
      const shade = 1 + (at(x + 1, y + 1) - at(x - 1, y - 1)) * 0.115;
      const grain = (((Math.imul(i, 0x45d9f3b) >>> 22) % 32) - 16) * 0.6;
      const depth = wet ? 0.64 + 0.26 * Math.sin((x + y) * 0.25) * Math.sin(y * 0.5) + 0.28 : 1;
      const a = wet ? r.sea : r.earth,
        b = wet ? r.sea : r.stone,
        t = Math.max(0, Math.min(1, (h - 5) / 13));
      for (let k = 0; k < 3; k++) {
        const shift = 16 - k * 8;
        image.data[4 * i + k] =
          (((a >> shift) & 255) * (1 - t) + ((b >> shift) & 255) * t) * Math.max(0.32, shade) * depth +
          grain;
      }
      image.data[4 * i + 3] = 255;
    }
    const off = document.createElement('canvas');
    off.width = off.height = 256;
    off.getContext('2d')!.putImageData(image, 0, 0);
    ctx.drawImage(off, 0, 0, 768, 768);
    const fog = ctx.createRadialGradient(384, 384, 105, 384, 384, 390);
    fog.addColorStop(0, '#10232c00');
    fog.addColorStop(1, '#071e2ce3');
    ctx.fillStyle = fog;
    ctx.fillRect(0, 0, 768, 768);
    ctx.save();
    ctx.translate(384, 384);
    ctx.strokeStyle = '#fce6b573';
    for (let i = 0; i < 120; i++) {
      ctx.beginPath();
      ctx.moveTo(0, 380);
      ctx.lineTo(0, i % 10 === 0 ? 354 : 373);
      ctx.stroke();
      ctx.rotate(Math.PI / 60);
    }
    ctx.restore();
    const state = arena.snapshot(0);
    const markers = mode === 'pvp' ? state.wizards : [state.wizards[0]!, state.voyage!];
    ctx.save();
    ctx.strokeStyle = '#ffdf98';
    ctx.lineWidth = 3;
    ctx.shadowColor = '#140b0c';
    ctx.shadowBlur = 9;
    if (mode !== 'pvp') {
      ctx.setLineDash([7, 7]);
      ctx.beginPath();
      ctx.moveTo(3 * markers[0]!.x, 3 * markers[0]!.y);
      ctx.lineTo(3 * markers[1]!.x, 3 * markers[1]!.y);
      ctx.stroke();
      ctx.setLineDash([]);
    }
    markers.forEach((p, i) => {
      ctx.save();
      ctx.translate(p.x * 3, p.y * 3);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = i === 0 ? '#fff1ba' : '#112330';
      ctx.fillRect(-10, -10, 20, 20);
      ctx.strokeRect(-10, -10, 20, 20);
      ctx.restore();
    });
    ctx.restore();
  } finally {
    arena.destroy();
  }
}

function launch(code?: string, count = 1, seat = 0) {
  const url = new URL('arena.html', location.href);
  url.search = new URLSearchParams({
    voyage: String(island),
    mode,
    players: String(count),
    slot: String(seat),
    ...(code ? { room: code } : { solo: '1' }),
  }).toString();
  location.assign(url.href);
}
function syncRoom(room: Info) {
  if (room.game !== 'Five Gates' || !['coop', 'pvp'].includes(room.mode) || !/^[1-5]$/.test(room.map))
    throw new Error('This link belongs to another game.');
  form.querySelector<HTMLInputElement>(`[value="${room.mode}"]`)!.checked = true;
  form.querySelector('fieldset')!.hidden = true;
  nav.hidden = true;
  nav.style.display = 'none';
  select(Number(room.map));
}

async function connect() {
  if (mode === 'solo') {
    launch();
    return;
  }
  const name = pilot.value.trim();
  if (!name) throw new Error('Enter a pilot name.');
  const res = await fetch(
    incoming ? '/api/rooms/' + incoming : '/api/rooms',
    incoming
      ? {}
      : {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            name: route(island).name,
            host: name,
            game: 'Five Gates',
            mode,
            map: String(island),
            public: false,
            max_players: 4,
          }),
        },
  );
  if (!res.ok) throw new Error('Room unavailable. Check the invite or create another room.');
  const record = await res.json(),
    code = incoming ?? record.code;
  if (!/^[2-9A-HJ-NP-Z]{4}$/.test(code)) throw new Error('Invalid room code.');
  const invite = new URL('gates.html', location.href);
  invite.searchParams.set('room', code);
  const url = new URL('/ws/room/' + code, location.href);
  url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = (socket = new WebSocket(url));
  const send = (data: object) => ws.send(JSON.stringify(data));
  let slot = -1,
    flying = false;
  ws.onopen = () => send({ type: 'join', name });
  ws.onmessage = (event) => {
    const data = JSON.parse(event.data);
    if (data.type === 'error') {
      status.textContent = data.error ?? data.message ?? 'Could not join this room.';
      ws.close();
      return;
    }
    if (data.type === 'state') {
      if (slot < 0) {
        try {
          syncRoom(data.room);
        } catch {
          ws.close();
          return;
        }
        form.hidden = true;
        $('party').hidden = false;
        history.replaceState(null, '', invite.href);
      }
      slot = data.your_slot;
      const seats: Player[] = data.roster;
      const me = seats.find((p) => p.slot === slot)!;
      $('seats').textContent =
        `Room ${code} · ${mode === 'pvp' ? 'PvP' : 'Co-op'} · ${seats.length}/4 pilots`;
      $('roster').replaceChildren(
        ...seats.map((p) => {
          const li = document.createElement('li');
          li.textContent = `${p.name}${p.host ? ' · Host' : ''} · ${p.ready ? 'Ready' : 'Waiting'}`;
          return li;
        }),
      );
      $('ready').textContent = me.ready ? 'Unready' : 'Ready up';
      $('ready').onclick = () => send({ type: 'ready', ready: !me.ready });
      $('launch').hidden = !me.host;
      $<HTMLButtonElement>('launch').disabled = seats.length < 2 || seats.some((p) => !p.ready);
      $('launch').onclick = () => send({ type: 'launch' });
    } else if (data.type === 'launched') {
      const seats: Player[] = data.roster;
      const seat = seats.sort((a, b) => a.slot - b.slot).findIndex((p) => p.slot === slot);
      if (seat < 0) return;
      flying = true;
      launch(code, seats.length, seat);
    }
  };
  ws.onclose = () => {
    if (!flying) {
      status.textContent ||= 'Room closed. Reopen the invitation to reconnect.';
      $<HTMLButtonElement>('play').disabled = false;
    }
  };
  $('copy').onclick = async () => {
    try {
      await navigator.clipboard.writeText(invite.href);
      status.textContent = 'Invite copied.';
    } catch {
      // Insecure LAN origins lack the asynchronous Clipboard API.
      const link = document.createElement('input');
      link.readOnly = true;
      link.value = invite.href;
      link.setAttribute('aria-label', 'Room invitation');
      status.replaceChildren('Copy this link to invite friends ', link);
      link.select();
      if (document.execCommand?.('copy')) status.textContent = 'Invite copied.';
    }
  };
}
form.onchange = (event) => {
  if ((event.target as HTMLInputElement).name === 'mode') select(island);
};
form.onsubmit = (e) => {
  e.preventDefault();
  status.textContent = '';
  $<HTMLButtonElement>('play').disabled = true;
  void connect().catch((e: Error) => {
    status.textContent = e.message;
    $<HTMLButtonElement>('play').disabled = false;
  });
};
if (incoming) {
  form.hidden = true;
  nav.style.display = 'none';
  if (/^[2-9A-HJ-NP-Z]{4}$/.test(incoming)) {
    void fetch('/api/rooms/' + incoming)
      .then(async (res) => {
        const data = await res.json();
        if (!res.ok || data.state !== 'lobby') throw new Error('Room closed or already in flight.');
        syncRoom(data);
        form.hidden = false;
        pilot.focus();
      })
      .catch((e) => (status.textContent = e.message));
  } else status.textContent = 'Invalid invite code.';
} else select(island);
window.addEventListener('pagehide', () => socket?.close());
