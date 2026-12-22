import type { TributeWorldRenderer } from './tribute-world-renderer';

export interface OutdoorRenderer {
  draw(eligible: boolean, collect: () => void): boolean;
  dispose(): void;
}

export function createOutdoor(world: TributeWorldRenderer): Promise<OutdoorRenderer>;
