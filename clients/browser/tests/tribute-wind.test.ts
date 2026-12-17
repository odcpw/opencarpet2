import test from 'node:test';
import assert from 'node:assert/strict';
import { Vector2 } from 'three';
import { cloudVolume } from '../src/tribute/cloud-volume.ts';
import { ATMOSPHERE_PRESETS, biomeFromMapType } from '../src/tribute/atmosphere.ts';
import { WindField } from '../src/tribute/wind.ts';

test('Fire Night uses the ember weather palette when the map supplies the PALF hint', () => {
  assert.equal(biomeFromMapType(1), 'night');
  assert.equal(biomeFromMapType(1, 5), 'fire_night');
  assert.equal(biomeFromMapType(2, 5), 'cave');
  for (const preset of Object.values(ATMOSPHERE_PRESETS)) {
    const { night, fire_night: fireNight } = preset.biomes;
    assert.equal(fireNight.biome, 'fire_night');
    assert.equal(fireNight.moonCrescent, false);
    assert.ok(fireNight.weather.moteSpeed > night.weather.moteSpeed);
  }
});

test('wind samples repeat after time and biome changes and reuse their output', () => {
  const wind = new WindField();
  const sample = wind.sample(12, 'night');
  const expected = { ...sample };
  const cave = wind.sample(7, 'cave');
  assert.ok(cave.speed < expected.speed);
  assert.equal(wind.sample(12, 'night'), sample);
  assert.deepEqual(sample, expected);

  const direction = wind.uniforms.windDir.value;
  wind.update(12, 'night');
  assert.equal(wind.uniforms.windDir.value, direction);
  assert.deepEqual(direction.toArray(), [sample.dirX, sample.dirZ]);
  assert.ok(Math.abs(direction.length() - 1) < 1e-12);
  assert.equal(wind.uniforms.windSpeed.value, sample.speed);
  assert.equal(wind.uniforms.windGust.value, sample.gust);
  assert.equal(wind.uniforms.windTime.value, 12);
});

test('cloud displacement follows global wind and local advection wraps the world', () => {
  const wind = new WindField();
  const time = 45.2;
  const dt = 0.001;
  const before = new Vector2(), after = new Vector2();
  const local = new Vector2(), wrapped = new Vector2();
  for (const biome of ['day', 'night', 'fire_night', 'cave'] as const) {
    wind.displacementAt(time - dt, biome, before);
    wind.displacementAt(time + dt, biome, after);
    after.sub(before).divideScalar(2 * dt);
    const { dirX, dirZ, speed, gust } = wind.sample(time, biome);
    assert.ok(gust >= 0 && gust <= 1);
    assert.ok(after.distanceTo(before.set(dirX * speed, dirZ * speed)) < 1e-7);

    assert.equal(wind.vectorAt(4, 28, time, biome, local), local);
    wind.vectorAt(4 + 1024, 28 - 1024, time, biome, wrapped);
    assert.ok(local.distanceTo(wrapped) < 1e-12);
    assert.ok(local.distanceTo(wind.vectorAt(49, 77, time, biome, wrapped)) > 0.01);
  }
});

test('weather fields share a periodic CPU bake but have independent GPU lifetimes', () => {
  const a=cloudVolume(), b=cloudVolume();
  let released=false;
  b.addEventListener('dispose', () => { released=true; });
  a.dispose();
  assert.equal(released,false);
  assert.equal(a.image.data,b.image.data);
  assert.equal(b.generateMipmaps,true);
  const {data,width,height}=b.image;
  assert.equal(data.length,4*width*height);
  for (let c=0;c<4;c++) {
    let cloud=0,clear=0,seam=0,interior=0;
    for(let y=0;y<height;y++) {
      const i=4*y*width+c;
      seam+=Math.abs(data[i]!-data[i+4*(width-1)]!);
      interior+=Math.abs(data[i+512]!-data[i+516]!);
      for(let x=0;x<width;x+=8) {
        if (data[i+x*4]!>150) cloud++;
        if (data[i+x*4]!<105) clear++;
      }
    }
    assert.ok(cloud>8000 && clear>8000);
    assert.ok(seam<interior*1.3);
  }
  b.dispose();
  assert.equal(released,true);
});

test('plant waves follow the same travel through a full world wrap and a time seek', () => {
  const wind=new WindField();
  const travel=wind.uniforms.windTravel.value;
  for(const biome of ['day','night'] as const) {
    for(const time of [17.8,347.5, 3*86400,17.8]) {
      wind.update(time,biome);
      assert.equal(wind.uniforms.windTravel.value,travel);
      const drift=wind.displacementAt(time,biome,new Vector2());
      assert.ok(Math.abs(travel.x)<1024 && Math.abs(travel.y)<1024);
      const wraps=drift.sub(travel).multiplyScalar(1/1024);
      assert.ok(Math.abs(wraps.x-Math.round(wraps.x))<1e-10);
      assert.ok(Math.abs(wraps.y-Math.round(wraps.y))<1e-10);
    }
  }
});
