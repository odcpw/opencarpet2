/**
 * Clean-room TypeScript port of remc2 MainMenu_76FA0 (640x480 stone-disc title menu)
 * driven by the verified mc2-campaign-menu-cache startup sprites, animations, font, and click sound.
 */

export interface StartupButton {
  source_action: number;
  x: number;
  y: number;
  width: number;
  height: number;
  text_selector: number;
  normal_selector: number;
  hover_selector: number;
  help_key: number;
}

export interface StartupHelp {
  text_selector: number;
  x: number;
  y: number;
  line_x: number;
  line_y: number;
  line_end_x: number;
  line_end_y: number;
  help_key: number;
  border_selector: number;
  line_selector: number;
}

export interface StartupAnimation {
  x: number;
  y: number;
  initial_selector: number;
  first_selector: number;
  last_selector: number;
  step_ticks: number;
}

export interface StartupBitmapMeta {
  selector: number;
  path: string;
  width: number;
  height: number;
}

export interface StartupFontGlyph {
  index: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface StartupMenuManifest {
  startup: {
    width: number;
    height: number;
    clock_hz: number;
    background_path: string;
    palette_path: string;
    logo: { selector: number; x: number; y: number };
    buttons: StartupButton[];
    help: StartupHelp[];
    animations: StartupAnimation[];
    bitmaps: StartupBitmapMeta[];
    font: {
      path: string;
      width: number;
      height: number;
      advance_x: number;
      advance_y: number;
      glyphs: StartupFontGlyph[];
    };
  };
  click_sound?: { path: string; volume: number };
  help_texts: Record<string, string>;
}

export type StartupMenuAction = 'campaign' | 'load' | 'save' | 'settings' | 'intro' | 'exit';

function actionForSelector(textSelector: number): StartupMenuAction {
  switch (textSelector) {
    case 410:
    case 409:
      return 'campaign';
    case 405:
      return 'load';
    case 406:
      return 'save';
    case 408:
      return 'intro';
    case 407:
      return 'exit';
    default:
      return 'settings';
  }
}

export class OriginalStartupMenu {
  private readonly ctx: CanvasRenderingContext2D;
  private manifest: StartupMenuManifest | null = null;
  private bgCanvas: HTMLCanvasElement | null = null;
  private fontCanvas: HTMLCanvasElement | null = null;
  private readonly sprites = new Map<number, HTMLCanvasElement>();
  private clickAudioUrl: string | null = null;
  private loadPromise: Promise<void> | null = null;
  private raf = 0;
  private active = false;
  private hoverIndex = -1;
  private startTime = performance.now();

  constructor(
    private readonly api: string,
    private readonly canvas: HTMLCanvasElement,
    private readonly onAction: (action: StartupMenuAction) => void,
  ) {
    this.canvas.width = 640;
    this.canvas.height = 480;
    const ctx = this.canvas.getContext('2d');
    if (!ctx) throw new Error('2D canvas unavailable for startup menu');
    this.ctx = ctx;

    this.canvas.addEventListener('pointermove', e => this.onPointerMove(e));
    this.canvas.addEventListener('pointerleave', () => {
      this.hoverIndex = -1;
      this.canvas.style.cursor = 'default';
    });
    this.canvas.addEventListener('click', e => this.onClick(e));
  }

  async load(): Promise<void> {
    if (this.manifest) return;
    if (this.loadPromise) return this.loadPromise;
    this.loadPromise = this.doLoad();
    return this.loadPromise;
  }

  private async doLoad(): Promise<void> {
    const res = await fetch(`${this.api}/startup-menu`, { signal: AbortSignal.timeout(10000) });
    if (!res.ok) throw new Error(`Startup menu unavailable (${res.status})`);
    const data = (await res.json()) as StartupMenuManifest;
    const s = data.startup;

    const [bgRes, palRes, fontRes] = await Promise.all([
      fetch(`${this.api}/startup-menu/file/${s.background_path}`),
      fetch(`${this.api}/startup-menu/file/${s.palette_path}`),
      fetch(`${this.api}/startup-menu/file/${s.font.path}`),
    ]);
    const bgBytes = new Uint8Array(await bgRes.arrayBuffer());
    const palBytes = new Uint8Array(await palRes.arrayBuffer());
    const fontBytes = new Uint8Array(await fontRes.arrayBuffer());

    const bg = document.createElement('canvas');
    bg.width = s.width;
    bg.height = s.height;
    const bgCtx = bg.getContext('2d')!;
    const bgImg = bgCtx.createImageData(s.width, s.height);
    for (let i = 0; i < s.width * s.height; i++) {
      const idx = bgBytes[i]!;
      bgImg.data[i * 4] = Math.min(255, (palBytes[idx * 3] ?? 0) * 4);
      bgImg.data[i * 4 + 1] = Math.min(255, (palBytes[idx * 3 + 1] ?? 0) * 4);
      bgImg.data[i * 4 + 2] = Math.min(255, (palBytes[idx * 3 + 2] ?? 0) * 4);
      bgImg.data[i * 4 + 3] = 255;
    }
    bgCtx.putImageData(bgImg, 0, 0);
    this.bgCanvas = bg;

    const fc = document.createElement('canvas');
    fc.width = s.font.width;
    fc.height = s.font.height;
    const fCtx = fc.getContext('2d')!;
    const fImg = fCtx.createImageData(s.font.width, s.font.height);
    fImg.data.set(fontBytes);
    fCtx.putImageData(fImg, 0, 0);
    this.fontCanvas = fc;

    const needed = new Set<number>();
    needed.add(s.logo.selector);
    for (const b of s.buttons) {
      needed.add(b.normal_selector);
      needed.add(b.hover_selector);
    }
    for (const a of s.animations) {
      for (let sel = a.first_selector; sel <= a.last_selector; sel++) needed.add(sel);
    }

    const bySel = new Map(s.bitmaps.map(b => [b.selector, b]));
    await Promise.all(
      [...needed].map(async sel => {
        const meta = bySel.get(sel);
        if (!meta) return;
        const r = await fetch(`${this.api}/startup-menu/file/${meta.path}`);
        if (!r.ok) return;
        const raw = new Uint8Array(await r.arrayBuffer());
        const c = document.createElement('canvas');
        c.width = meta.width;
        c.height = meta.height;
        const cctx = c.getContext('2d')!;
        const img = cctx.createImageData(meta.width, meta.height);
        img.data.set(raw);
        cctx.putImageData(img, 0, 0);
        this.sprites.set(sel, c);
      }),
    );

    if (data.click_sound?.path) {
      this.clickAudioUrl = `${this.api}/startup-menu/file/${data.click_sound.path}`;
    }
    this.manifest = data;
  }

  start(): void {
    if (this.active) return;
    this.active = true;
    this.startTime = performance.now();
    void this.load().then(() => {
      if (this.active) this.tick();
    });
  }

  stop(): void {
    this.active = false;
    cancelAnimationFrame(this.raf);
  }

  private toLogical(e: PointerEvent | MouseEvent): [number, number] {
    const rect = this.canvas.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / Math.max(1, rect.width)) * 640;
    const y = ((e.clientY - rect.top) / Math.max(1, rect.height)) * 480;
    return [x, y];
  }

  private hitTest(x: number, y: number): number {
    const buttons = this.manifest?.startup.buttons ?? [];
    for (let i = 0; i < buttons.length; i++) {
      const b = buttons[i]!;
      if (x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height) return i;
    }
    return -1;
  }

  private onPointerMove(e: PointerEvent): void {
    const [x, y] = this.toLogical(e);
    this.hoverIndex = this.hitTest(x, y);
    this.canvas.style.cursor = this.hoverIndex >= 0 ? 'pointer' : 'default';
  }

  private onClick(e: MouseEvent): void {
    const [x, y] = this.toLogical(e);
    const idx = this.hitTest(x, y);
    if (idx < 0 || !this.manifest) return;
    const b = this.manifest.startup.buttons[idx]!;
    if (this.clickAudioUrl) {
      const a = new Audio(this.clickAudioUrl);
      a.volume = 0.65;
      void a.play().catch(() => {});
    }
    this.onAction(actionForSelector(b.text_selector));
  }

  private drawText(text: string, x: number, y: number): void {
    if (!this.manifest || !this.fontCanvas) return;
    const font = this.manifest.startup.font;
    let cx = x;
    for (let i = 0; i < text.length; i++) {
      const code = text.charCodeAt(i);
      const glyph = font.glyphs[code];
      if (glyph && glyph.width > 0 && glyph.height > 0) {
        this.ctx.drawImage(
          this.fontCanvas,
          glyph.x,
          glyph.y,
          glyph.width,
          glyph.height,
          cx,
          y,
          glyph.width,
          glyph.height,
        );
      }
      cx += font.advance_x;
    }
  }

  private tick = (): void => {
    if (!this.active) return;
    this.raf = requestAnimationFrame(this.tick);
    if (!this.manifest || !this.bgCanvas) return;

    const s = this.manifest.startup;
    const ctx = this.ctx;
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(this.bgCanvas, 0, 0);

    const logo = this.sprites.get(s.logo.selector);
    if (logo) ctx.drawImage(logo, s.logo.x, s.logo.y);

    const ticks = Math.floor(((performance.now() - this.startTime) / 1000) * s.clock_hz);
    for (const anim of s.animations) {
      const count = anim.last_selector - anim.first_selector + 1;
      const offset = anim.initial_selector - anim.first_selector;
      const frame = anim.first_selector + ((offset + Math.floor(ticks / Math.max(1, anim.step_ticks))) % count);
      const sprite = this.sprites.get(frame);
      if (sprite) ctx.drawImage(sprite, anim.x, anim.y);
    }

    for (let i = 0; i < s.buttons.length; i++) {
      const b = s.buttons[i]!;
      const sel = i === this.hoverIndex ? b.hover_selector : b.normal_selector;
      const sprite = this.sprites.get(sel);
      if (sprite) ctx.drawImage(sprite, b.x, b.y);
    }

    if (this.hoverIndex >= 0) {
      const b = s.buttons[this.hoverIndex]!;
      const help = s.help.find(h => h.help_key === b.help_key);
      if (help) {
        ctx.save();
        ctx.strokeStyle = 'rgba(232, 207, 144, 0.85)';
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(help.line_x + 0.5, help.line_y + 0.5);
        ctx.lineTo(help.line_end_x + 0.5, help.line_end_y + 0.5);
        ctx.stroke();
        ctx.restore();
        const label = this.manifest.help_texts[String(help.text_selector)] ?? '';
        if (label) this.drawText(label, help.x, help.y);
      }
    }
  };
}
