# Neural Wizards

Neural Wizards supplies three trained `.carpetai` checkpoints, listed with their roles and checksums in [ai-mod.json](ai-mod.json):

- `duelist.carpetai` — aggressive rival wizard.
- `castle_rusher.carpetai` — castle-focused rival wizard.
- `coop_wingman.carpetai` — co-op wingman.

The runtime uses pure-integer INT8 weights, integer accumulators and fixed-point rescaling for deterministic inference. Wizards receive Fog-of-War and line-of-sight limited observations rather than omniscient world state. Contextual Smart Ping gives the wingman four orders: `Escort`, `GatherMana`, `AttackTarget` and `DefendCastle`.

## Evaluate

From the repository root, build the evaluator and produce a JSON scorecard on seeded episodes:

```sh
cargo build --release --locked -p sim-env --bin sim_ai_eval
target/release/sim_ai_eval eval --mod-dir mods/neural-wizards --episodes 8 --seed 42
```

The scorecard includes rewards, average inference time and a deterministic digest. Playing strength depends on training and evaluation conditions.

## Retrain

The trainer uses NumPy and PyTorch, collects teacher demonstrations, trains policies and packages and evaluates all three checkpoints. `uv` can supply the Python dependencies; `sha256sum` must be on `PATH`. Write to a separate directory to keep the shipped checkpoints intact:

```sh
cargo build --release --locked -p sim-env --bin sim_env_server --bin sim_ai_eval
uv run --with torch --with numpy python3 tools/ai-training/train_carpet_ai.py \
  --server target/release/sim_env_server --eval-bin target/release/sim_ai_eval \
  --out-mod /tmp/neural-wizards-training
```

Add `--quick` for a smaller smoke-training run. See the [training guide](../../tools/ai-training/README.md) for details.
