import type { ArenaSnapshot } from './arena-wasm';
import { route, complete, routes } from './gates';

let sound: AudioContext | undefined;
function chime(frequency: number, duration: number, volume: number, end: number) {
  if (!sound || sound.state !== 'running') return;
  const osc = sound.createOscillator(),
    env = sound.createGain(),
    now = sound.currentTime;
  osc.frequency.value = frequency;
  osc.frequency.exponentialRampToValueAtTime(end, now + duration);
  env.gain.setValueAtTime(0.0001, now);
  env.gain.exponentialRampToValueAtTime(volume, now + 0.012);
  env.gain.exponentialRampToValueAtTime(0.0001, now + duration);
  osc.connect(env).connect(sound.destination);
  osc.start();
  osc.stop(now + duration);
}

export function flight(id: number, solo: boolean, coop: boolean) {
  const r = route(id),
    menuUrl = `gates.html?island=${id}${solo ? '' : '&friends=1'}`;
  document.title = r.name + ' · The Five Gates';
  document.body.classList.add('voyage');
  const back = document.querySelector<HTMLAnchorElement>('.top-right a')!;
  back.href = menuUrl;
  back.textContent = '← Islands';
  const hud = document.createElement('aside');
  hud.className = 'gate-hud';
  hud.innerHTML = '<b></b><span></span><small></small>';
  document.body.append(hud);
  const [goal, hint, timer] = [
    hud.querySelector('b')!,
    hud.querySelector('span')!,
    hud.querySelector('small')!,
  ];
  const cross = document.createElement('div');
  cross.className = 'reticle';
  document.body.append(cross);
  const name = document.getElementById('realm')!;
  name.textContent = r.name;
  function audio() {
    if (!window.AudioContext) return;
    sound ??= new AudioContext();
    if (sound.state === 'suspended') void sound.resume();
  }
  for (const event of ['pointerdown', 'keydown']) window.addEventListener(event, audio, { once: true });
  let last = 0,
    charge = 0,
    shots = 0;
  return (s: ArenaSnapshot) => {
    const v = s.voyage!,
      me = s.wizards[s.viewer_slot]!;
    if (!v) throw new Error('Mission state unavailable');
    if (v.mana > charge) chime(600, 0.24, 0.07, 900);
    if (v.reached > last) {
      chime(380, 0.8, 0.07, 760);
      chime(570, 0.7, 0.055, 1140);
    }
    if (s.projectiles.length > shots) chime(230, 0.25, 0.09, 42);
    last = v.reached;
    charge = v.mana;
    shots = s.projectiles.length;
    const seconds = Math.ceil(v.remaining / 20);
    timer.textContent = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
    const target = [`Gate ${v.reached + 1} / ${v.gates}`];
    if (v.quota) target.push(`Mana ${v.mana} / ${v.quota}`);
    if (v.required) target.push(`Castle ${v.tower} / ${v.required}`);
    if (v.guardians) target.push('Defeat a guardian');
    goal.textContent = coop ? target.join('  ·  ') : 'Last pilot standing';
    const dx = ((v.x - me.x + 384) % 256) - 128,
      dy = ((v.y - me.y + 384) % 256) - 128;
    const angle = Math.atan2(dy, dx) - me.yaw;
    const turn = Math.atan2(Math.sin(angle), Math.cos(angle));
    const directions = `${Math.abs(turn) < 0.17 ? 'Ahead' : turn > 0 ? 'Turn right ↻' : 'Turn left ↺'} · ${Math.round(Math.hypot(dx, dy))} m${v.z > me.z + 5 ? ' · Climb' : v.z < me.z - 5 ? ' · Descend' : ''}`;
    hint.textContent = !me.alive
      ? 'Pilot down'
      : v.tower < v.required && coop
        ? v.tower
          ? 'Cast Castle again beside your keep'
          : 'Press 3 then Space on a flat terrace'
        : v.guardians && me.selected_spell !== 0
          ? 'Press 1 to equip Fireball'
          : v.guardians && s.tick < 105
            ? 'Aim at the guardian · Hold Space to cast'
            : s.tick < 76
              ? 'W to fly · Mouse or arrows to steer · Space to cast'
              : !coop
                ? 'Fire with Space · Right click to shield'
                : v.reached + 1 === v.gates && v.mana < v.quota
                  ? 'Fly through the amber spheres'
                  : directions;
    if (!s.done) return;
    document.exitPointerLock?.();
    const won = v.victor === me.team;
    if (won && coop) complete(id);
    chime(won ? 440 : 220, 0.85, 0.1, won ? 880 : 55);
    const dialog = document.createElement('dialog');
    dialog.className = 'ending';
    const headline = won
      ? coop
        ? 'Gate opened'
        : 'Victory'
      : v.victor === null
        ? 'Time has run out'
        : 'Flight ended';
    const first = solo
      ? won && id < routes.length
        ? `arena.html?solo=1&voyage=${id + 1}`
        : `arena.html?solo=1&voyage=${id}`
      : menuUrl;
    const action = solo ? (won && id < routes.length ? 'Next island' : 'Fly again') : 'Return to rooms';
    dialog.innerHTML = `<p>${r.name}</p><h1>${headline}</h1><a href="${first}">${action}</a> <a href="${menuUrl}">Island chart</a>`;
    document.body.append(dialog);
    dialog.addEventListener('cancel', (e) => e.preventDefault());
    dialog.showModal();
  };
}
