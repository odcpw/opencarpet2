# Original single-player objectives

The mission and secret rows in [ENGINE.md](../../ENGINE.md#shipped-mission-inputs)
list the original objective kinds in order. This table maps those kinds to the
Rust code that evaluates them. See [CPU campaign playtests](../../ENGINE.md#cpu-campaign-playtests) for verification commands.

| Kind | Objective condition | Shared Rust owner |
| --- | --- | --- |
| 0 | Castle and carried mana reach the source-global percentage | `campaign/simulation/world_dispatch.rs`, `campaign/source_arena` economy |
| 1 | Bound authored target's life is negative | `campaign/objectives/target_death.rs` |
| 2 | Bound target is dead and has no remaining successor | `campaign/objectives/target_death.rs`, `campaign/simulation/settlement.rs` |
| 3 | Bound rival's player-state byte is zero | `campaign/simulation/world_dispatch.rs`, player lifecycle |
| 5 | Local wizard reaches the current objective's coordinates | `campaign/simulation/world_dispatch.rs` |
| 7 | The current objective's class-5 model list is empty | `campaign/simulation/world_dispatch.rs`, `campaign/source_arena` |
| 8 | All other source player slots are banished | `campaign/objectives.rs` |
| 9 | No building in the objective's source successor chain is present on the 16-frame scan | `campaign/source_facts.rs`, `campaign/simulation/world_dispatch.rs` |

All 91 stages in the 25 ordinary and five secret packages agree with their
captured initial runtime kinds. Kinds 4 and 6, for delivery and collection,
occur in source but not in these packages. Twenty-nine target rows name a
nonzero activation group. Each group has an authored switch or a building
whose destruction activates it. The eight retail kind-9
building chains all terminate within the original eight-row search limit.

`InitStages_58940` binds authored targets when their groups materialize;
`sub_59760` follows a type-2 target across building conversion. Objective
switches use `AddSwitch0B_20_6F1C0` and scan source objective row zero in
single-player. Both imported and dynamically created switches share that
lookup. The real Mission 1 dynamically created feature 99 publishes group 2
when row zero is complete, even with a controlled change to the player header.
All retail missions begin with slot zero and colour zero.

Source also consumes and clears mask `0x02` in a stage's flags before evaluating
ordinary completion. The shared objective pass applies that transition to the
typed stage and its retained serialized byte. No captured retail stage starts
with it. The original SLEV converter reads and writes the byte. The target
binder sets mask `0x01`. The debug Shift+D shortcut writes the adjacent stage
kind. Neither sets the pending-completion flag.

The Mission 23/source 22 header flag `0x04` selects the rival's last-Castle
holder-loss behavior. The controlled original Mission 23 test and its Mission 5
bit-clear counterpart exercise that shared behavior. Mission 25/source 24
header flag `0x02` selects fire-Night resources and constructor gates. Prior
installed SDL evidence opened Uluth from the map to gameplay, and separately
covered a controlled Uluth encounter through ending, credits and Results,
with the first 24 mission completions supplied. The continuous earned campaign
remains open.
The per-mission target and activation ledger is in
`private/generated/afk-dec04/objective-audit/crosswalk.md`.
