import * as THREE from 'three';

export function batch(geometry: THREE.BufferGeometry, material: THREE.ShaderMaterial, capacity: number) {
  const mesh = new THREE.InstancedMesh(geometry,material,capacity);
  mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  mesh.setColorAt(0,new THREE.Color());
  mesh.instanceColor!.setUsage(THREE.DynamicDrawUsage);
  mesh.count = 0;
  mesh.frustumCulled = false;
  return mesh;
}

export function publish(mesh: THREE.InstancedMesh) {
  mesh.visible = mesh.count>0;
  if (!mesh.count) return;
  for (const buffer of [mesh.instanceMatrix,mesh.instanceColor!]) {
    buffer.clearUpdateRanges();
    buffer.addUpdateRange(0,mesh.count*buffer.itemSize);
    buffer.needsUpdate = true;
  }
}
