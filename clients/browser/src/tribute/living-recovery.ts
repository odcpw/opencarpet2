import * as THREE from 'three';

// Three registers disposal callbacks against a particular GL context. Detach
// them *while that context is still lost*. Otherwise a later change of LOD or
// animation frame tries to delete an old buffer from the new context. The
// Three objects retain their CPU arrays and upload again on the next draw.
export function releaseFlightBuffers(...scenes: THREE.Scene[]) {
  const materials = new Set<THREE.Material>();
  const geometries = new Set<THREE.BufferGeometry>();
  const textures = new Set<THREE.Texture>();
  for (const scene of scenes) scene.traverse(node => {
    if (!(node instanceof THREE.Mesh || node instanceof THREE.Line || node instanceof THREE.Points)) return;
    if (node instanceof THREE.InstancedMesh) node.dispose();
    geometries.add(node.geometry);
    if (Array.isArray(node.material)) for (const m of node.material) materials.add(m);
    else materials.add(node.material);
  });
  for (const geometry of geometries) geometry.dispose();
  for (const material of materials) {
    if (material instanceof THREE.ShaderMaterial) {
      for (const {value} of Object.values(material.uniforms)) {
        if (value instanceof THREE.Texture && !value.isRenderTargetTexture) textures.add(value);
      }
    } else if ('map' in material && material.map instanceof THREE.Texture) {
      textures.add(material.map);
    }
    material.dispose();
  }
  for (const texture of textures) texture.dispose();
}
