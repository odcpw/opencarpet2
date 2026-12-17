interface MissionArt {
  level_id: string;
  name: string;
  briefing: string;
  portal_x: number;
  portal_y: number;
  portal_width: number;
  portal_height: number;
}

export interface CampaignAtlasState {
  phase: 'results' | 'mission_select';
  available_levels: readonly string[];
  completed_levels?: readonly string[];
  completed_level_id?: string;
  selected_level_id?: string;
}

export class OriginalCampaignArt {
  private readonly missions = new Map<string, MissionArt>();
  private readonly markers = new Map<string, HTMLButtonElement>();

  constructor(private readonly api: string, private readonly atlas: HTMLElement,
    private readonly positions: HTMLElement, private readonly missionTitle: HTMLElement,
    private readonly briefing: HTMLElement, private readonly onSelect: (id: string) => void) {}

  async load(): Promise<void> {
    const response = await fetch(this.api + '/frontend-art', { signal: AbortSignal.timeout(10000) });
    if (!response.ok) throw new Error('Campaign artwork is unavailable.');
    const data: {missions: MissionArt[]} = await response.json();
    for (const mission of data.missions) this.missions.set(mission.level_id, mission);
    for (const [id, name] of [['campaign-illustration', 'map'], ['title-illustration', 'title']]) {
      (document.getElementById(id!) as HTMLImageElement).src = this.api + '/frontend-art/' + name + '.png';
    }
    document.body.dataset.campaignArt = 'ready';
  }

  render(menu: CampaignAtlasState): void {
    const selected = menu.phase === 'results' ? menu.completed_level_id : menu.selected_level_id;
    const available = new Set(menu.available_levels);
    if (menu.completed_level_id) available.add(menu.completed_level_id);
    for (const [id, marker] of this.markers) {
      if (available.has(id)) continue;
      marker.remove();
      this.markers.delete(id);
    }
    const completed = new Set(menu.completed_levels);
    for (const id of available) {
      const mission = this.missions.get(id);
      if (!mission) continue;
      let marker = this.markers.get(id);
      if (!marker) {
        marker = document.createElement('button');
        marker.type = 'button';
        marker.className = 'campaign-portal';
        marker.style.left = `${(mission.portal_x + mission.portal_width / 2) / 1280 * 100}%`;
        marker.style.top = `${(mission.portal_y + mission.portal_height / 2) / 960 * 100}%`;
        marker.append(document.createElement('img'));
        marker.addEventListener('click', () => this.onSelect(id));
        this.markers.set(id, marker);
        this.positions.append(marker);
      }
      marker.disabled = menu.phase === 'results';
      const cleared = completed.has(id) || menu.completed_level_id === id;
      marker.setAttribute('aria-label', mission.name + (cleared ? ' (completed)' : ''));
      marker.title = mission.name;
      const icon = marker.firstElementChild as HTMLImageElement;
      icon.alt = '';
      const src = this.api + '/frontend-art/' + (cleared ? 'completed' : 'available') + '.png';
      if (icon.getAttribute('src') !== src) icon.src = src;
    }
    this.select(selected ?? menu.available_levels[0] ?? '');
    this.atlas.hidden = this.markers.size === 0;
  }

  select(id: string): void {
    for (const [level, button] of this.markers) button.setAttribute('aria-pressed', String(level === id));
    const mission = this.missions.get(id);
    this.missionTitle.textContent = mission?.name.trim() ?? '';
    this.briefing.textContent = mission?.briefing ?? '';
  }
}
