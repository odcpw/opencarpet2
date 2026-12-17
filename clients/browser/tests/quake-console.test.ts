import { test } from 'node:test';
import assert from 'node:assert/strict';

class FakeElement {
  tagName: string;
  id = '';
  className = '';
  textContent = '';
  title = '';
  hidden = false;
  type = '';
  value = '';
  scrollTop = 0;
  scrollHeight = 0;
  dataset: Record<string, string> = {};
  attributes: Record<string, string> = {};
  children: FakeElement[] = [];
  listeners = new Map<string, Array<(event: any) => void>>();

  constructor(tagName = 'div') {
    this.tagName = tagName.toLowerCase();
  }

  set innerHTML(_html: string) {
    if (this.id === 'quake-console') {
      const actions = new FakeElement('div');
      actions.className = 'qc-actions';
      const log = new FakeElement('div');
      log.className = 'qc-log';
      const form = new FakeElement('form');
      form.className = 'qc-prompt';
      const input = new FakeElement('input');
      input.id = 'qc-input';
      form.append(input);
      this.children = [actions, log, form];
    }
  }

  get firstElementChild(): FakeElement | null {
    return this.children[0] ?? null;
  }

  remove(): void {}

  setAttribute(name: string, value: string): void {
    this.attributes[name] = value;
  }

  getAttribute(name: string): string | null {
    return this.attributes[name] ?? null;
  }

  append(...nodes: (FakeElement | string)[]): void {
    for (const node of nodes) {
      if (typeof node !== 'string') this.children.push(node);
    }
  }

  appendChild(node: FakeElement): FakeElement {
    this.children.push(node);
    return node;
  }

  replaceChildren(...nodes: FakeElement[]): void {
    this.children = [...nodes];
  }

  addEventListener(type: string, fn: (event: any) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(fn);
    this.listeners.set(type, list);
  }

  click(): void {
    for (const fn of this.listeners.get('click') ?? []) fn({});
  }

  matches(): boolean {
    return false;
  }

  focus(): void {}

  querySelector(selector: string): FakeElement | null {
    return this.querySelectorAll(selector)[0] ?? null;
  }

  querySelectorAll(selector: string): FakeElement[] {
    const out: FakeElement[] = [];
    const visit = (el: FakeElement) => {
      for (const child of el.children) {
        if (matchesSelector(child, selector)) out.push(child);
        visit(child);
      }
    };
    visit(this);
    return out;
  }
}

function matchesSelector(el: FakeElement, selector: string): boolean {
  if (selector === 'input' || selector === 'form') return el.tagName === selector;
  if (selector.startsWith('.')) {
    const classes = el.className.split(/\s+/);
    if (selector === '.qc-actions button[data-qc]') {
      return el.tagName === 'button' && 'qc' in el.dataset;
    }
    return classes.includes(selector.slice(1));
  }
  return false;
}

const body = new FakeElement('body');
(globalThis as any).document = {
  body,
  activeElement: null,
  pointerLockElement: null,
  createElement: (tag: string) => new FakeElement(tag),
  exitPointerLock: () => {},
};
(globalThis as any).window = {
  addEventListener: () => {},
};

const { QuakeConsole, normalizeVisualPreset, visualPresetCatalog, visualPresets } = await import('../src/quake-console.ts');

test('visualPresetCatalog exposes exactly Classic, Repainted, and Living World in order', () => {
  assert.deepEqual(
    visualPresetCatalog.map(p => ({ id: p.id, label: p.label })),
    [
      { id: 'indexed', label: 'Classic' },
      { id: 'repainted', label: 'Repainted' },
      { id: 'living', label: 'Living World' },
    ],
  );
  assert.deepEqual([...visualPresets], ['indexed', 'repainted', 'tribute', 'voxel']);
});

test('normalizeVisualPreset maps current and legacy aliases cleanly', () => {
  for (const alias of ['indexed', 'classic', 'retro', 'vga', 'original', 'upscaled', 'hd2x', 'og']) {
    assert.equal(normalizeVisualPreset(alias), 'indexed', alias);
  }
  for (const alias of ['repainted', '1080p']) {
    assert.equal(normalizeVisualPreset(alias), 'repainted', alias);
  }
  for (const alias of ['living', 'tribute', 'rebooted', 'reboot', 'modern', 'pbr', '3d']) {
    assert.equal(normalizeVisualPreset(alias), 'tribute', alias);
  }
  assert.equal(normalizeVisualPreset('voxel'), 'voxel');
  assert.equal(normalizeVisualPreset('  LIVING  '), 'tribute');
  assert.equal(normalizeVisualPreset('Repainted'), 'repainted');
  assert.equal(normalizeVisualPreset('VGA'), 'indexed');
  assert.equal(normalizeVisualPreset(''), null);
  assert.equal(normalizeVisualPreset('nonexistent'), null);
});

test('A multiplayer menu only offers the three shared-flight looks and no solo shortcuts', () => {
  const ui = new QuakeConsole({
    multiplayer: true,
    getMissions: () => { throw new Error('Shared flight should not list missions'); },
    warpToLevel: async () => {},
    setVisual: async () => {},
    getActiveVisual: () => 'tribute',
    command: async () => ({}),
    boot: () => {},
  });
  const root = (ui as any).root as FakeElement;
  assert.equal(root.querySelector('.qc-group-cheats'), null);
  assert.deepEqual(root.querySelector('.qc-group-gfx')?.children.filter(c => c.tagName === 'button')
    .map(b => b.textContent), ['Classic', 'Repainted', 'Living World']);
});

test('QuakeConsole Graphics toolbar shows Classic, Repainted, Living World and keeps experimental voxels in the command line', async () => {
  let active: string = 'repainted';
  const switched: string[] = [];
  const consoleUi = new QuakeConsole({
    getMissions: () => [],
    warpToLevel: async () => {},
    getActiveVisual: () => active as any,
    setVisual: async mode => {
      switched.push(mode);
      active = mode;
    },
    command: async req => {
      if (req.operation === 'execute' && req.line.startsWith('visual ')) {
        const preset = normalizeVisualPreset(req.line.slice(7));
        if (preset) return { action: 'visual', value: preset };
      }
      return {};
    },
    boot: () => {},
  });

  const gfxGroup = (consoleUi as any).root.querySelector('.qc-group-gfx') as FakeElement;
  assert.ok(gfxGroup);
  const gfxButtons = gfxGroup.children.filter(c => c.tagName === 'button');
  assert.deepEqual(
    gfxButtons.map(b => ({ label: b.textContent, cmd: b.dataset.qc })),
    [
      { label: 'Classic', cmd: 'visual indexed' },
      { label: 'Repainted', cmd: 'visual repainted' },
      { label: 'Living World', cmd: 'visual living' },
    ],
  );

  const activeLabels = () => gfxButtons.filter(b => b.dataset.active === 'true').map(b => b.textContent);
  assert.deepEqual(activeLabels(), ['Repainted']);

  active = 'indexed';
  consoleUi.syncActiveButtons();
  assert.deepEqual(activeLabels(), ['Classic']);

  active = 'tribute';
  consoleUi.syncActiveButtons();
  assert.deepEqual(activeLabels(), ['Living World']);

  active = 'modern';
  consoleUi.syncActiveButtons();
  assert.deepEqual(activeLabels(), ['Living World']);

  active = 'voxel';
  consoleUi.syncActiveButtons();
  assert.deepEqual(activeLabels(), []);
  const root = (consoleUi as any).root as FakeElement;
  assert.equal(root.querySelector('.qc-levels'), null);
  assert.deepEqual(root.querySelector('.qc-group-cheats')?.children.filter(c => c.tagName === 'button')
    .map(b => b.dataset.qc), ['god', 'give all', 'give mana', 'win']);
  await (consoleUi as any).execute('voxel off');
  active = 'tribute';
  await (consoleUi as any).execute('voxel on');
  assert.deepEqual(switched, ['tribute', 'voxel']);
});
