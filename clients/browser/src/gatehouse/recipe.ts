import * as THREE from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

export type Surface = 'stone' | 'trim' | 'roof' | 'iron' | 'cloth' | 'gold' | 'glass';
type Point = [number, number, number];
type Shape =
  | { kind: 'box'; center: Point; size: Point }
  | { kind: 'section'; center: Point; bottom: number; top: number; height: number; sides: number }
  | { kind: 'gate'; width: number; height: number; depth: number; radius: number; spring: number }
  | { kind: 'arch'; z: number; depth: number; radius: number; outer: number; spring: number; from: number; to: number };

export interface Part { shape: Shape; surface: Surface }
export interface Design {
  name: string;
  colors: Record<Surface, number>;
  towerSides: number;
  height: number;
  radius: number;
  crown: 'crenels' | 'roof' | 'spire';
}

export const designs: Design[] = [
  {
    name: 'Amber Bastion', towerSides: 12, height: 8.9, radius: 2.48, crown: 'crenels',
    colors: { stone: 0x8a694e, trim: 0xd0a885, roof: 0x63433e, iron: 0x433127, cloth: 0x782824, gold: 0xdba95a, glass: 0xffaa56 },
  },
  {
    name: 'Slate Citadel', towerSides: 4, height: 10.5, radius: 3.03, crown: 'roof',
    colors: { stone: 0x5e686b, trim: 0x9d9a8c, roof: 0x303946, iron: 0x3e3e3d, cloth: 0x244c71, gold: 0xb8c9c2, glass: 0xffb766 },
  },
  {
    name: 'Verdigris Keep', towerSides: 8, height: 9.6, radius: 2.65, crown: 'spire',
    colors: { stone: 0x858478, trim: 0xcbb795, roof: 0x3e7d72, iron: 0x393d37, cloth: 0x27685b, gold: 0xe5bc72, glass: 0xffab58 },
  },
];

export const gateRadius = 1.85;
export const gateSpring = 3.15;
export const torchSites: Point[] = [[-2.48, 2.1, 2.46], [2.48, 2.1, 2.46], [-2.48, 2.1, -2.46], [2.48, 2.1, -2.46]];

export function buildRecipe(design: Design): Part[] {
  const parts: Part[] = [];
  const box = (surface: Surface, x: number, y: number, z: number, w: number, h: number, d: number) =>
    parts.push({ surface, shape: { kind: 'box', center: [x, y, z], size: [w, h, d] } });
  const section = (surface: Surface, x: number, y: number, z: number, bottom: number, top: number, height: number, sides = design.towerSides) =>
    parts.push({ surface, shape: { kind: 'section', center: [x, y + height * .5, z], bottom, top, height, sides } });
  const hallHeight = design.crown === 'roof' ? 7.85 : 7.1;
  parts.push({ surface: 'stone', shape: { kind: 'gate', width: 10.4, height: hallHeight, depth: 3.7, radius: gateRadius, spring: gateSpring } });
  for (const facade of [-1, 1]) {
    const z = facade * 1.91;
    box('trim', 0, 5.8, z, 9.4, .22, .31);
    box('trim', 0, hallHeight - .22, z, 10, .21, .47);
    box('roof', 0, hallHeight + .03, z, 10.2, .3, .52);
    for (let i = -4; i <= 4; i++) box('trim', i * 1.02, hallHeight + .42, z, .52, .72, .51);
    const count = 13;
    for (let i = 0; i < count; i++) {
      parts.push({ surface: i === 6 ? 'gold' : 'trim', shape: {
        kind: 'arch', z: facade * 1.98, depth: .36, radius: gateRadius, outer: gateRadius + (i === 6 ? .46 : .34),
        spring: gateSpring, from: i * Math.PI / count + .013, to: (i + 1) * Math.PI / count - .013,
      } });
    }
    for (const sign of [-1, 1]) {
      const x = sign * (gateRadius + .17);
      for (let i = 0; i < 6; i++) box('trim', x, (i + .5) * gateSpring / 6, facade * 1.98, .34, .485, .36);
      for (let i = 0; i < 3; i++) box('trim', sign * (3.08 + i * .48), hallHeight - .63, z, .22, .54, .34);
    }
  }
  for (const side of [-1, 1]) {
    const x = side * 5.48, r = design.radius, h = design.height;
    section('stone', x, 0, 0, r * 1.11, r, 1.4);
    section('stone', x, 1.35, 0, r, r * .96, h - 1.35);
    section('trim', x, .22, 0, r * 1.13, r * 1.12, .3);
    section('trim', x, 1.35, 0, r * 1.04, r * 1.025, .23);
    section('trim', x, h - .54, 0, r * .97, r * 1.065, .35);
    section('roof', x, h - .19, 0, r * 1.08, r * 1.08, .27);
    const face = r * .971 * Math.cos(Math.PI / design.towerSides);
    for (const facade of [-1, 1]) {
      const z = facade * (face + .05);
      box('trim', x, h * .58, z, .82, 1.62, .20);
      box('iron', x, h * .58, z + facade * .11, .53, 1.31, .13);
      box('glass', x, h * .58, z + facade * .18, .35, 1.11, .048);
      box('iron', x, h * .58, z + facade * .21, .38, .065, .044);
      box('trim', x, h * .58 - .85, z, .94, .17, .43);
      const bannerY = h * .35;
      box('iron', x, bannerY + .97, z + facade * .30, 1.55, .12, .15);
      box('cloth', x, bannerY, z + facade * .31, 1.11, 1.86, .14);
      box('gold', x, bannerY - .73, z + facade * .385, 1.11, .12, .045);
      box('gold', x, bannerY + .10, z + facade * .385, .12, .72, .045);
      box('gold', x, bannerY + .10, z + facade * .385, .62, .12, .045);
    }
    if (design.crown === 'crenels') {
      for (let i = 0; i < 10; i++) {
        const a = i * Math.PI / 5;
        const tx = x + Math.sin(a) * r * .8, tz = Math.cos(a) * r * .8;
        box('stone', tx, h + .44, tz, .72, .85, .72);
        box('trim', tx, h + .89, tz, .82, .17, .82);
      }
    } else {
      const height = design.crown === 'spire' ? 3.8 : 2.15;
      section('roof', x, h + .05, 0, r * 1.15, r * .71, height * .46);
      section('roof', x, h + .05 + height * .46, 0, r * .71, r * .13, height * .54);
      section('trim', x, h + .12, 0, r * 1.16, r * 1.13, .14);
      section('gold', x, h + height, 0, r * .18, .10, .37, 8);
      section('gold', x, h + height + .35, 0, .12, 0, .49, 8);
    }
  }
  return parts;
}

function geometryFor(shape: Shape): THREE.BufferGeometry {
  if (shape.kind === 'box') return new THREE.BoxGeometry(...shape.size).translate(...shape.center);
  if (shape.kind === 'section') {
    return new THREE.CylinderGeometry(shape.top, shape.bottom, shape.height, shape.sides, 1, false, Math.PI / shape.sides)
      .translate(...shape.center);
  }
  const path = new THREE.Shape();
  if (shape.kind === 'gate') {
    const { width, height, radius, spring, depth } = shape, edge = width / 2;
    path.moveTo(-edge, 0);
    path.lineTo(-radius, 0);
    path.lineTo(-radius, spring);
    path.absarc(0, spring, radius, Math.PI, 0, true);
    path.lineTo(radius, 0);
    path.lineTo(edge, 0);
    path.lineTo(edge, height);
    path.lineTo(-edge, height);
    path.closePath();
    return new THREE.ExtrudeGeometry(path, { depth, bevelEnabled: false, curveSegments: 26 }).translate(0, 0, -depth / 2);
  }
  const { from, to, outer, radius, spring, depth, z } = shape;
  path.moveTo(Math.cos(from) * outer, spring + Math.sin(from) * outer);
  path.absarc(0, spring, outer, from, to, false);
  path.lineTo(Math.cos(to) * radius, spring + Math.sin(to) * radius);
  path.absarc(0, spring, radius, to, from, true);
  path.closePath();
  return new THREE.ExtrudeGeometry(path, { depth, bevelEnabled: false, curveSegments: 4 }).translate(0, 0, z - depth / 2);
}

export function containsPart({ shape }: Part, x: number, y: number, z: number): boolean {
  if (shape.kind === 'box') {
    return Math.abs(x - shape.center[0]) <= shape.size[0] / 2 &&
      Math.abs(y - shape.center[1]) <= shape.size[1] / 2 && Math.abs(z - shape.center[2]) <= shape.size[2] / 2;
  }
  if (shape.kind === 'section') {
    const t = (y - shape.center[1]) / shape.height + .5;
    if (t < 0 || t > 1) return false;
    const dx = x - shape.center[0], dz = z - shape.center[2];
    const sector = 2 * Math.PI / shape.sides;
    const angle = Math.atan2(dx, dz);
    const normal = Math.round(angle / sector) * sector;
    const apothem = THREE.MathUtils.lerp(shape.bottom, shape.top, t) * Math.cos(sector / 2);
    return dx * Math.sin(normal) + dz * Math.cos(normal) <= apothem;
  }
  if (shape.kind === 'gate') {
    if (y < 0 || y > shape.height || Math.abs(x) > shape.width / 2 || Math.abs(z) > shape.depth / 2) return false;
    const rise = Math.max(0, y - shape.spring);
    return x * x + rise * rise >= shape.radius * shape.radius;
  }
  if (Math.abs(z - shape.z) > shape.depth / 2 || y < shape.spring) return false;
  const distance = Math.hypot(x, y - shape.spring);
  if (distance < shape.radius || distance > shape.outer) return false;
  const angle = Math.atan2(y - shape.spring, x);
  return angle >= shape.from && angle <= shape.to;
}

export function marbleHash(x: number, y: number, z: number): number {
  const h = Math.imul(x + 61, 374761393) ^ Math.imul(y + 97, 668265263) ^ Math.imul(z + 17, 1274126177);
  return ((Math.imul(h ^ (h >>> 13), 1274126177) ^ (h >>> 15)) >>> 0) / 4294967296;
}

export function makeSurface(color: number, surface: Surface): THREE.MeshStandardMaterial {
  const material = new THREE.MeshStandardMaterial({
    color, roughness: surface === 'roof' ? .56 : .84,
    metalness: surface === 'roof' ? .22 : surface === 'gold' ? .40 : 0,
    emissive: surface === 'glass' ? color : 0, emissiveIntensity: surface === 'glass' ? 2.2 : 0,
  });
  if (surface !== 'stone' && surface !== 'roof' && surface !== 'trim') return material;
  material.userData.masonry = surface;
  material.onBeforeCompile = program => {
    program.vertexShader = 'varying vec3 masonryPosition,masonryNormal;\n' + program.vertexShader.replace('#include <begin_vertex>',
      '#include <begin_vertex>\nmasonryPosition=position; masonryNormal=normal;');
    program.fragmentShader = `varying vec3 masonryPosition,masonryNormal;
      float speckle(vec2 p){vec3 a=fract(vec3(p.xyx)*.1031);a+=dot(a,a.yzx+33.33);return fract((a.x+a.y)*a.z);}
      float grain(vec2 p){vec2 f=fract(p),i=floor(p);f=f*f*(3.-2.*f);
        return mix(mix(speckle(i),speckle(i+vec2(1,0)),f.x),mix(speckle(i+vec2(0,1)),speckle(i+1.),f.x),f.y);}
      ` + program.fragmentShader.replace('#include <map_fragment>', `
      vec3 n=normalize(masonryNormal),p=masonryPosition;
      vec2 wall=vec2(abs(n.x)>abs(n.z)?p.z:p.x,p.y), uv=abs(n.y)>.65?p.xz:wall;
      vec2 size=${surface === 'roof' ? 'vec2(.37,.52)' : 'vec2(1.04,.47)'};
      vec2 row=uv/size; row.x+=mod(floor(row.y),2.)*.5;
      vec2 cell=floor(row), lo=fract(row), space=min(lo,1.-lo)*size;
      float seam=min(space.x,space.y), aa=clamp(fwidth(seam),.004,.04);
      float joint=1.-smoothstep(.015-aa,.048+aa,seam);
      float noise=grain(uv*19.)*.09+grain(uv*5.3)*.11+grain(uv*.98)*.22;
      float mottled=.70+noise+speckle(cell)*.20;
      float grime=mix(.58,1.,smoothstep(.05,1.7,p.y));
      diffuseColor.rgb*=mottled*grime*mix(1.,${surface === 'trim' ? '.84' : '.56'},joint);
      `);
  };
  material.customProgramCacheKey = () => 'gatehouse/' + surface;
  return material;
}

export function smoothGatehouse(parts: readonly Part[], design: Design): THREE.Group {
  const groups = new Map<Surface, THREE.BufferGeometry[]>();
  for (const part of parts) {
    const raw = geometryFor(part.shape);
    const geometry = raw.index ? raw.toNonIndexed() : raw;
    if (geometry !== raw) raw.dispose();
    const group = groups.get(part.surface) ?? [];
    group.push(geometry);
    groups.set(part.surface, group);
  }
  const root = new THREE.Group();
  for (const [surface, geometries] of groups) {
    const mesh = new THREE.Mesh(mergeGeometries(geometries), makeSurface(design.colors[surface], surface));
    for (const geometry of geometries) geometry.dispose();
    mesh.castShadow = surface !== 'glass';
    mesh.receiveShadow = true;
    root.add(mesh);
  }
  return root;
}
