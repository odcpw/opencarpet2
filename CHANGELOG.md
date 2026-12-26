# OpenCarpet2 changelog

## 0.1.14 · 26 December 2026

### Spells in Living World

Cast Whirlwind over a village and fly in as the roof lifts. You can see the rafters, the floor above the doorway and the tiles spinning away over the hillside.

- Meteor pushes a ring of water out from the impact and throws up a column of spray and steam. Fireball leaves a smaller splash. On land, hills and buildings break up the visible shockwave.
- Lightning flickers through branching arcs and spreads across water. Lightning and Whirlwind have new sound effects.
- Volcano lights up nearby ground as lava flows and cools. Castle, Crater and Earthquake scatter debris as the ground moves.
- Houses now have thicker walls, roof beams and interior floors. Tiles, timber and masonry break away in stages.

Choose **Living World** in the browser or the desktop launcher's browser player. The native SDL player keeps its existing graphics. Spell costs, damage and campaign rules are unchanged.

### Rendering and compatibility

- WebGL and WebGPU share the new effects. The renderer spreads scene preparation and graphics uploads across frames during large collapses.
- The player keeps brief Meteor water impacts visible even when the browser skips a frame.
- The browser player includes [FrankenSim](https://github.com/Dicklesworthstone/frankensim) for wind, heat transfer and evaporation.

## 0.1.13 · 22 December 2026

### Living World

Fly low along the water’s edge. The carpet leaves a wake in the shallows, bends the reeds and scatters insects. Climb above the village and you can see cloud shadows moving across land and sea.

- Shore plants, heath and streamside flowers grow according to moisture and shelter. Birds glide along the coast. At night, bats circle the rooftops and insects gather near lit windows.
- Village paths lead to planted doorsteps. Windows, plaster, shutters and masonry keep their detail as buildings take damage.
- Waves wash over shingle and drain away. Mist gathers in low ground, with rain and distant lightning beneath storm clouds. In the caves, water drips from the ceiling and glowing fungi light the rock.
- Meteor trails smoke and sparks. It scatters hot rock on land and throws up spray and steam on water. Tremor sends a rolling shockwave over the terrain. Impacts disturb nearby water, plants and wildlife.

### Spells and flight

- Hover over a spell to see its name and what each rank does. The spell artwork now distinguishes the different ranks, with a hand for Steal Mana.
- The Living World HUD shows castle level and active balloon count. The castle mana bar flashes when storage is full. Rival pennants match their balloons.
- Open **? → Help** for castle relocation and balloon collection. In the browser, press **Shift+L** once per castle level, waiting for the tower to settle each time. Cast Castle on clear ground to rebuild.
- The browser supports USB controllers with joystick calibration. Button and axis availability depend on the device and browser.
- **Win mission** carries forward spells available in the skipped mission. **All spells** unlocks every rank. Normal campaign progression is unchanged.

### Rendering and sound

- Improved lighting, altitude haze and stability in flight. Fixed horizontal stripes on water and reduced the work needed to update terrain.
- An experimental WebGPU renderer is available for outdoor flights. WebGL remains the default and handles caves.
- Fixed static at the start of affected GOG mission briefings and a click on returning to the campaign map. The repair leaves the original game files untouched.
