import type { TributeWorldRenderer } from './tribute-world-renderer';
import type { SpellEffects } from './spell-effects';
import type { Lightning } from './lightning';
import type { TerrainPlanes } from '../original-world-data';
import type { Camera } from 'three';

export class ElementalPhysics {
  readonly backend: 'FrankenSim' | 'local';
  attach(world: TributeWorldRenderer): void;
  detach(world: TributeWorldRenderer): void;
  clear(effects: SpellEffects): void;
  track(effects: SpellEffects, carrier: object): void;
  fire(effects: SpellEffects, carrier: object): void;
  blast(effects: SpellEffects, burst: object): void;
  front(burst:object,radius:number,force:number):void;
  flash(arc: Lightning, x: number, y: number, z: number): void;
  heave(x: number, z: number, radius: number): void;
  gust(world: TributeWorldRenderer): void;
  step(effects: SpellEffects, planes: TerrainPlanes, camera: Camera, elapsed: number): void;
}
