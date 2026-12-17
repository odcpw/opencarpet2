import type { TransferProgress } from './campaign-downloads';

/** Only cover a real wait. The opening and native menu remain unobstructed
 * while the worker is getting ahead of the player. */
export class CampaignMeter {
  private readonly overlay = document.getElementById('boot-overlay')!;
  private readonly title = document.getElementById('boot-title')!;
  private readonly status = document.getElementById('boot-status')!;
  private readonly bar = this.overlay.querySelector<HTMLElement>('.boot-bar')!;
  private readonly fill = document.getElementById('boot-fill')!;
  private readonly meta = document.getElementById('boot-meta')!;
  private transfer?: TransferProgress;
  private timer = 0;
  private phase = '';

  constructor() {
    this.overlay.hidden = true;
    this.bar.setAttribute('role', 'progressbar');
    this.bar.setAttribute('aria-labelledby', 'boot-status');
    this.overlay.removeAttribute('aria-live');
    this.overlay.removeAttribute('role');
    this.status.setAttribute('role', 'status');
  }

  wait(phase: 'film' | 'menu' | 'mission'): void {
    if (phase === this.phase) return;
    this.hide();
    this.phase = phase;
    if (phase === 'mission') this.transfer = undefined;
    const show = () => {
      this.overlay.dataset.phase = phase;
      this.draw();
      this.overlay.hidden = false;
    };
    this.timer = window.setTimeout(() => {
      // Avoid flashing a completed bar while the GPU prepares a warm island.
      if (phase !== 'film' && this.transfer && this.transfer.loaded === this.transfer.total) {
        this.timer = window.setTimeout(show, 950);
      } else show();
    }, phase === 'film' ? 650 : 350);
  }

  hide(): void {
    clearTimeout(this.timer);
    this.phase = '';
    this.overlay.hidden = true;
  }

  progress(transfer: TransferProgress): void {
    this.transfer = transfer;
    if (!this.overlay.hidden) this.draw();
  }

  private draw(): void {
    const film = this.phase === 'film', mission = this.phase === 'mission';
    const transfer = this.transfer;
    const known = !film && transfer && mission === (transfer.mission > 0) && transfer.total > 0;
    const complete = known && transfer.loaded >= transfer.total;
    const label = film ? 'Buffering the film' : mission ? complete ? 'Preparing flight' : 'Loading the island'
      : complete ? 'Preparing the campaign' : 'Loading the campaign';
    const heading = film ? 'Magic Carpet II' : mission && known ? 'Mission ' + transfer.mission : 'The Netherworlds';
    if (this.title.textContent !== heading) this.title.textContent = heading;
    if (this.status.textContent !== label) this.status.textContent = label;
    this.bar.classList.toggle('pending', !known);
    if (known) {
      const percent = Math.floor(100 * transfer.loaded / transfer.total);
      this.bar.setAttribute('aria-valuenow', String(percent));
      this.fill.style.width = percent + '%';
      this.meta.textContent = (transfer.loaded / 1e6).toFixed(1) + ' / ' + (transfer.total / 1e6).toFixed(1) +
        ' MB   ·   ' + percent + '%';
    } else {
      this.bar.removeAttribute('aria-valuenow');
      this.fill.style.removeProperty('width');
      this.meta.textContent = film ? 'Click or press Esc to skip' : '';
    }
  }
}
