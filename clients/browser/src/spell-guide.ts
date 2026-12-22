import type { RenderPublication } from './render-publication';

type Spell = RenderPublication['value']['player_spells'][number];
type Entry = readonly [purpose: string, first: string, second: string, third: string];

// The simulation supplies the name, world-specific variant and availability.
// Keep the advice about aiming in the first line, above the three ranks.
const guide: Record<string, Entry> = {
  'spell.fireball': [
    'Hurl fire at a foe in your sights.',
    'Cast a single fireball.', 'Hold to fire in rapid succession.', 'Unleash an explosive firestorm.'],
  'spell.possession': [
    'Claim loose mana for your balloons.',
    'Mark mana with your colour.', 'Draw nearby mana together.', 'Break rival locks and seal your claim.'],
  'spell.castle': [
    'Choose open ground for your stronghold.',
    'Build or enlarge your castle.', 'Raise towers that hurl fireballs.', 'Arm the towers with lightning.'],
  'spell.speed': [
    'Give your carpet a burst of speed.',
    'Fly at twice your usual speed.', 'Fly three times as fast for longer.', 'Fly at four times your usual speed.'],
  'spell.morph': [
    'Take on the form of a creature.',
    'Become a bee.', 'Become a Cymmerian.', 'Become a wyvern.'],
  'spell.heal': [
    'Mend your wounds as you fly.',
    'Recover a little health.', 'Heal for nearly twice as long.', 'Restore health rapidly over a longer time.'],
  'spell.shield': [
    'Ward yourself against incoming blows.',
    'Take only a quarter of the damage.', 'Keep the ward for twice as long.', 'Begin with a brief spell of invulnerability.'],
  'spell.lightning': [
    'Strike a foe with lightning.',
    'Cast a single bolt.', 'Strike harder with a thunderbolt.', 'Call down a storm of bolts.'],
  'spell.rebound': [
    'Turn incoming missiles back on your foe.',
    'Reflect missiles for a short time.', 'Reflect them for twice as long.', 'Send them back with double the damage.'],
  'spell.meteor': [
    'Hurl a burning rock at a foe or the ground.',
    'Blast the point of impact.', 'Double the damage and prolong the blast.', 'Strike for four times the damage.'],
  'spell.teleport': [
    'Leap across the land in an instant.',
    'Return to your castle.', 'Cast again to return to your starting point.', 'Visit the castles in turn.'],
  'spell.invisibility': [
    'Vanish from the sight of your rivals.',
    'Fly unseen.', 'Remain hidden while claiming mana.', 'Attack without revealing yourself.'],
  'spell.beyond_sight': [
    'See what ordinary eyes cannot.',
    'See the names of rival wizards.', 'Reveal invisible wizards.', 'Unmask wizards in creature form.'],
  'spell.steal_mana': [
    'Aim at a rival wizard. Bare ground yields nothing.',
    'Steal up to 2,000 mana.', 'Steal up to 4,000 mana.', 'Spill 10% of their castle’s mana near yours.'],
  'spell.duel': [
    'Bind a rival wizard to you with a magic cord.',
    'Keep your foe within reach.', 'Bind from farther away and drain mana.', 'Drain both life and mana.'],
  'spell.tremor': [
    'Send a shock wave through the ground.',
    'Shake foes near the impact.', 'Strike harder across a wider circle.', 'Deal four times the damage in a great wave.'],
  'spell.crater': [
    'Blast a hollow in the land.',
    'Dig a small pit.', 'Tear out a wider crater.', 'Gouge a vast basin.'],
  'spell.earthquake': [
    'Split the ground beneath your enemies.',
    'Open a short fissure.', 'Rend a longer fault in the land.', 'Tear a great rift across the ground.'],
  'spell.volcano': [
    'Raise an erupting mountain beneath your foes.',
    'Start a small eruption.', 'Double the damage of the eruption.', 'Raise the largest peak for triple damage.'],
  'spell.summon_army': [
    'Call creatures to fight at your side.',
    'Summon eight bees.', 'Summon four Cymmerians.', 'Summon two wyverns.'],
  'spell.gravity_well': [
    'Draw nearby foes into a swirling pit.',
    'Create a small well.', 'Pull harder and hold foes longer.', 'Hold foes for two and a half times as long.'],
  'spell.whirlwind': [
    'Loose a twisting column of wind.',
    'Sweep foes up in a gust.', 'Keep the wind blowing twice as long.', 'Sustain a more violent whirlwind.'],
  'spell.fools_mana': [
    'Leave false mana to trap a greedy rival.',
    'Fire a single shot at the thief.', 'Fire a volley at the thief.', 'Strike the thief with lightning.'],
  'spell.magic_mine': [
    'Lay a mine and fire a spell into it to arm it.',
    'Set a mine with one charge.', 'Set a mine with two charges.', 'Set a mine with four charges.'],
  'spell.alliance': [
    'Win nearby creatures over to your side.',
    'Befriend creatures near the impact.', 'Reach more creatures for longer.', 'Bind a wider host for much longer.'],
  'spell.cave_in': [
    'Bring the cavern roof down on your foes.',
    'Dislodge a few rocks.', 'Cause a heavier rockfall.', 'Bring down a shower of boulders.'],
};

function firstRank(record: number, fallback: string): string {
  // The first Morph and Summon Army titles change at night and underground.
  if (record === 199) return 'Become a firefly.';
  if (record === 245) return 'Summon eight fireflies.';
  return fallback;
}

export class SpellGuide {
  private readonly title: HTMLElement;
  private readonly summary: HTMLElement;
  private readonly ranks: { row: HTMLElement; detail: HTMLElement; status: HTMLElement }[];
  private readonly panel: HTMLElement;

  constructor(panel: HTMLElement) {
    this.panel = panel;
    this.title = panel.querySelector('strong')!;
    this.summary = panel.querySelector('p')!;
    this.ranks = Array.from(panel.querySelectorAll('li'), row => ({
      row, detail: row.querySelector('span')!, status: row.querySelector('small')!,
    }));
  }

  hide(): void {
    if (!this.panel.hidden) this.panel.hidden = true;
  }

  show(spell: Spell | undefined, tier: number, mana: number): void {
    const help = spell?.menu_help;
    const entry = spell && guide[spell.id];
    if (!spell || !entry || !help?.definition_enabled || (!help.is_standard && !help.discovered)) {
      this.hide();
      return;
    }
    // Observations arrive at frame rate. Only change the live region when
    // the displayed information changes.
    const [summary, first, second, third] = entry;
    setText(this.title, spell.display_name);
    setText(this.summary, summary);
    for (const [i, { row, detail, status }] of this.ranks.entries()) {
      const locked = !spell.acquired || i > spell.unlocked_tier;
      const cost = help.tier_mana_costs[i]!;
      setText(detail, i === 0 ? firstRank(help.title_records[0]!, first) : i === 1 ? second : third);
      setText(status, locked ? 'Locked' : help.castle_blocked[i] ? 'Needs castle mana' :
        cost < 0 || mana < cost ? 'Low mana' : '');
      row.toggleAttribute('data-current', tier === i);
      row.toggleAttribute('data-locked', locked);
    }
    if (this.panel.hidden) this.panel.hidden = false;
  }
}

function setText(node: HTMLElement, value: string): void {
  if (node.textContent !== value) node.textContent = value;
}
