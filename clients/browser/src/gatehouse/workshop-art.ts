import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { marbleHash } from './recipe';

type Artwork = { name: string; x: number; z: number; scale: number; yaw: number };
const composed: Artwork[] = [
  { name: 'tree', x: -8.9, z: 3.7, scale: .93, yaw: 1.2 },
  { name: 'tree', x: 9.8, z: -4.5, scale: 1.07, yaw: -1.38 },
  { name: 'tree', x: -12.7, z: -6.8, scale: .71, yaw: 2.8 },
  { name: 'tree', x: -7.3, z: -10.8, scale: .6, yaw: .3 },
  { name: 'tree', x: 10.6, z: 4.5, scale: .70, yaw: 2.6 },
  { name: 'rock', x: -5.30, z: 6.2, scale: .96, yaw: -.56 },
  { name: 'rock', x: 8.2, z: 7.5, scale: 1.01, yaw: -.61 },
  { name: 'rock', x: 11.3, z: -7.75, scale: .95, yaw: 2.4 },
  { name: 'goat', x: 5.55, z: 7.35, scale: 1.32, yaw: .96 },
  { name: 'goat', x: -3.85, z: 9.7, scale: 1.17, yaw: -.65 },
  { name: 'jar', x: 2.94, z: 3.90, scale: .70, yaw: -.18 },
  { name: 'jar', x: 3.68, z: 3.40, scale: .47, yaw: .75 },
];

export async function loadWorkshopArt(ground: (x: number, z: number) => number): Promise<THREE.Group | null> {
  const url = new URL('workshop-art.glb', location.href);
  let response: Response;
  try {
    response = await fetch(url);
  } catch {
    return null;
  }
  if (!response.ok || response.headers.get('Content-Type')?.includes('text/html')) return null;
  const { scene } = await new GLTFLoader().parseAsync(await response.arrayBuffer(), '');
  const collection = new THREE.Group();
  collection.name = 'Modern Level 1 art';
  const materials = new Set<THREE.MeshStandardMaterial>();
  // Existing leaf shapes and mossy rocks define the grove. Thin them out along the path.
  const placements = [...composed];
  for (let i = 0; i < 32; i++) {
    const x = (3.1 + marbleHash(i, 14, 20) * 8.7) * (i % 2 ? -1 : 1);
    const z = (marbleHash(i, 14, 83) - .45) * 29;
    if ((Math.abs(x) < 8 && Math.abs(z) < 3.1) || Math.hypot(x - 5.55, z - 7.35) < 1.05 ||
      Math.hypot(x + 3.85, z - 9.7) < .8 || Math.hypot(x - 3.34, z - 3.6) < 1.1) continue;
    placements.push({ name: i % 3 ? 'fern' : 'shrub', x, z,
      scale: .48 + marbleHash(i, 10, 58) * .62, yaw: marbleHash(i, 8, 30) * Math.PI * 2 });
  }
  for (const site of placements) {
    const floor = ground(site.x, site.z);
    const model = scene.getObjectByName(site.name)?.clone();
    if (!model || floor < -2.7) continue;
    model.position.set(site.x, floor + .012, site.z);
    model.rotation.y = site.yaw;
    model.scale.setScalar(site.scale);
    model.traverse(object => {
      if (object instanceof THREE.Mesh) {
        object.castShadow = site.name !== 'fern';
        object.receiveShadow = true;
        materials.add(object.material as THREE.MeshStandardMaterial);
      }
    });
    collection.add(model);
  }
  for (const material of materials) material.userData.smoothArt = true;
  return collection;
}
