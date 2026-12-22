export const visualPresets = ['indexed', 'repainted', 'tribute', 'voxel'] as const;
export type LegacyVisualPreset = 'classic' | 'upscaled' | 'modern' | 'living';
export type VisualPreset = typeof visualPresets[number] | LegacyVisualPreset;
export type AspectMode = 'wide' | '4:3';
export type ScaleMode = 'auto' | '1' | '1.5' | '2';

export interface VisualPresetInfo {
  id: VisualPreset;
  label: string;
  description: string;
}

export const visualPresetCatalog: readonly VisualPresetInfo[] = [
  { id: 'indexed', label: 'Classic', description: 'Untouched 1995 textures & sprites in crisp widescreen WebGL2' },
  { id: 'repainted', label: 'Repainted', description: 'True-color terrain, relief lighting and smoothed sprites' },
  { id: 'living', label: 'Living World', description: 'Programmatic atmosphere, wind, reactive water/steam & flora' },
];

const visualPresetAliases: Record<string, VisualPreset> = {
  classic: 'indexed',
  retro: 'indexed',
  vga: 'indexed',
  original: 'indexed',
  upscaled: 'indexed',
  hd2x: 'indexed',
  og: 'indexed',
  '1080p': 'repainted',
  living: 'tribute',
  rebooted: 'tribute',
  reboot: 'tribute',
  modern: 'tribute',
  pbr: 'tribute',
  '3d': 'tribute',
};

export function normalizeVisualPreset(raw: string): VisualPreset | null {
  const key = raw.trim().toLowerCase();
  if ((visualPresets as readonly string[]).includes(key)) return key as VisualPreset;
  return visualPresetAliases[key] ?? null;
}

export interface ConsoleMissionEntry {
  index: number;
  level_id: string;
  label: string;
}

export interface ConsoleReply {
  message?: string;
  matches?: string[];
  action?: 'map' | 'visual' | 'timescale' | 'boot' | 'clear' | 'fps';
  value?: string | number;
}

export interface QuakeConsoleHooks {
  multiplayer?: boolean;
  guide?: string;
  mouse?: { inverted: () => boolean; setInverted: (value: boolean) => Promise<void> };
  getMissions: () => ConsoleMissionEntry[] | Promise<ConsoleMissionEntry[]>;
  warpToLevel: (levelId: string) => Promise<void>;
  setVisual?: (mode: VisualPreset) => Promise<void>;
  getActiveVisual?: () => VisualPreset | null;
  getDisplayState?: () => { aspect: AspectMode; scale: ScaleMode };
  setAspect?: (mode: AspectMode) => void;
  setScale?: (mode: ScaleMode) => void;
  command: (request: { operation: 'execute'; line: string } | { operation: 'complete'; prefix: string }) => Promise<ConsoleReply>;
  setTimescale?: (value: number) => void;
  boot: () => void | Promise<void>;
  fps?: () => string;
  onToggle?: (open: boolean) => void;
}

export class QuakeConsole {
  private readonly hooks: QuakeConsoleHooks;
  private readonly root = document.createElement('section');
  private readonly logEl: HTMLElement;
  private readonly input: HTMLInputElement;
  private readonly history: string[] = [];
  private historyIndex = 0;
  private previousFocus: HTMLElement | null = null;

  constructor(hooks: QuakeConsoleHooks) {
    this.hooks = hooks;
    this.root.id = 'quake-console';
    this.root.setAttribute('aria-label', 'Flight menu');
    this.root.hidden = true;
    this.root.innerHTML = `
      <div class="qc-bar">
        <strong class="qc-title">Flight menu</strong>
        <nav aria-label="Flight menu sections">
          <button type="button" data-section="display">Controls</button>
          <button type="button" data-section="help">Help</button>
          <button type="button" data-section="console">Console</button>
        </nav>
        <button class="qc-close" aria-label="Close flight menu" title="Close (Esc)" type="button">×</button>
      </div>
      <div class="qc-actions"></div>
      <dl class="qc-help"></dl>
      <div class="qc-log" role="log"></div>
      <form class="qc-prompt"><label for="qc-input">›</label>
        <input id="qc-input" aria-label="Console command" spellcheck="false" autocomplete="off" placeholder="Type help for commands">
        <button type="submit">Run</button>
      </form>
      <div class="qc-note" role="status"></div>`;
    document.body.appendChild(this.root);
    this.logEl = this.root.querySelector('.qc-log')!;
    this.input = this.root.querySelector('input')!;
    this.root.querySelector('.qc-close')?.addEventListener('click', () => this.toggle(false));
    for (const button of this.root.querySelectorAll<HTMLButtonElement>('button[data-section]')) {
      button.addEventListener('click', () => this.selectSection(button.dataset.section!));
    }
    const help = this.root.querySelector('.qc-help')!;
    for (const entry of hooks.guide?.trim().split(/\r?\n\r?\n/) ?? []) {
      const [title, text] = entry.split(/\r?\n/);
      const heading = document.createElement('dt');
      const description = document.createElement('dd');
      heading.textContent = title!;
      description.textContent = text!;
      help.append(heading, description);
    }
    const toolbar = this.root.querySelector('.qc-actions')!;
    const addGroup = (label: string, className: string, items: readonly { title: string; command: string; tip?: string }[]) => {
      const group = document.createElement('div');
      group.className = `qc-group ${className}`;
      const heading = document.createElement('span');
      heading.className = 'qc-label';
      heading.textContent = label;
      group.append(heading);
      for (const item of items) {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = item.title;
        if (item.tip) button.title = item.tip;
        button.dataset.qc = item.command;
        button.addEventListener('click', () => this.submit(item.command));
        group.append(button);
      }
      toolbar.append(group);
      return group;
    };
    if (hooks.setVisual) {
      addGroup('Graphics', 'qc-group-gfx', visualPresetCatalog.map(p => ({
        title: p.label,
        command: `visual ${p.id}`,
        tip: `${p.description} (command: visual ${p.id})`,
      })));
    }
    if (hooks.setAspect || hooks.setScale) {
      if (hooks.setAspect) {
        addGroup('Aspect', 'qc-group-display', [
          { title: 'Wide', command: 'aspect wide', tip: 'Full-screen Hor+ 3D with centered unstretched HUD' },
          { title: '4:3', command: 'aspect 4:3', tip: 'Authentic 4:3 pillarboxed display' },
        ]);
      }
      if (hooks.setScale) {
        addGroup('Resolution', 'qc-group-scale', [
          { title: 'Auto', command: 'scale auto', tip: 'Match this screen up to 2×' },
          { title: '1×', command: 'scale 1', tip: 'Lightest GPU load' },
          { title: '1.5×', command: 'scale 1.5', tip: 'Sharper edges' },
          { title: '2×', command: 'scale 2', tip: 'Highest GPU load' },
        ]);
      }
    }
    if (hooks.mouse) {
      const mouse = hooks.mouse;
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.qc = 'invert';
      button.title = 'Reverse vertical flight steering';
      button.addEventListener('click', async () => {
        button.disabled = true;
        try {
          await mouse.setInverted(!mouse.inverted());
          this.syncActiveButtons();
        } catch (error) {
          this.print(String(error), true);
        } finally {
          button.disabled = false;
        }
      });
      addGroup('Flight', 'qc-group-flight', []).append(button);
    }
    if (!hooks.multiplayer) addGroup('Cheats', 'qc-group-cheats', [
      { title: 'God mode', command: 'god', tip: 'Toggle invincibility' },
      { title: 'All spells', command: 'give all', tip: 'Unlock every spell tier and cast without mana this mission' },
      { title: 'Refill mana', command: 'give mana', tip: 'Refill mana' },
      { title: 'Win mission', command: 'win', tip: 'Complete this mission and keep its spell pickups' },
    ]);
    addGroup('Tools', 'qc-group-tools', []);
    this.syncActiveButtons();
    this.root.querySelector('form')!.addEventListener('submit', event => {
      event.preventDefault();
      this.submit(this.input.value);
      this.input.value = '';
    });
    window.addEventListener('keydown', event => this.keydown(event), true);
    this.print('Type help to see available commands.');
  }

  syncActiveButtons(): void {
    const activeVisual = this.hooks.getActiveVisual?.() ?? null;
    const normalizedActive = activeVisual !== null ? (normalizeVisualPreset(activeVisual) ?? activeVisual) : null;
    const display = this.hooks.getDisplayState?.();
    for (const button of this.root.querySelectorAll<HTMLButtonElement>('.qc-actions button[data-qc]')) {
      const cmd = button.dataset.qc ?? '';
      const cmdVisual = cmd.startsWith('visual ') ? normalizeVisualPreset(cmd.slice(7)) : null;
      const active =
        (cmd === 'invert' && !!this.hooks.mouse?.inverted()) ||
        (normalizedActive !== null && cmdVisual !== null && cmdVisual === normalizedActive) ||
        (display !== undefined && (cmd === `aspect ${display.aspect}` || cmd === `scale ${display.scale}`));
      if (cmd === 'invert') button.textContent = active ? 'Invert mouse · On' : 'Invert mouse · Off';
      button.dataset.active = active ? 'true' : 'false';
      button.setAttribute('aria-pressed', active ? 'true' : 'false');
    }
  }

  isOpen(): boolean { return !this.root.hidden; }

  private selectSection(section: string): void {
    this.root.dataset.section = section;
    this.root.scrollTop = 0;
    for (const button of this.root.querySelectorAll<HTMLButtonElement>('button[data-section]')) {
      button.setAttribute('aria-pressed', String(button.dataset.section === section));
    }
    const note = this.root.querySelector<HTMLElement>('.qc-note');
    if (note) {
      note.classList.remove('qc-error');
      note.textContent = section === 'console' ? 'Tab completes · ↑ ↓ history · Esc returns to flight'
        : this.hooks.multiplayer ? 'The match continues while this menu is open.'
        : section === 'help' ? 'Default controls · Tab opens the map · Esc returns to the game'
        : 'F9 reports a bug · Esc returns to flight';
    }
    if (section === 'console') this.input.focus();
    else this.root.querySelector<HTMLButtonElement>('button[data-section][aria-pressed=true]')?.focus();
  }

  toggle(force = !this.isOpen(), section = 'display'): void {
    if (force === this.isOpen()) return;
    this.root.hidden = !force;
    this.hooks.onToggle?.(force);
    if (force) {
      this.previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      if (document.pointerLockElement) document.exitPointerLock();
      this.syncActiveButtons();
      this.selectSection(section);
    } else this.previousFocus?.focus({preventScroll: true});
  }

  private keydown(event: KeyboardEvent): void {
    const textInput = event.target instanceof HTMLElement && event.target.matches('input,textarea,[contenteditable]');
    const toggle = event.code === 'Backquote' || event.code === 'F10' || (event.key === '?' && !textInput);
    if (!toggle && !this.isOpen()) return;
    if (event.code === 'F9') return;
    event.stopImmediatePropagation();
    if (toggle || event.code === 'Escape') {
      event.preventDefault();
      if (event.repeat) return;
      const section = event.code === 'Backquote' ? 'console' : 'display';
      if (toggle && this.isOpen() && this.root.dataset.section !== section) this.selectSection(section);
      else this.toggle(toggle ? undefined : false, section);
    } else if (event.code === 'Tab' && (event.shiftKey || event.target !== this.input || !this.input.value)) {
      const items = Array.from(this.root.querySelectorAll<HTMLElement>('button:not(:disabled),input,a[href]'))
        .filter(node => node.getClientRects().length > 0);
      if (event.target === (event.shiftKey ? items[0] : items.at(-1))) {
        event.preventDefault();
        (event.shiftKey ? items.at(-1) : items[0])?.focus();
      }
    } else if (event.target === this.input && (event.code === 'ArrowUp' || event.code === 'ArrowDown')) {
      event.preventDefault();
      this.historyIndex = Math.max(0, Math.min(this.history.length, this.historyIndex + (event.code === 'ArrowUp' ? -1 : 1)));
      this.input.value = this.history[this.historyIndex] ?? '';
    } else if (event.code === 'Tab' && !event.shiftKey && event.target === this.input && this.input.value) {
      event.preventDefault();
      const prefix = this.input.value;
      void this.hooks.command({operation: 'complete', prefix}).then(({matches}) => {
        if (matches?.length === 1 && this.input.value === prefix) this.input.value = matches[0]! + ' ';
        else if (matches?.length) this.print(matches.join(' · '));
      }).catch(error => this.print(String(error), true));
    }
  }

  private print(text: string, error = false): void {
    const note = this.root.querySelector<HTMLElement>('.qc-note');
    if (note && !text.startsWith('> ') && this.root.dataset.section !== 'console') {
      note.textContent = text;
      note.classList.toggle('qc-error', error);
    }
    const line = document.createElement('div');
    line.textContent = text;
    if (error) line.className = 'qc-error';
    this.logEl.append(line);
    if (this.logEl.children.length > 256) this.logEl.firstElementChild?.remove();
    this.logEl.scrollTop = this.logEl.scrollHeight;
  }

  private submit(input: string): void {
    const line = input.trim();
    if (!line) return;
    if (this.history.at(-1) !== line) this.history.push(line);
    if (this.history.length > 64) this.history.shift();
    this.historyIndex = this.history.length;
    this.print(`> ${line}`);
    void this.execute(line).catch(error => this.print(String(error), true));
  }

  private async execute(line: string): Promise<void> {
    const words = line.trim().toLowerCase().split(/\s+/);
    if (words[0] === 'voxel' && (words.length === 1 || words[1] === 'toggle' || words[1] === 'on' || words[1] === 'off')) {
      if (!this.hooks.setVisual) throw new Error('Visual preset unavailable in this client');
      const next: VisualPreset =
        words[1] === 'on' ? 'voxel' :
        words[1] === 'off' ? 'tribute' :
        (this.hooks.getActiveVisual?.() === 'voxel' ? 'tribute' : 'voxel');
      this.print(`Switching graphics to ${next === 'voxel' ? 'Voxel' : 'Living World'}…`);
      await this.hooks.setVisual(next);
      this.syncActiveButtons();
      return;
    }
    const reply = await this.hooks.command({operation: 'execute', line});
    if (reply.message) this.print(reply.message);
    switch (reply.action) {
      case 'clear': this.logEl.replaceChildren(); break;
      case 'boot': await this.hooks.boot(); break;
      case 'timescale': this.hooks.setTimescale?.(Number(reply.value)); break;
      case 'fps': this.print(this.hooks.fps?.() || 'Waiting for frame timing'); break;
      case 'visual': {
        const preset = normalizeVisualPreset(String(reply.value ?? ''));
        if (!this.hooks.setVisual || !preset) throw new Error('Visual preset unavailable in this client');
        await this.hooks.setVisual(preset);
        this.syncActiveButtons();
        break;
      }
      case 'map': {
        const query = String(reply.value);
        const missions = await this.hooks.getMissions();
        const row = /^\d+$/.test(query) ? missions[Number(query) - 1] :
          missions.find(m => m.level_id === query) ??
          missions.find(m => m.label.toLowerCase().includes(query) || m.level_id.includes(query));
        if (!row) throw new Error(`Unknown level ${query}`);
        await this.hooks.warpToLevel(row.level_id);
        break;
      }
    }
  }
}
