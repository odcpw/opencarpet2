import assert from 'node:assert/strict';
import test from 'node:test';
import { PerspectiveCamera, Vector3 } from 'three';
import { WorldFrameMotion, REPAINTED_SPRITE_RANGE, admitsLandscapeSprite, interpolateWorldSprite, landscapeSpritePixelMode, applySourceProjection, admitsReflection, admitsSprite, assetBytes, blocksShadowMaterial, buildShadowSprite, decodeTerrain, decodeWorldFrame, mapScreenToHudPoint, orderReflectionRows, outdoorPainterRanks, projectWorldLabelAnchor, reflectiveMaterial, sourceProjection, sourceViewportRect, splitWorldPublication, terrainHeight, wrappedDelta, TmapDrawGate, TmapPixelState, type TerrainPlanes, type TmapDraw, type WorldSprite } from '../src/original-world-data.ts';

test('bundled world publication splits three byte ranges and rejects a mismatched extent', () => {
  const packet = new ArrayBuffer(22);
  const header = new DataView(packet);
  header.setUint32(0, 0x3142434d, true);
  header.setUint32(4, 1, true);
  header.setUint32(8, 2, true);
  header.setUint32(12, 3, true);
  new Uint8Array(packet, 16).set([1, 2, 3, 4, 5, 6]);
  const { frame, state, observation } = splitWorldPublication(packet);
  assert.deepEqual([...frame], [1]);
  assert.deepEqual([...state], [2, 3]);
  assert.deepEqual([...observation], [4, 5, 6]);
  assert.throws(() => splitWorldPublication(packet.slice(0, 21)));
  header.setUint32(8, 0, true);
  assert.throws(() => splitWorldPublication(packet));
});

test('primary and reflected terrain follow source cell admission and reflection order', () => {
  const sine = new DataView(new ArrayBuffer(2048 * 4)); sine.setInt32(512 * 4, 65536, true);
  const types = new Uint8Array(65536).fill(1);
  const actorCell = 212 * 256 + 118, ownerCell = 213 * 256 + 118;
  const camera = {x: 30345, y: 55440, yaw: 0};
  const ranks = outdoorPainterRanks(camera, sine, types);
  const terrainRank = (cell: number) => ranks.terrain[cell * 4]! + 256 * ranks.terrain[cell * 4 + 1]! + 65536 * ranks.terrain[cell * 4 + 2]!;
  assert.equal(terrainRank(ownerCell) + 1, ranks.actors[actorCell], 'actor follows its source terrain owner');
  assert.ok(terrainRank(actorCell) < ranks.actors[actorCell], 'earlier terrain stays behind this actor');
  assert.equal(ranks.actors[0], 0, 'unvisited cells admit no reflected actors');
  const inner = (197 * 256 + 118) * 4 + 3, outer = (196 * 256 + 118) * 4 + 3;
  assert.equal(ranks.terrain[inner], 255, 'all corners of the primary quad are inside source range');
  assert.equal(ranks.terrain[outer], 0, 'a primary quad with a far corner beyond 5120 source units is rejected');
  types[ownerCell] = 0;
  const empty = outdoorPainterRanks(camera, sine, types);
  assert.equal(empty.terrain[ownerCell * 4], 0);
  assert.equal(empty.terrain[ownerCell * 4 + 1], 0);
  assert.equal(empty.terrain[ownerCell * 4 + 2], 0);
  assert.equal(empty.terrain[ownerCell * 4 + 3], 255, 'water remains admitted in the primary pass');
  assert.equal(empty.actors[actorCell], ranks.actors[actorCell], 'zero terrain selector does not suppress the actor chain');
  const moved = outdoorPainterRanks({ x: camera.x, y: camera.y + 6000, yaw: 0 }, sine, types, empty.terrain, empty.actors);
  assert.equal(moved.terrain[ownerCell * 4 + 3], 0, 'reused ranks clear primary quads left behind');
});

test('native TMAP images replace shared selector pixels and restore the owner base', () => {
  const pixels = new TmapPixelState([{selector: 14, pixels: Uint8Array.of(1, 2, 3, 4)},
    {selector: 19, pixels: Uint8Array.of(5, 6)}]);
  const writes: {selector: number; pixels: number[]}[] = [];
  const upload = (selector: number, bytes: Uint8Array) => writes.push({selector, pixels: [...bytes]});
  pixels.apply([{selector: 14, pixels: 'CQgHBg=='}], upload);
  assert.deepEqual(writes, [{selector: 14, pixels: [9, 8, 7, 6]}]);
  pixels.apply([{selector: 14, pixels: 'CQgHBg=='}], upload);
  assert.equal(writes.length, 1, 'repeated reads do not reupload unchanged selector pixels');
  assert.throws(() => pixels.apply([{selector: 19, pixels: 'CQg='}, {selector: 99, pixels: 'AQ=='}], upload), /Invalid native TMAP/);
  assert.throws(() => pixels.apply([{selector: 14, pixels: 'AQ=='}], upload), /Invalid native TMAP/);
  assert.throws(() => pixels.apply([{selector: 14, pixels: 'CQgHBg=='}, {selector: 14, pixels: 'CQgHBg=='}], upload), /Invalid native TMAP/);
  assert.equal(writes.length, 1, 'malformed batches cannot partially mutate the atlas');
  pixels.apply([], upload);
  assert.deepEqual(writes[1], {selector: 14, pixels: [1, 2, 3, 4]});
  pixels.apply([{selector: 19, pixels: 'CQg='}], upload);
  pixels.apply(undefined, upload);
  assert.deepEqual(writes.slice(2), [{selector: 19, pixels: [9, 8]}, {selector: 19, pixels: [5, 6]}]);
});

test('resident TMAPs follow changed bytes, rejected publications and evictions independently', () => {
  const base = new Uint8Array(256);
  const images = new TmapPixelState([{selector: 3, pixels: base}, {selector: 4, pixels: base}]);
  const ramp = Uint8Array.from(base, (_, i) => i);
  const encoded = btoa(String.fromCharCode(...ramp));
  const a = { selector: 3, pixels: encoded }, b = { selector: 4, pixels: encoded };
  const writes: [number, Uint8Array][] = [];
  const upload = (selector: number, data: Uint8Array) => writes.push([selector, data.slice()]);
  images.apply([a, b], upload);
  assert.deepEqual(writes, [[3, ramp], [4, ramp]]);
  writes.length = 0;
  const changed = ramp.slice();
  changed[255] = 128;
  b.pixels = btoa(String.fromCharCode(...changed));
  images.apply([b, a], upload);
  assert.deepEqual(writes, [[4, changed]]);
  writes.length = 0;
  // The same decoded bytes with non-zero padding bits are not canonical.
  assert.throws(() => images.apply([a, { ...b, pixels: b.pixels.slice(0, -3) + 'B==' }], upload), /Invalid native TMAP/);
  images.apply([a, b], upload);
  assert.deepEqual(writes, []);
  images.apply([b], upload);
  images.apply([b, a], upload);
  assert.deepEqual(writes, [[3, base], [3, ramp]]);
});

test('draw feedback is sorted, deduplicated and bound to the submitted native tick', () => {
  const gate = new TmapDrawGate(), draws: TmapDraw[] = [];
  const frame = {runtimeGeneration: 3n, sessionGeneration: 4n, tick: 5n, sequence: 9n};
  const emit = (draw: TmapDraw) => draws.push(draw);
  gate.publish(frame, 321, new Set(), emit);
  gate.publish(frame, 321, new Set(), emit);
  gate.publish(frame, 321, new Set([19, 14, 19]), emit);
  gate.publish(frame, 999, new Set([14]), emit);
  gate.publish({...frame, sequence: 10n}, 321, new Set([14, 20]), emit);
  gate.publish(frame, 321, new Set([20]), emit);
  gate.publish({...frame, tick: 6n}, 322, new Set([14]), emit);
  gate.publish({...frame, sessionGeneration: 5n}, 323, new Set([19]), emit);
  assert.deepEqual(draws, [{...frame, yaw: 321, selectors: []},
    {...frame, yaw: 321, selectors: [14, 19]},
    {...frame, sequence: 10n, yaw: 321, selectors: [20]},
    {...frame, tick: 6n, yaw: 322, selectors: [14]},
    {...frame, sessionGeneration: 5n, yaw: 323, selectors: [19]}]);
});

function packet(): Uint8Array {
  const bytes = new Uint8Array(832 + 64), v = new DataView(bytes.buffer);
  v.setUint32(0, 0x3157434d, true); v.setUint16(4, 1, true); v.setUint16(6, 64, true);
  v.setBigUint64(8, 9007199254740993n, true); v.setBigUint64(16, 4n, true);
  v.setBigUint64(24, 42n, true); v.setBigUint64(32, 56n, true); v.setBigUint64(40, 2n, true);
  v.setUint32(48, 1, true); v.setUint32(52, 64, true); v.setUint32(56, 1, true);
  v.setUint32(832, 2, true); v.setUint32(836, 64, true); v.setBigUint64(840, 4n, true); v.setBigUint64(848, 42n, true);
  v.setUint16(864, 153, true); v.setUint16(866, 150, true); v.setUint16(872, 32, true); v.setUint16(874, 65000, true);
  return bytes;
}
test('world packet owns its bytes, preserves u64 identity and rejects stale/native ABI rows', () => {
  const bytes = packet(), frame = decodeWorldFrame(bytes);
  assert.equal(frame.runtimeGeneration, 9007199254740993n); assert.equal(frame.sprites[0]!.selector, 153);
  bytes[64] = 155; assert.equal(frame.palette[0], 0);
  assert.throws(() => decodeWorldFrame(bytes.subarray(1)), /packet|contract/);
  new DataView(bytes.buffer).setBigUint64(848, 41n, true);
  assert.throws(() => decodeWorldFrame(bytes), /Stale/);
  new DataView(bytes.buffer).setBigUint64(848, 42n, true); new DataView(bytes.buffer).setUint32(48, 65535, true);
  assert.throws(() => decodeWorldFrame(bytes), /contract/);
});
test('source sprite admission excludes behind-camera, far and off-chain smoke while retaining wrapped neighbours', () => {
  const row = { ...decodeWorldFrame(packet()).sprites[0]!, x: 1000, y: 900, drawOrder: 0, depthAdjustment: 0 } as WorldSprite;
  const eye = { x: 1000, y: 1000, yaw: 0 };
  assert.equal(admitsSprite(row, eye), true);
  assert.equal(admitsSprite({ ...row, y: 1100 }, eye), false);
  assert.equal(admitsSprite({ ...row, y: 65000 }, { ...eye, y: 100 }), true);
  assert.equal(admitsSprite({ ...row, y: 1000 - 5120 }, eye), false);
  assert.equal(admitsSprite({ ...row, drawOrder: 0xffffffff }, eye), false);
  // The observed oversized smoke regression: these source positions are behind
  // the live player, despite lying inside the old 128 renderer-unit radius.
  assert.equal(admitsSprite({ ...row, x: 20204, y: 56750 }, { x: 22387, y: 49108, yaw: 114 }), false);
  assert.equal(wrappedDelta(2, 1022), 4);
});
test('reflection uses source material, eye and current actor admission', () => {
  const row = { ...decodeWorldFrame(packet()).sprites[0]!, entity: 51, x: 1000, y: 900, drawOrder: 0, controlFlags: 0 };
  const eye = { x: 1000, y: 1000, z: 128, yaw: 0 };
  assert.equal(admitsReflection(row, eye, true), true);
  assert.equal(admitsReflection(row, eye, false), false);
  assert.equal(admitsReflection(row, { ...eye, z: 4096 }, true), false);
  assert.equal(admitsReflection({ ...row, controlFlags: 0x20 }, eye, true), false);
  assert.equal(admitsReflection({ ...row, entity: 1000 }, eye, true), false);
  assert.equal(admitsReflection({ ...row, drawOrder: 0xffffffff }, eye, true), false);
  assert.equal(reflectiveMaterial(35), true); assert.equal(reflectiveMaterial(127), true);
  assert.equal(reflectiveMaterial(34), false); assert.equal(reflectiveMaterial(128), false);
  const first = { ...row, entity: 52, x: 1023, y: 990, drawOrder: 0 };
  const second = { ...row, entity: 53, x: 900, y: 800, drawOrder: 1 };
  assert.deepEqual(orderReflectionRows([second, first], eye).map(x => x.entity), [52, 53]);
});
test('source pitch offsets the projection without tilting either viewport', () => {
  const flat = sourceProjection(128, 0, 0, false), pitched = sourceProjection(128, 11, 0, false);
  assert.deepEqual(flat, { x: 328 / 320, y: 328 / 200, offsetX: 0, offsetY: -0 });
  assert.equal(pitched.x, flat.x); assert.equal(pitched.y, flat.y);
  assert.equal(pitched.offsetY, -26 / 200);
  const map = sourceProjection(128, 11, 0, true);
  assert.deepEqual(map, { x: 206 / 128, y: 206 / 200, offsetX: 0, offsetY: -10 / 200 });
});
test('coast and ridge keep the native vanishing point across both enhanced draw distances', () => {
  for (const [pitch, roll, yaw, offset] of [[42, 0, 0, 52], [56, 3, 316, 70]]) {
    const angle = yaw * Math.PI / 1024;
    const horizon = new Vector3(Math.sin(angle), 0, -Math.cos(angle));
    for (const far of [240, 900]) {
      const camera = new PerspectiveCamera(60, 16 / 9, .15, far);
      applySourceProjection(camera, 128, yaw, pitch, roll, false, 40, 16 / 9);
      const projected = horizon.clone().multiplyScalar(100).project(camera);
      const y = (1 - projected.y) * 360;
      assert.ok(Math.abs(y - (360 - offset * 3.6 * Math.cos(roll * Math.PI / 1024))) < 1e-8);
      assert.ok(projected.clone().unproject(camera).distanceTo(horizon.clone().multiplyScalar(100)) < 1e-8);
    }
  }
});
test('terrain copies are bounded and source diagonal interpolation wraps at map edges', () => {
  const data = new Uint8Array(327680), planes = decodeTerrain(data);
  data[65536] = 255; assert.equal(planes.heights[0], 0);
  assert.throws(() => decodeTerrain(data.subarray(0, -1)), /Incomplete/);
  planes.heights[0] = 0; planes.heights[1] = 40; planes.heights[256] = 80; planes.heights[257] = 120;
  assert.equal(terrainHeight(planes, 1, 2), 25);
  assert.equal(terrainHeight(planes, 1025, 1026), 25);
  assert.throws(() => assetBytes(data, { offset: 10, length: -1 }), /range/);
  assert.throws(() => assetBytes(data, { offset: data.length, length: 1 }), /range/);
});

test('world label projection anchors visible sprites and shifts cleanly in split map', () => {
  const sprite = {
    entity: 344, source: 1, renderParameter: 0, baseTmap: 10, selector: 10, height: 128, mode: 1,
    orientation: 0, mirrored: false, x: 1000, y: 400, z: 200, yaw: 0, pixelMode: 1, ownerColor: 1,
    brightness: 0, drawOrder: 1, controlFlags: 0, depthAdjustment: 0,
  };
  const cam = { x: 1000, y: 1000, z: 328, yaw: 0, pitch: 0, roll: 0 };
  const center = projectWorldLabelAnchor(sprite, cam, 256, false);
  assert.ok(center !== null);
  assert.ok(Math.abs(center!.x - 320) < 1e-6, 'directly ahead sprite centers horizontally');
  assert.ok(Math.abs(center!.y - 240) < 1e-6, 'sprite top at eye height centers vertically');
  const split = projectWorldLabelAnchor(sprite, cam, 256, true);
  assert.ok(split !== null);
  assert.ok(Math.abs(split!.x - (640 - 640 * 0.4 + 640 * 0.2)) < 1e-6, 'split map centers in right 40% viewport');
  assert.equal(projectWorldLabelAnchor({ ...sprite, y: 1600 }, cam, 256, false), null, 'behind camera returns null');
  // Toroidal map wrap across 65536 boundary.
  const wrapped = projectWorldLabelAnchor({ ...sprite, y: 65000 }, { ...cam, y: 100 }, 256, false);
  assert.ok(wrapped !== null && Math.abs(wrapped.x - 320) < 1e-6);
  // Reduced viewport keeps centered sprite centered and scales offset labels inward.
  const offsetSprite = { ...sprite, x: 1128 };
  const fullOffset = projectWorldLabelAnchor(offsetSprite, cam, 256, false, 40)!;
  const halfOffset = projectWorldLabelAnchor(offsetSprite, cam, 256, false, 20)!;
  assert.ok(Math.abs((halfOffset.x - 320) - (fullOffset.x - 320) * 0.5) < 1, 'half viewport scales horizontal offset by ~0.5');
});

test('sourceViewportRect maps 16..=40 centered rectangles and split map right pane', () => {
  assert.deepEqual(sourceViewportRect(640, 480, 40, false), { x: 0, y: 0, width: 640, height: 480 });
  assert.deepEqual(sourceViewportRect(640, 480, 20, false), { x: 160, y: 120, width: 320, height: 240 });
  assert.deepEqual(sourceViewportRect(640, 480, 16, false), { x: 192, y: 144, width: 256, height: 192 });
  assert.deepEqual(sourceViewportRect(640, 480, 5, false), { x: 192, y: 144, width: 256, height: 192 }, 'clamps below 16');
  assert.deepEqual(sourceViewportRect(640, 480, 99, false), { x: 0, y: 0, width: 640, height: 480 }, 'clamps above 40');
  assert.deepEqual(sourceViewportRect(640, 480, 20, true), { x: 384, y: 0, width: 256, height: 480 }, 'split map overrides reduced viewport');
  const fullProj = sourceProjection(128, 0, 0, false, 40);
  const halfProj = sourceProjection(128, 0, 0, false, 20);
  assert.ok(Math.abs(fullProj.x - halfProj.x) < 0.02, 'reduced viewport retains source FOV ratio');
});

test('buildShadowSprite computes source ground shadow brightness and excludes blocked materials/flags', () => {
  assert.equal(blocksShadowMaterial(8), true);
  assert.equal(blocksShadowMaterial(25), true);
  assert.equal(blocksShadowMaterial(1), false);
  const planes: TerrainPlanes = {
    types: new Uint8Array(65536).fill(1),
    heights: new Uint8Array(65536).fill(10),
    shades: new Uint8Array(65536),
    angles: new Uint8Array(65536),
    secondary: new Uint8Array(65536),
  };
  const base: WorldSprite = {
    entity: 50, source: 1, renderParameter: 1, baseTmap: 10, selector: 10, height: 128, mode: 0,
    orientation: 0, mirrored: false, x: 512, y: 512, z: 600, yaw: 0, pixelMode: 1, ownerColor: 0,
    brightness: 0x1000, drawOrder: 1, controlFlags: 0, depthAdjustment: 0,
  };
  const dayShadow = buildShadowSprite(base, planes, 0)!;
  assert.equal(dayShadow.pixelMode, 8);
  assert.equal(dayShadow.z, 322);
  assert.equal(dayShadow.brightness, 0x2400);
  const nightShadow = buildShadowSprite(base, planes, 1)!;
  assert.equal(nightShadow.brightness, 0x1c00);
  assert.equal(buildShadowSprite({ ...base, z: 320 }, planes, 0), null, 'grounded sprite skips shadow');
  assert.equal(buildShadowSprite({ ...base, pixelMode: 2 }, planes, 0), null, 'translucent sprite skips shadow');
  assert.equal(buildShadowSprite({ ...base, controlFlags: 0x0800_0000 }, planes, 0), null, 'no-shadow flag skips shadow');
  planes.types[(2 << 8) | 2] = 10;
  assert.equal(buildShadowSprite(base, planes, 0), null, 'water/lava tile blocks shadow');
});

test('mapScreenToHudPoint preserves continuous top HUD 0..360 and pinned bottom bar across aspect ratios', () => {
  const approx = (actual: number, expected: number, msg: string) =>
    assert.ok(Math.abs(actual - expected) < 1e-6, `${msg}: got ${actual}, expected ${expected}`);

  // Widescreen 1920x1080: centered 1440x1080 4:3 HUD box (left=240..1680)
  const wide = { left: 0, top: 0, width: 1920, height: 1080 };
  assert.deepEqual(mapScreenToHudPoint(100, 540, wide, false), [-1, -1], 'left letterbox pillar is outside HUD');
  assert.deepEqual(mapScreenToHudPoint(1800, 540, wide, false), [-1, -1], 'right letterbox pillar is outside HUD');
  const [wx, wy] = mapScreenToHudPoint(960, 540, wide, false);
  approx(wx, 320, 'widescreen center X');
  approx(wy, 240, 'widescreen center Y');

  // Authentic 4:3 (800x600): full 640x480 mapping
  const fourByThree = { left: 0, top: 0, width: 800, height: 600 };
  const [fx, fy] = mapScreenToHudPoint(400, 300, fourByThree, false);
  approx(fx, 320, '4:3 center X');
  approx(fy, 240, '4:3 center Y');

  // Square Hyprland tiled window (750x760, logicalHeight = 648.533...)
  const square = { left: 0, top: 0, width: 750, height: 760 };
  const sqScale = 750 / 640; // client px per logical HUD px
  for (const logicalY of [150, 180, 240, 359]) {
    const [hx, hy] = mapScreenToHudPoint(375, logicalY * sqScale, square, false);
    approx(hx, 320, `square X at y=${logicalY}`);
    approx(hy, logicalY, `square Y=${logicalY} under minimap must never be masked or shifted`);
  }
  // Empty middle band 360 .. (logicalHeight - 120) = 360 .. 528.53 returns [-1, -1]
  assert.deepEqual(mapScreenToHudPoint(375, 420 * sqScale, square, false), [-1, -1], 'empty gap below y=360 is masked');
  // Bottom spell bar (within bottom 120 logical px) pins to 360..480
  const [sbx, sby] = mapScreenToHudPoint(375, 760 - 40 * sqScale, square, false);
  approx(sbx, 320, 'square bottom spell bar X');
  approx(sby, 440, 'square bottom spell bar Y maps into 360..480');

  // Tall window (960x1080, logicalHeight = 720)
  const tall = { left: 0, top: 0, width: 960, height: 1080 };
  const tallScale = 960 / 640;
  for (const logicalY of [150, 180, 240]) {
    const [tx, ty] = mapScreenToHudPoint(480, logicalY * tallScale, tall, false);
    approx(tx, 320, `tall X at y=${logicalY}`);
    approx(ty, logicalY, `tall Y=${logicalY} under minimap stays 1:1`);
  }
  assert.deepEqual(mapScreenToHudPoint(480, 480 * tallScale, tall, false), [-1, -1], 'tall middle gap 360..600 masked');
  const [tbx, tby] = mapScreenToHudPoint(480, 1080 - 60 * tallScale, tall, false);
  approx(tbx, 320, 'tall bottom spell bar X');
  approx(tby, 420, 'tall bottom spell bar Y');
  // Split map mode spans full 0..480 height
  const [mx, my] = mapScreenToHudPoint(480, 540, tall, true);
  approx(mx, 320, 'tall mapOpen X');
  approx(my, 240, 'tall mapOpen Y');
});

test('40 ms RTT with bursty publications keeps yaw and pitch continuous, monotonic, and within the confirmed turn', () => {
  const motion = new WorldFrameMotion();
  const frame = decodeWorldFrame(packet());
  const initial = { x: 0, y: 0, z: 0, yaw: 2040, pitch: 0, roll: 0 };
  motion.observe(frame, initial, 0, true);
  // 20 ms uplink and downlink, with uneven game ticks and one control
  // publication carrying the same game tick.
  const arrivals = [
    { arrival: 40, tick: 43n, yaw: 2046, pitch: 3 },
    { arrival: 69, tick: 44n, yaw: 4, pitch: 8 },
    { arrival: 73, tick: 44n, yaw: 4, pitch: 8 },
    { arrival: 106, tick: 45n, yaw: 12, pitch: 11 },
    { arrival: 113, tick: 46n, yaw: 16, pitch: 12 },
  ];
  let last = { yaw: 0, pitch: 0 };
  let limit = initial;
  for (let now = 0; now <= 180; now++) {
    const next = arrivals.find(row => row.arrival === now);
    if (next) {
      const before = motion.camera(now);
      limit = { ...initial, yaw: next.yaw, pitch: next.pitch };
      motion.observe({ ...frame, tick: next.tick, sequence: BigInt(now) }, limit, now, true);
      assert.equal(wrappedDelta(motion.camera(now).yaw, before.yaw, 2048), 0, 'no jump on a server publication');
      assert.equal(motion.camera(now).pitch, before.pitch);
    }
    const pose = motion.camera(now);
    const yaw = wrappedDelta(pose.yaw, initial.yaw, 2048);
    assert.ok(yaw >= last.yaw - 1e-9 && yaw <= wrappedDelta(limit.yaw, initial.yaw, 2048) + 1e-9);
    assert.ok(pose.pitch >= last.pitch && pose.pitch <= limit.pitch);
    last = { yaw, pitch: pose.pitch };
  }
  assert.deepEqual(last, { yaw: 24, pitch: 12 });
  assert.ok(sourceProjection(600, 0.25, 0, false, 40, 16 / 9, true).offsetY < 0, 'interpolated pitch reaches the enhanced projection');
  assert.equal(Math.abs(sourceProjection(600, 0.25, 0, false).offsetY), 0, 'indexed projection keeps the source quantization');
});

test('sprite motion survives duplicate ticks, burst delivery, skipped ticks and the world seam', () => {
  const motion = new WorldFrameMotion();
  const frame = decodeWorldFrame(packet());
  const camera = { x: 0, y: 0, z: 0, yaw: 0, pitch: 0, roll: 0 };
  const row = { ...frame.sprites[0]!, x: 65500, pixelMode: 0 };
  const next = { ...row, x: 20 };
  const last = { ...row, x: 140 };
  const following = { ...row, entity: row.entity + 1, x: 65400 };
  const followingLast = { ...following, x: 40 };
  const position = (sprite: WorldSprite, now: number) =>
    interpolateWorldSprite(sprite, motion.previousSprites.get(sprite.entity), motion.fraction(now)).x;
  motion.observe({ ...frame, sprites: [row] }, camera, 0, true);
  motion.observe({ ...frame, tick: 43n, sprites: [next, following] }, camera, 34, true);
  assert.equal(position(next, 34), 65500);
  assert.equal(position(following, 34), 65400, 'a new shot using the same art starts at its own position');
  motion.observe({ ...frame, tick: 43n, sprites: [next, following], sequence: 100n }, camera, 40, true);
  assert.ok(position(next, 40) > 65500, 'a repeated tick must not restart or finish the segment');
  const current = position(next, 50);
  motion.observe({ ...frame, tick: 45n, sprites: [followingLast, last] }, camera, 50, true);
  assert.equal(position(last, 50), current);
  assert.equal(position(followingLast, 50), 65400, 'draw order changes preserve both shot histories');
  assert.ok(wrappedDelta(position(last, 60), current, 65536) > 0);
  assert.equal(position(last, 90), 140);
  assert.equal(position(followingLast, 90), 40);
  motion.observe({ ...frame, sessionGeneration: frame.sessionGeneration + 1n, sprites: [row] }, camera, 91, true);
  assert.equal(position(row, 91), 65500);
});

test('Repainted actors reach its fog horizon and the source cutoff stays at twenty tiles', () => {
  const sprite = { ...decodeWorldFrame(packet()).sprites[0]!, drawOrder: 0, depthAdjustment: 0, height: 128 };
  const eye = { x: 32000, y: 100, yaw: 0 };
  for (const tiles of [19, 20, 35, 41.98, 42]) {
    const row = { ...sprite, x: eye.x, y: (eye.y - Math.round(tiles * 256) + 65536) % 65536 };
    assert.equal(admitsSprite(row, eye), tiles < 20);
    assert.equal(admitsLandscapeSprite(row, eye, REPAINTED_SPRITE_RANGE), tiles < 42);
  }
  assert.equal(admitsLandscapeSprite({ ...sprite, x: eye.x, y: 0, drawOrder: 0xffffffff }, eye, REPAINTED_SPRITE_RANGE), false);
  assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 7, 8].map(landscapeSpritePixelMode), [0, 0, 2, 3, 4, 5, 2, 3, 8]);
});
