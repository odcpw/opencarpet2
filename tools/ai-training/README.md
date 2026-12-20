# Carpet AI training

Build the headless server and evaluator from the repository root:

```sh
cargo build --release --locked -p sim-env --bin sim_env_server --bin sim_ai_eval
uv run --with torch --with numpy python3 tools/ai-training/train_carpet_ai.py \
  --server target/release/sim_env_server --eval-bin target/release/sim_ai_eval \
  --out-mod mods/neural-wizards
```

Add `--quick` for a smaller smoke-training run. CUDA is selected only when at least 2 GiB of device memory is free; otherwise training uses CPU. The trainer collects teacher demonstrations, then optimizes a masked factored PPO policy against scripted and frozen opponents. It writes checkpoint JSON and packages the three quantized policies, then evaluates held-out seeds. The packaging binary uses the `sha256sum` program on PATH to calculate manifest checksums. `sim_ai_eval eval --mod-dir mods/neural-wizards --episodes 8 --seed 42` produces a JSON scorecard. Training quality depends on the budget, seeds and evaluation results; a successful run does not by itself establish playing strength.

Run CPU protocol and quantization tests with:

```sh
cargo build -p sim-env --bin sim_env_server --locked
python3 -m unittest discover -s tools/ai-training/tests -v
```
