import * as THREE from 'three';
import { CpuSky, pack } from './cpu-sky';
import { marbleHash } from './recipe';

type ShadowMap = { pixels: Uint8Array; size: number; detail: number };
type ColorMaterial = THREE.MeshBasicMaterial | THREE.MeshStandardMaterial;
type MeshData = {
  positions: Float32Array; indices: ArrayLike<number> | undefined;
  colors: Float32Array | undefined; normals: Float32Array | undefined; glow: Float32Array | undefined;
};

const colorTable = Uint8Array.from({ length: 2048 }, (_, n) => {
  const linear = n / 490;
  const mapped = Math.min(1, linear * (2.51 * linear + .03) / (linear * (2.43 * linear + .59) + .14));
  return Math.round(255 * (mapped <= .0031308 ? mapped * 12.92 : 1.055 * mapped ** (1 / 2.4) - .055));
});
const channel = (value: number) => colorTable[Math.max(0, Math.min(colorTable.length - 1, (value * 490) | 0))]!;
const near = .14;
const enum Surface { Flat, Bricks, LitBricks, Earth }

export class CpuRenderer {
  private readonly context: CanvasRenderingContext2D;
  private readonly sky = new CpuSky();
  private readonly meshCache = new WeakMap<THREE.BufferGeometry, MeshData>();
  private readonly viewProjection = new THREE.Matrix4();
  private readonly instance = new THREE.Matrix4();
  private readonly model = new THREE.Matrix4();
  private readonly viewModel = new THREE.Matrix4();
  private readonly cameraPoint = new THREE.Vector3();
  private readonly instanceTint = new THREE.Color();
  private readonly lights: THREE.PointLight[] = [];
  private readonly sprites: (THREE.Sprite | THREE.Points)[] = [];
  private pixels!: Uint32Array;
  private depth!: Float32Array;
  private image!: ImageData;
  private width = 0;
  private height = 0;
  private world = new Float32Array();
  private projected = new Float32Array();
  private readonly clipped = new Float32Array(20);
  private time = 0;
  private terrainShadows: ShadowMap | undefined;
  readonly info = { render: { calls: 0, triangles: 0 } };

  constructor(private readonly canvas: HTMLCanvasElement) {
    this.context = canvas.getContext('2d', { alpha: false })!;
  }

  setSize(width: number, height: number): void {
    const ratio = Math.min(1, Math.sqrt(211200 / (width * height)), 720 / Math.max(width, height));
    this.width = this.canvas.width = Math.max(2, Math.round(width * ratio));
    this.height = this.canvas.height = Math.max(2, Math.round(height * ratio));
    this.image = this.context.createImageData(this.width, this.height);
    this.pixels = new Uint32Array(this.image.data.buffer);
    this.depth = new Float32Array(this.width * this.height);
  }

  render(scene: THREE.Scene, camera: THREE.PerspectiveCamera, time: number): void {
    if (!this.width) return;
    this.time = time;
    scene.updateMatrixWorld();
    camera.updateMatrixWorld();
    this.viewProjection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
    this.info.render.calls = this.info.render.triangles = 0;
    this.lights.length = this.sprites.length = 0;
    this.sky.draw(this.pixels, this.depth, this.width, this.height, camera, time);
    scene.traverseVisible(object => {
      if (object instanceof THREE.PointLight && object.intensity > 0) this.lights.push(object);
      if (object instanceof THREE.Sprite || object instanceof THREE.Points) this.sprites.push(object);
    });
    scene.traverseVisible(object => {
      if (!(object instanceof THREE.Mesh)) return;
      const material = object.material;
      if (!(material instanceof THREE.MeshStandardMaterial || material instanceof THREE.MeshBasicMaterial) || !material.visible) return;
      if (object instanceof THREE.InstancedMesh) {
        this.instanceTint.setScalar(1);
        for (let i = 0; i < object.count; i++) {
          object.getMatrixAt(i, this.instance);
          this.model.multiplyMatrices(object.matrixWorld, this.instance);
          if (object.instanceColor) object.getColorAt(i, this.instanceTint);
          this.drawMesh(object.geometry, material, this.model, this.instanceTint);
        }
      } else {
        this.drawMesh(object.geometry, material, object.matrixWorld);
      }
    });
    this.context.putImageData(this.image, 0, 0);
    for (const object of this.sprites) {
      if (object instanceof THREE.Sprite) this.torch(object);
      else this.sparks(object);
    }
  }

  private meshData(geometry: THREE.BufferGeometry): MeshData {
    const cached = this.meshCache.get(geometry);
    if (cached) return cached;
    const data = {
      positions: geometry.getAttribute('position').array as Float32Array,
      indices: geometry.index?.array,
      colors: geometry.getAttribute('color')?.array as Float32Array | undefined,
      normals: geometry.getAttribute('normal')?.array as Float32Array | undefined,
      glow: geometry.getAttribute('litCell')?.array as Float32Array | undefined,
    };
    this.meshCache.set(geometry, data);
    return data;
  }

  private drawMesh(geometry: THREE.BufferGeometry, material: ColorMaterial, model: THREE.Matrix4, tint?: THREE.Color): void {
    const { positions, indices, colors, normals, glow } = this.meshData(geometry);
    const count = positions.length;
    if (this.world.length < count) {
      this.world = new Float32Array(count);
      this.projected = new Float32Array(count);
    }
    const w = this.world, s = this.projected, m = model.elements;
    const p = this.viewModel.multiplyMatrices(this.viewProjection, model).elements;
    const halfW = this.width * .5, halfH = this.height * .5;
    for (let i = 0; i < count; i += 3) {
      const x = positions[i]!, y = positions[i + 1]!, z = positions[i + 2]!;
      w[i] = m[0]! * x + m[4]! * y + m[8]! * z + m[12]!;
      w[i + 1] = m[1]! * x + m[5]! * y + m[9]! * z + m[13]!;
      w[i + 2] = m[2]! * x + m[6]! * y + m[10]! * z + m[14]!;
      s[i] = (p[0]! * x + p[4]! * y + p[8]! * z + p[12]!) * halfW;
      s[i + 1] = -(p[1]! * x + p[5]! * y + p[9]! * z + p[13]!) * halfH;
      s[i + 2] = p[3]! * x + p[7]! * y + p[11]! * z + p[15]!;
    }
    const mr = material.color.r * (tint?.r ?? 1), mg = material.color.g * (tint?.g ?? 1), mb = material.color.b * (tint?.b ?? 1);
    const emissive = material instanceof THREE.MeshStandardMaterial ? material.emissive : undefined;
    const emission = material instanceof THREE.MeshStandardMaterial ? material.emissiveIntensity : 0;
    const masonry: string | undefined = material.userData.masonry;
    const earth = material.userData.terrain === true;
    const smooth = material.userData.smoothArt === true;
    if (earth) this.terrainShadows = material.userData.contactShadows as ShadowMap | undefined;
    const lit = material instanceof THREE.MeshStandardMaterial;
    const bothSides = material.side === THREE.DoubleSide;
    this.info.render.calls++;
    const length = indices?.length ?? count / 3;
    for (let i = 0; i < length; i += 3) {
      const a = (indices?.[i] ?? i) * 3, b = (indices?.[i + 1] ?? i + 1) * 3, c = (indices?.[i + 2] ?? i + 2) * 3;
      const ad = s[a + 2]!, bd = s[b + 2]!, cd = s[c + 2]!;
      if (Math.max(ad, bd, cd) < near) continue;
      const ia = 1 / ad, ib = 1 / bd, ic = 1 / cd;
      const ax = s[a]! * ia + halfW, ay = s[a + 1]! * ia + halfH;
      const bx = s[b]! * ib + halfW, by = s[b + 1]! * ib + halfH;
      const cx = s[c]! * ic + halfW, cy = s[c + 1]! * ic + halfH;
      const clipped = Math.min(ad, bd, cd) < near;
      const winding = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
      if (!clipped && ((!bothSides && winding >= 0) || Math.abs(winding) < .055 ||
        Math.max(ax, bx, cx) < 0 || Math.min(ax, bx, cx) >= this.width ||
        Math.max(ay, by, cy) < 0 || Math.min(ay, by, cy) >= this.height)) continue;

      const x = (w[a]! + w[b]! + w[c]!) / 3, y = (w[a + 1]! + w[b + 1]! + w[c + 1]!) / 3;
      const z = (w[a + 2]! + w[b + 2]! + w[c + 2]!) / 3;
      const abx = w[b]! - w[a]!, aby = w[b + 1]! - w[a + 1]!, abz = w[b + 2]! - w[a + 2]!;
      const acx = w[c]! - w[a]!, acy = w[c + 1]! - w[a + 1]!, acz = w[c + 2]! - w[a + 2]!;
      let nx = aby * acz - abz * acy, ny = abz * acx - abx * acz, nz = abx * acy - aby * acx;
      if (smooth && normals) {
        const mx = normals[a]! + normals[b]! + normals[c]!;
        const my = normals[a + 1]! + normals[b + 1]! + normals[c + 1]!;
        const mz = normals[a + 2]! + normals[b + 2]! + normals[c + 2]!;
        nx = m[0]! * mx + m[4]! * my + m[8]! * mz;
        ny = m[1]! * mx + m[5]! * my + m[9]! * mz;
        nz = m[2]! * mx + m[6]! * my + m[10]! * mz;
      }
      const norm = 1 / (Math.sqrt(nx * nx + ny * ny + nz * nz) || 1);
      nx *= norm; ny *= norm; nz *= norm;
      if (bothSides && winding > 0 && !clipped) { nx = -nx; ny = -ny; nz = -nz; }
      const fog = material.fog ? Math.max(0, Math.min(.92, ((ad + bd + cd) / 3 - 23) * .0062)) : 0;
      let r = mr, g = mg, bl = mb;
      if (colors) {
        r *= (colors[a]! + colors[b]! + colors[c]!) / 3;
        g *= (colors[a + 1]! + colors[b + 1]! + colors[c + 1]!) / 3;
        bl *= (colors[a + 2]! + colors[b + 2]! + colors[c + 2]!) / 3;
      }
      const warmWall = Boolean(masonry && Math.abs(nz) > .68 && y < 8.2 && Math.abs(z) < 5);
      if (lit) {
        const underGate = y < 5 && Math.abs(x) < 3.1 ? 1 - Math.max(0, 1 - Math.abs(z) * .47) * .42 : 1;
        const ambient = (.36 + Math.max(0, ny) * .41) * underGate;
        const moon = Math.max(0, -.47 * nx + .72 * ny + .51 * nz) * .68;
        const dusk = Math.max(0, -.51 * nx + .33 * ny - .68 * nz) * .36;
        let torch = 0;
        for (const light of this.lights) {
          if (warmWall && light.distance < 9) continue;
          const offset = light.matrixWorld.elements;
          const lx = offset[12]! - x, ly = offset[13]! - y, lz = offset[14]! - z;
          const d2 = lx * lx + ly * ly + lz * lz;
          if (d2 > 30) continue;
          const angle = Math.max(.08, (nx * lx + ny * ly + nz * lz) / Math.sqrt(d2 + .1));
          torch += angle * light.intensity * .23 / (1 + d2 * 1.25);
        }
        const cellGlow = glow ? glow[a / 3]! * 2.1 : 0;
        r = r * (ambient + moon * .75 + dusk + torch + cellGlow) + emissive!.r * emission;
        g = g * (ambient * 1.02 + moon * .9 + dusk * .61 + torch * .51 + cellGlow) + emissive!.g * emission;
        bl = bl * (ambient * 1.25 + moon * 1.17 + dusk * .37 + torch * .23 + cellGlow) + emissive!.b * emission;
      }
      const red = channel(r) * (1 - fog) + 80 * fog;
      const green = channel(g) * (1 - fog) + 76 * fog;
      const blue = channel(bl) * (1 - fog) + 100 * fog;
      const uAxis = Math.abs(ny) > .65 || Math.abs(nx) <= Math.abs(nz) ? 0 : 2;
      const vAxis = Math.abs(ny) > .65 ? 2 : 1;
      const scaleU = earth ? 1 : masonry === 'roof' ? 2.7 : .96;
      const scaleV = earth ? 1 : masonry === 'roof' ? 1.92 : 2.13;
      const style = earth ? Surface.Earth : warmWall ? Surface.LitBricks : masonry ? Surface.Bricks : Surface.Flat;
      const fixtureDistance = Math.abs(z - (nz > 0 ? 2.86 : -2.86));
      const heat = warmWall ? 1.15 / (1 + fixtureDistance * fixtureDistance) : 0;
      const au = w[a + uAxis]! * scaleU, av = w[a + vAxis]! * scaleV;
      const bu = w[b + uAxis]! * scaleU, bv = w[b + vAxis]! * scaleV;
      const cu = w[c + uAxis]! * scaleU, cv = w[c + vAxis]! * scaleV;
      if (clipped) {
        this.clipTriangle(a, b, c, au, av, bu, bv, cu, cv, red, green, blue, style, heat);
      } else {
        this.raster(ax, ay, ia, au, av, bx, by, ib, bu, bv, cx, cy, ic, cu, cv, red, green, blue, style, heat);
      }
    }
  }

  private clipTriangle(a: number, b: number, c: number, au: number, av: number, bu: number, bv: number,
    cu: number, cv: number, red: number, green: number, blue: number, style: Surface, heat: number): void {
    const out = this.clipped, s = this.projected;
    let count = 0, old = c, oldU = cu, oldV = cv;
    for (let k = 0; k < 3; k++) {
      const n = k === 0 ? a : k === 1 ? b : c;
      const u = k === 0 ? au : k === 1 ? bu : cu, v = k === 0 ? av : k === 1 ? bv : cv;
      const from = s[old + 2]!, to = s[n + 2]!;
      if ((from >= near) !== (to >= near)) {
        const t = (near - from) / (to - from);
        out[count++] = (s[old]! + t * (s[n]! - s[old]!)) / near + this.width * .5;
        out[count++] = (s[old + 1]! + t * (s[n + 1]! - s[old + 1]!)) / near + this.height * .5;
        out[count++] = 1 / near; out[count++] = oldU + t * (u - oldU); out[count++] = oldV + t * (v - oldV);
      }
      if (to >= near) {
        out[count++] = s[n]! / to + this.width * .5; out[count++] = s[n + 1]! / to + this.height * .5;
        out[count++] = 1 / to; out[count++] = u; out[count++] = v;
      }
      old = n; oldU = u; oldV = v;
    }
    for (let i = 10; i < count; i += 5) {
      this.raster(out[0]!, out[1]!, out[2]!, out[3]!, out[4]!,
        out[i - 5]!, out[i - 4]!, out[i - 3]!, out[i - 2]!, out[i - 1]!,
        out[i]!, out[i + 1]!, out[i + 2]!, out[i + 3]!, out[i + 4]!, red, green, blue, style, heat);
    }
  }

  private raster(ax: number, ay: number, az: number, au: number, av: number,
    bx: number, by: number, bz: number, bu: number, bv: number,
    cx: number, cy: number, cz: number, cu: number, cv: number,
    red: number, green: number, blue: number, style: Surface, heat: number): void {
    const minX = Math.max(0, Math.ceil(Math.min(ax, bx, cx) - .5)), maxX = Math.min(this.width - 1, Math.floor(Math.max(ax, bx, cx) - .5));
    const minY = Math.max(0, Math.ceil(Math.min(ay, by, cy) - .5)), maxY = Math.min(this.height - 1, Math.floor(Math.max(ay, by, cy) - .5));
    if (minX > maxX || minY > maxY) return;
    const area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    if (Math.abs(area) < .055) return;
    this.info.render.triangles++;
    const ba = (cy - ay) / area, bb = (ax - cx) / area;
    const ca = (ay - by) / area, cb = (bx - ax) / area;
    const color = pack(red, green, blue), width = this.width;
    const shadows = this.terrainShadows;
    const u0 = az * au, u1 = bz * bu - u0, u2 = cz * cu - u0;
    const v0 = az * av, v1 = bz * bv - v0, v2 = cz * cv - v0;
    for (let y = minY; y <= maxY; y++) {
      let b = ba * (minX + .5 - ax) + bb * (y + .5 - ay);
      let c = ca * (minX + .5 - ax) + cb * (y + .5 - ay);
      let offset = y * width + minX;
      for (let x = minX; x <= maxX; x++, offset++, b += ba, c += ca) {
        if (b < -1e-7 || c < -1e-7 || b + c > 1.0000001) continue;
        const depth = az + b * (bz - az) + c * (cz - az);
        if (depth <= this.depth[offset]!) continue;
        this.depth[offset] = depth;
        if (style === Surface.Flat) {
          this.pixels[offset] = color;
          continue;
        }
        const v = (v0 + b * v1 + c * v2) / depth;
        const u = (u0 + b * u1 + c * u2) / depth;
        if (style === Surface.Earth) {
          const speckle = marbleHash(Math.floor(u * 21), Math.floor(v * 21), 16);
          const waves = marbleHash(Math.floor(u * 2.3), Math.floor(v * 2.5), 24);
          const baseX = Math.abs(u + .8) - 5.25, baseZ = v + .72;
          const contact = Math.max(0, 1 - (baseX * baseX + baseZ * baseZ) * .114);
          let occluded = 0;
          if (shadows) {
            const sx = Math.floor(u * shadows.detail + shadows.size * .5);
            const sz = Math.floor(v * shadows.detail + shadows.size * .5);
            if (sx >= 0 && sz >= 0 && sx < shadows.size && sz < shadows.size)
              occluded = shadows.pixels[sz * shadows.size + sx]! / 255;
          }
          const shade = (.81 + .17 * speckle + .1 * waves) * (1 - Math.max(occluded, contact * .5));
          this.pixels[offset] = pack(red * shade, green * shade, blue * shade);
          continue;
        }
        const row = Math.floor(v), staggered = u + (row & 1) * .5, col = Math.floor(staggered);
        const du = staggered - col, dv = v - row;
        const seam = Math.min(du, 1 - du, dv * .62, (1 - dv) * .62);
        const grain = marbleHash(Math.floor(u * 15), Math.floor(v * 13), 21);
        const stone = .90 + .18 * marbleHash(col, row, 51) + .075 * grain;
        const shade = stone * (.69 + .31 * Math.min(1, seam * 32));
        let ochre = 0;
        if (style === Surface.LitBricks) {
          const dx = Math.abs(u) - 2.38, dy = (v - 5.15) * .48;
          ochre = heat / (1 + (dx * dx + dy * dy) * .81);
        }
        this.pixels[offset] = pack(
          Math.min(255, (red + ochre * 65) * shade),
          Math.min(255, (green + ochre * 30) * shade),
          Math.min(255, (blue + ochre * 8) * shade),
        );
      }
    }
  }

  private effectAt(x: number, y: number, z: number): number {
    const p = this.viewProjection.elements;
    const w = p[3]! * x + p[7]! * y + p[11]! * z + p[15]!;
    if (w < near) return 0;
    const px = ((p[0]! * x + p[4]! * y + p[8]! * z + p[12]!) / w + 1) * this.width * .5;
    const py = (1 - (p[1]! * x + p[5]! * y + p[9]! * z + p[13]!) / w) * this.height * .5;
    if (px < 0 || py < 0 || px >= this.width || py >= this.height ||
      this.depth[(py | 0) * this.width + (px | 0)]! > 1 / (w - .11)) return 0;
    this.cameraPoint.set(px, py, w);
    return 1 / w;
  }

  private torch(sprite: THREE.Sprite): void {
    const pos = sprite.matrixWorld.elements;
    const depth = this.effectAt(pos[12]!, pos[13]!, pos[14]!);
    if (!depth) return;
    const { x, y } = this.cameraPoint;
    const ctx = this.context;
    const size = Math.max(1.4, this.height * .59 * depth);
    const bend = Math.sin(this.time * 9 + pos[12]!) * size * .25;
    const halo = ctx.createRadialGradient(x, y, size * .25, x, y, size * 4);
    halo.addColorStop(0, 'rgba(255,164,77,.39)');
    halo.addColorStop(.25, 'rgba(255,129,46,.19)');
    halo.addColorStop(1, 'rgba(255,88,18,0)');
    ctx.fillStyle = halo;
    ctx.fillRect(x - size * 4, y - size * 4, size * 8, size * 8);
    const flame = ctx.createLinearGradient(x, y + size, x + bend, y - size * 1.5);
    flame.addColorStop(0, '#ffd282'); flame.addColorStop(.32, '#fff0bd'); flame.addColorStop(.8, '#f59438'); flame.addColorStop(1, '#d75d24');
    ctx.fillStyle = flame;
    ctx.beginPath();
    ctx.moveTo(x, y + size);
    ctx.bezierCurveTo(x - size * 1.05, y + size * .55, x - size * .32, y - size * .66, x + bend, y - size * 1.52);
    ctx.bezierCurveTo(x + size * .23, y - size * .60, x + size * .93, y + size * .35, x, y + size);
    ctx.fill();
  }

  private sparks(points: THREE.Points): void {
    const colors = points.material;
    if (!(colors instanceof THREE.PointsMaterial)) return;
    const positions = points.geometry.getAttribute('position');
    const ctx = this.context;
    ctx.fillStyle = `rgba(255,175,84,${colors.opacity})`;
    for (let i = 0; i < positions.count; i++) {
      const depth = this.effectAt(positions.getX(i), positions.getY(i), positions.getZ(i));
      if (!depth) continue;
      const size = Math.max(1, this.height * .085 * depth);
      ctx.fillRect(this.cameraPoint.x, this.cameraPoint.y, size, size);
    }
  }

  dispose(): void {
    this.width = this.height = 0;
  }
}
