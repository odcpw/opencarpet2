// Requires a disposable, idle hub with an installed campaign and session pooling.
// All browser contexts start empty. All game data must come from the one host.
import assert from 'node:assert/strict';
import endurance from './flight-endurance.cjs';
import gestures from './flight-gestures.cjs';
import { checkReport } from './issue-draft.cjs';
import machines from './flight-machines.cjs';
import { chromium } from '@playwright/test';

const hub = process.env.MC2_TEST_HUB;
assert.ok(hub, 'Set MC2_TEST_HUB to a dedicated test hub');
const guestLook = process.env.MC2_TEST_GUEST_LOOK ?? 'classic';
const arena = process.env.MC2_TEST_ARENA;
const playerCount = Number(process.env.MC2_TEST_PLAYERS ?? 2);
assert.ok([2, 3, 4].includes(playerCount), 'Set MC2_TEST_PLAYERS to 2, 3 or 4');
const directInvite = process.env.MC2_TEST_DIRECT_INVITE === '1';
if (arena) assert.match(arena, /^5[0-9]$/);
assert.ok(['classic', 'repainted', 'living'].includes(guestLook));
const browser = await chromium.launch({ executablePath: process.env.CHROME, args: ['--enable-gpu'] });
let group;
try {
  const password = process.env.MC2_TEST_INVITE;
  const options = password ? { httpCredentials: { username: 'pilot', password } } : {};
  group = await machines.openPlayers(browser, playerCount, options);
  const players = group.pages;
  const seconds = Number(process.env.MC2_TEST_SECONDS ?? 0);
  if (seconds) await players[1].addInitScript(endurance.trackGameStream);
  if (seconds) for (const page of players) await page.addInitScript(endurance.installMonitor);
  await players[1].addInitScript(gestures.installController);
  const [host] = players;
  for (const page of directInvite ? [host] : players) {
    await page.goto(page === host ? new URL('#host', hub).href : hub);
    await page.locator('#campaign-looks').waitFor();
  }
  assert.equal(await host.getAttribute('#tab-coop', 'aria-selected'), 'true');
  assert.equal(await host.isChecked('#pvp-type-room'), true);
  if (process.env.CHECK_REPORT === '1') await checkReport(host, host, 'Multiplayer lobby');
  const rematch = process.env.MC2_TEST_REMATCH === '1';
  const first = await round(group, seconds, rematch);
  if (rematch) {
    const next = await round(group, seconds, false);
    assert.notEqual(first, next, 'Expected a new room for the rematch');
  }
} finally {
  await group?.close();
  await browser.close();
}

async function round(group, seconds, returnToHub) {
  const players = group.pages;
  const [host] = players;
  async function health() {
    const response = await host.request.get(new URL('/api/health', hub).href);
    assert.equal(response.status(), 200);
    return response.json();
  }
  const { mc2_pool: pool, arena_available: hasArena } = await health();
  assert.ok(pool?.enabled && pool.active === 0, 'Expected an empty MC2 session pool');
  if (!hasArena) {
    assert.equal(await host.locator('a[href*="arena.html"]:visible').count(), 0);
  }
  if (arena) {
    await host.click('#tab-pvp');
    await host.click('label[for="pvp-type-room"]');
    await host.selectOption('#pvp-map', arena);
    await host.selectOption('#pvp-ai', '0');
    await host.fill('#pvp-host', 'Host');
    await host.selectOption('#pvp-max', String(playerCount));
    await host.click('#pvp-submit');
  } else {
    await host.click('#tab-coop');
    await host.fill('#coop-host', 'Host');
    await host.selectOption('#coop-max', String(playerCount));
    await host.click('#coop-submit');
  }
  await host.locator('#code').waitFor();
  const room = await host.innerText('#code');
  assert.match(room, /^[A-Z2-9]{4}$/);

  const joinTimes = [];
  for (const [i, guest] of players.slice(1).entries()) {
    const name = 'Guest ' + (i + 1);
    const joinStart = performance.now();
    if (directInvite) {
      await guest.goto(new URL('/?room=' + room, hub).href);
      await guest.fill('#guest-name', name);
      await guest.getByRole('button', {name: 'Join room', exact: true}).click();
    } else {
      await guest.fill('#solo-name', name);
      await guest.fill('#quick-code', room);
      await guest.click('#quick-join');
    }
    await guest.locator('#roster .roster-row').nth(i + 1).waitFor();
    joinTimes.push(Math.round(performance.now() - joinStart));
    if (guestLook !== 'living') await guest.locator(`#room-display label[for="look-${guestLook}"]`).click();
  }
  if (process.env.MC2_TEST_REJOIN === '1') {
    const guest = players.at(-1);
    const nextSocket = guest.waitForEvent('websocket', socket => socket.url().endsWith('/ws/room/' + room));
    await guest.evaluate(() => ws.close());
    await nextSocket;
    await guest.locator('#ready:enabled').waitFor();
    assert.equal(await guest.innerText('#code'), room);
    assert.equal(await guest.locator('#roster .roster-row').count(), playerCount);
  }
  for (const page of players) {
    await page.locator('#roster .roster-row').nth(playerCount - 1).waitFor();
    if (await page.innerText('#ready') === 'Ready up') await page.click('#ready');
  }
  await host.locator('#roster .ready').nth(playerCount - 1).waitFor();
  assert.ok((await host.innerText('#count')).includes(`${playerCount} of ${playerCount} ready`));
  const launchStart = performance.now();
  const launchEpoch = performance.timeOrigin + launchStart;
  await host.click('#launch');

  const rendered = [], viewTimes = [];
  const games = await Promise.all(players.map(async (page, index) => {
    const game = page.frameLocator('#flight-frame').locator('body[data-game-menu=flight]');
    await game.waitFor({ timeout: 150_000 });
    const frame = page.frames().find(f => new URL(f.url()).pathname === '/mc2/');
    const params = new URL(frame.url()).searchParams;
    assert.equal(params.get('slot'), String(index));
    assert.equal(params.get('coop'), room);
    const guestPresentation = {classic: 'original', repainted: 'repainted', living: 'tribute'}[guestLook];
    assert.equal(await game.getAttribute('data-presentation'), index ? guestPresentation : 'tribute');
    // Start observing each player independently. The DOM can enter flight
    // before a frame has been drawn. Include the host click and all setup.
    viewTimes[index] = performance.now() - launchStart;
    await frame.waitForFunction(
      () => Number.isFinite(Number(window.originalMetrics?.render_tick)), null, {timeout: 60_000}
    );
    // Use the browser's own next animation frame after the world and HUD
    // draw. Polling and Playwright's transport can lag a busy GPU by seconds.
    await frame.waitForFunction(() => performance.getEntriesByName('first-flight-paint').length > 0);
    rendered[index] = await group.firstPaint(frame, index, launchEpoch);
    assert.ok(rendered[index] > 0, 'No world may be presented before launch');
    return frame;
  }));
  const slowest = Math.max(...rendered);
  const mode = arena ? 'pvp' : 'coop';
  console.log(`Guest to roster ${joinTimes.join(', ')} ms, Launch to all flight views ${Math.round(Math.max(...viewTimes))} ms, all rendered ${Math.round(slowest)} ms`);
  console.log(`${mode} Launch to rendered frame by slot (ms): ${rendered.map(Math.round).join(', ')}`);
  const budget = Number(process.env.MC2_TEST_LAUNCH_BUDGET_MS ?? Infinity);
  if (slowest >= budget || process.env.MC2_TEST_TIMINGS === '1') {
    // Report relative to the same click as the first paint. Negative values
    // measure preparation in the waiting room. Never log session URLs.
    const phases = await Promise.all(games.map((game, i) => game.evaluate(paint => {
      const start = performance.getEntriesByName('first-flight-paint')[0].startTime - paint;
      const times = {frame: Math.round(-start)};
      for (const item of performance.getEntriesByType('resource')) {
        const path = new URL(item.name).pathname;
        const stage = path.endsWith('/world-assets/blob') ? 'terrain'
          : path.endsWith('/world-assets/manifest') ? 'manifest'
          : path.endsWith('/original-api/status') ? 'status' : '';
        if (stage && !(stage in times)) times[stage] = Math.round(item.responseEnd - start);
      }
      return {...times, paint: Math.round(paint)};
    }, rendered[i])));
    console.log('Milestones from Launch (ms)', JSON.stringify(phases));
  }
  assert.ok(slowest < budget, `${mode} slowest player took ${slowest.toFixed(1)} ms, budget < ${budget} ms`);

  await Promise.all(games.map(async game => {
    const start = await game.evaluate(() => Number(window.originalMetrics.render_tick));
    await game.waitForFunction(({tick, count}) => window.originalState?.coop?.human_count === count &&
      Number(window.originalMetrics?.render_tick) >= tick + 30, {tick: start, count: playerCount}, {timeout: 80_000});
  }));
  if (guestLook === 'repainted') {
    // The renderer only publishes these metrics when it has installed sprite artwork.
    await games[1].waitForFunction(() => Number(window.originalArtMetrics?.tick) > 0);
  }
  assert.equal((await health()).mc2_pool.active, 1, 'All players must share one campaign process');
  for (const game of games) assert.equal(await game.evaluate(() => window.originalState.coop.mode), mode);
  if (process.env.MC2_TEST_RESULTS === '1') {
    const winner = returnToHub ? playerCount - 1 : 0;
    if (arena) {
      // Use real player input. Space after death with no castle concedes
      // the wizard. Test the last guest winning as well as the host.
      await Promise.all(players.map(async (page, slot) => {
        if (slot === winner) return;
        const game = games[slot];
        await page.evaluate(() => document.querySelector('#flight-frame').focus());
        await page.keyboard.press('Shift+KeyK');
        await game.waitForFunction(() => originalObservation.value.player_vitals.life < 0);
        const down = await game.evaluate(() => Number(originalMetrics.render_tick));
        await game.waitForFunction(t => Number(originalMetrics.render_tick) >= t + 350, down, {timeout: 90000});
        await page.keyboard.press('Space');
      }));
    }
    await Promise.all(games.map(async (game, slot) => {
      await game.locator('body[data-game-menu=results]').waitFor({timeout: arena ? 30000 : 600000});
      const expected = arena ? (slot === winner ? 'Victory' : `Wizard ${winner + 1} wins`) : 'Mission complete';
      await game.locator('#message').waitFor();
      assert.equal(await game.locator('#message').innerText(), expected);
      assert.ok(await game.locator('#campaign-picker').isHidden());
      assert.equal(await game.locator('#campaign-continue').innerText(), 'Return to hub');
    }));
    console.log(`All ${players.length} players received the ${mode} result`);
    await Promise.all(players.map(async (page, i) => {
      await games[i].locator('#campaign-continue').click();
      await page.locator('#flight-frame').waitFor({state: 'detached', timeout: 10000});
    }));
    await waitUntilVacant();
    return room;
  }
  const guestFrame = games[1];
  assert.match(await guestFrame.locator('#coop-status-pill').innerText(), arena ? /^PvP/ : /^Co-op/);
  if (process.env.CHECK_REPORT === '1') {
    await checkReport(players[1], guestFrame, arena ? 'PvP' : 'Co-op', 'menu');
    await checkReport(host, games[0], arena ? 'PvP' : 'Co-op', 'bug');
  }
  const menu = guestFrame.locator('#quake-console');
  await guestFrame.locator('body').press('F10');
  await menu.locator('.qc-group-gfx').waitFor();
  assert.equal(await menu.locator('.qc-group-cheats, .qc-levels button, [data-section="missions"]').count(), 0);
  await menu.getByRole('button', {name: 'Console', exact: true}).click();
  await menu.locator('#qc-input').waitFor();
  await menu.locator('#qc-input').fill('help');
  await menu.locator('#qc-input').press('Enter');
  await menu.locator('.qc-log').getByText(/visual classic/).waitFor();
  await menu.locator('#qc-input').fill('god');
  await menu.locator('#qc-input').press('Enter');
  await menu.locator('.qc-log').getByText(/unavailable in multiplayer/).waitFor();
  await menu.getByRole('button', {name: 'Close flight menu'}).click();
  await menu.waitFor({state: 'hidden'});
  if (process.env.MC2_TEST_SWITCH_LOOK === '1' && guestLook !== 'repainted') {
    const tick = await games[0].evaluate(() => Number(window.originalMetrics.render_tick));
    await guestFrame.locator('body').press('F10');
    await menu.getByRole('button', {name: 'Repainted', exact: true}).click();
    await guestFrame.locator('body[data-game-menu=flight][data-presentation=repainted]').waitFor({ timeout: 45_000 });
    await guestFrame.waitForFunction(() => Number(window.originalArtMetrics?.tick) > 0);
    await games[0].waitForFunction(start => Number(window.originalMetrics.render_tick) > start + 5, tick);
    assert.equal(await games[0].locator('body').getAttribute('data-presentation'), 'tribute');
    assert.equal((await health()).mc2_pool.active, 1);
  }
  // Drive the guest through the real room transport. A full-range pull must
  // survive both validation and a Ctrl turn, without steering the host.
  await players[1].bringToFront();
  await guestFrame.locator('#original').click();
  await guestFrame.waitForFunction(() => !!document.pointerLockElement);
  const pitch = () => ((originalState.player_pose.display_pitch + 1024) & 2047) - 1024;
  await guestFrame.evaluate(() => window.dispatchEvent(new MouseEvent('mousemove', {movementY: 200})));
  await guestFrame.waitForFunction(() => originalState.player_pose.display_pitch > 1024 &&
    originalState.player_pose.display_pitch < 1900);
  await players[1].keyboard.down('ControlLeft');
  await guestFrame.waitForFunction(() => originalState.source_menu_admission?.spells_open);
  await players[1].keyboard.up('ControlLeft');
  await guestFrame.waitForFunction(() => !originalState.source_menu_admission?.spells_open);
  assert.ok(await guestFrame.evaluate(pitch) < -148);
  assert.ok(Math.abs(await games[0].evaluate(pitch)) <= 3);
  await players[1].keyboard.press('Backspace');
  await guestFrame.waitForFunction(() => Math.abs(((originalState.player_pose.display_pitch + 1024) & 2047) - 1024) <= 3);
  await gestures.checkHands(players[1], guestFrame);
  if (seconds) {
    await endurance.reconnect(guestFrame, playerCount);
    await endurance.soak(players, games, seconds);
    assert.equal((await health()).mc2_pool.active, 1);
  }
  console.log(`${playerCount} browser contexts advanced a shared ${mode} session in Living World and ${guestLook}.`);
  if (returnToHub) {
    // The first departure must not end the flight for the other players.
    await host.click('#return-hub');
    await host.locator('#flight-frame').waitFor({state: 'detached'});
    const tick = await guestFrame.evaluate(() => Number(originalMetrics.render_tick));
    await guestFrame.waitForFunction(t => Number(originalMetrics.render_tick) > t + 5, tick);
    assert.equal((await health()).mc2_pool.active, 1);
    await Promise.all(players.slice(1).map(async (page, i) => {
      const game = games[i + 1];
      await game.evaluate(() => document.exitPointerLock());
      await game.waitForFunction(() => !document.pointerLockElement);
      await page.click('#return-hub');
      await page.locator('#flight-frame').waitFor({state: 'detached', timeout: 5000});
    }));
    await waitUntilVacant();
  }
  return room;

  async function waitUntilVacant() {
    const deadline = performance.now() + 5000;
    while ((await health()).mc2_pool.active !== 0) {
      if (performance.now() >= deadline) {
        assert.fail(`Vacated match still occupies the server with ${(await health()).players} players`);
      }
      await host.waitForTimeout(50);
    }
    console.log('Last departure freed the bridge for a new match');
  }
}
