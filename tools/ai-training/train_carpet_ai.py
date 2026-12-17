#!/usr/bin/env python3
"""Train factored policies through the binary sim_env_server protocol."""
import argparse
import copy
import json
import os
import struct
import subprocess
from pathlib import Path

import numpy as np

HEADS = (3, 3, 9, 9, 2, 2, 28)
OBS = 1587
LOGITS = sum(HEADS)


def read_exact(stream, size):
    data = bytearray()
    while len(data) < size:
        part = stream.read(size - len(data))
        if not part:
            raise EOFError(f"server closed after {len(data)} of {size} bytes")
        data.extend(part)
    return bytes(data)


class EnvClient:
    def __init__(self, server, envs, slots, profile, coop=False, max_ticks=600):
        self.envs, self.slots, self.rows = envs, slots, envs * slots
        cmd = [server, '--envs', str(envs), '--wizard-slots', str(slots), '--all-wizards',
               '--reward', profile, '--max-ticks', str(max_ticks)]
        if coop:
            cmd += ['--coop', '2']
        self.proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)

    def send(self, payload):
        self.proc.stdin.write(payload)
        self.proc.stdin.flush()

    def snapshot(self):
        obs = np.frombuffer(read_exact(self.proc.stdout, self.rows * OBS * 4), dtype='<f4').copy().reshape(self.envs, self.slots, OBS)
        mask = np.frombuffer(read_exact(self.proc.stdout, self.rows * LOGITS), dtype=np.uint8).copy().reshape(self.envs, self.slots, LOGITS)
        return obs, mask

    def reset(self, indices_and_seeds):
        self.send(b'\x01' + struct.pack('<I', len(indices_and_seeds)) + b''.join(struct.pack('<IQ', i, seed) for i, seed in indices_and_seeds))
        return self.snapshot()

    def teacher(self):
        self.send(b'\x03')
        return np.frombuffer(read_exact(self.proc.stdout, self.rows * 7), dtype=np.uint8).copy().reshape(self.envs, self.slots, 7)

    def step(self, actions):
        actions = np.asarray(actions, dtype=np.uint8)
        if actions.shape != (self.envs, self.slots, 7):
            raise ValueError('incorrect action shape')
        self.send(b'\x02' + actions.tobytes())
        obs, mask = self.snapshot()
        rewards = np.frombuffer(read_exact(self.proc.stdout, self.rows * 4), dtype='<f4').copy().reshape(self.envs, self.slots)
        dones = np.frombuffer(read_exact(self.proc.stdout, self.rows), dtype=np.uint8).copy().reshape(self.envs, self.slots)
        return obs, mask, rewards, dones

    def close(self):
        if self.proc.poll() is None:
            self.send(b'\x04')
        self.proc.stdin.close()
        self.proc.stdout.close()
        code = self.proc.wait()
        if code:
            raise RuntimeError(f'server exited {code}')


def quantize_layer(weights, bias, input_scale, output_scale):
    """Return weights and accumulator bias in the Rust Q16.16 representation."""
    weight_scale = max(float(np.max(np.abs(weights))) / 127.0, 1e-12)
    q = np.clip(np.rint(weights / weight_scale), -127, 127).astype(np.int8)
    b = np.rint(bias / (input_scale * weight_scale)).astype(np.int64)
    if np.any(np.abs(b) + weights.shape[1] * 16384 > 2147483647):
        raise ValueError('quantized accumulator could overflow')
    scale_q16 = int(round(input_scale * weight_scale / output_scale * 65536))
    if not 0 <= scale_q16 <= 2147483647:
        raise ValueError('invalid Q16 scale')
    return dict(in_dim=weights.shape[1], out_dim=weights.shape[0], weights=q.reshape(-1).tolist(), bias=b.tolist(), scale_q16=scale_q16)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', required=True)
    parser.add_argument('--eval-bin', required=True)
    parser.add_argument('--out-mod', required=True)
    parser.add_argument('--quick', action='store_true')
    parser.add_argument('--seed', type=int, default=1337)
    args = parser.parse_args()
    import torch
    from torch import nn
    from torch.distributions import Categorical
    torch.manual_seed(args.seed)
    np.random.seed(args.seed)
    device = torch.device('cpu')
    if torch.cuda.is_available():
        free, _ = torch.cuda.mem_get_info()
        if free >= 2048 * 1024 * 1024:
            device = torch.device('cuda')
    if device.type == 'cpu':
        torch.set_num_threads(max(1, min(8, os.cpu_count() or 1)))
    print(f'training on {device}', flush=True)

    class Policy(nn.Module):
        def __init__(self):
            super().__init__()
            self.net = nn.Sequential(nn.Linear(OBS, 128), nn.ReLU(), nn.Linear(128, 128), nn.ReLU(), nn.Linear(128, LOGITS))
        def forward(self, x):
            return self.net(x)

    def distributions(logits, mask):
        return [Categorical(logits=x.masked_fill(~m.bool(), -1e9)) for x, m in zip(logits.split(HEADS, -1), mask.split(HEADS, -1))]

    def choose(model, obs, mask, actions=None):
        ds = distributions(model(obs), mask)
        if actions is None:
            actions = torch.stack([d.sample() for d in ds], dim=-1)
        logp = torch.stack([d.log_prob(actions[:, i]) for i, d in enumerate(ds)], -1).sum(-1)
        entropy = torch.stack([d.entropy() for d in ds], -1).sum(-1)
        return actions, logp, entropy

    envs = 8 if args.quick else 64
    bc_steps = 128 if args.quick else 2048
    rounds = 2 if args.quick else 100
    horizon = 32 if args.quick else 128
    output = Path(args.out_mod)
    output.mkdir(parents=True, exist_ok=True)
    checkpoints = []
    profiles = [('duelist', 'aggressive-duelist', False), ('castle_rusher', 'castle-rusher', False), ('coop_wingman', 'coop-wingman', True)]
    for personality, profile, coop in profiles:
        model = Policy().to(device)
        value = nn.Sequential(nn.Linear(OBS, 128), nn.Tanh(), nn.Linear(128, 1)).to(device)
        optimizer = torch.optim.Adam(list(model.parameters()) + list(value.parameters()), lr=3e-4)
        env = EnvClient(args.server, envs, 3 if coop else 2, profile, coop)
        seed_counter = args.seed
        def reset_done(done):
            nonlocal seed_counter
            pairs = []
            for i in np.flatnonzero(done):
                seed_counter += 1
                pairs.append((int(i), seed_counter))
            return env.reset(pairs) if pairs else None
        try:
            obs, mask = env.reset([(i, args.seed + i) for i in range(envs)])
            # Online behavioral cloning: demonstrations and state distribution both come from the teacher.
            for _ in range(bc_steps):
                teachers = env.teacher()
                x = torch.as_tensor(obs[:, 0], device=device)
                m = torch.as_tensor(mask[:, 0], device=device)
                a = torch.as_tensor(teachers[:, 0].astype(np.int64), device=device)
                _, logp, _ = choose(model, x, m, a)
                optimizer.zero_grad(); (-logp.mean()).backward(); optimizer.step()
                obs, mask, _, done = env.step(teachers)
                reset = reset_done(done[:, 0])
                if reset is not None: obs, mask = reset
            frozen = copy.deepcopy(model).eval()
            calibration = []
            for iteration in range(rounds):
                trajectory = []
                for step in range(horizon):
                    x = torch.as_tensor(obs[:, 0], device=device)
                    m = torch.as_tensor(mask[:, 0], device=device)
                    with torch.no_grad():
                        action, logp, _ = choose(model, x, m)
                        v = value(x).squeeze(-1)
                    acts = np.full((envs, env.slots, 7), 255, dtype=np.uint8)
                    acts[:, 0] = action.cpu().numpy()
                    # Alternate scripted opponents and an immutable historical snapshot.
                    if iteration % 2:
                        opponent = 2 if coop else 1
                        with torch.no_grad():
                            a, _, _ = choose(frozen, torch.as_tensor(obs[:, opponent], device=device), torch.as_tensor(mask[:, opponent], device=device))
                        acts[:, opponent] = a.cpu().numpy()
                    next_obs, next_mask, reward, done = env.step(acts)
                    trajectory.append((x, m, action, logp, v, torch.as_tensor(reward[:, 0], device=device), torch.as_tensor(done[:, 0], device=device)))
                    if len(calibration) < 64: calibration.append(obs[:, 0].copy())
                    obs, mask = next_obs, next_mask
                    reset = reset_done(done[:, 0])
                    if reset is not None: obs, mask = reset
                with torch.no_grad():
                    next_value = value(torch.as_tensor(obs[:, 0], device=device)).squeeze(-1)
                    gae = torch.zeros(envs, device=device)
                    advantages = []
                    for _, _, _, _, v, reward, done in reversed(trajectory):
                        alive = 1 - done.float()
                        delta = reward + .99 * next_value * alive - v
                        gae = delta + .99 * .95 * alive * gae
                        advantages.append(gae)
                        next_value = v
                    advantages = torch.stack(advantages[::-1]).reshape(-1)
                    returns = advantages + torch.stack([t[4] for t in trajectory]).reshape(-1)
                    advantages = (advantages - advantages.mean()) / (advantages.std(unbiased=False) + 1e-8)
                xs, masks, actions, old_logp = [torch.cat([t[i] for t in trajectory]) for i in range(4)]
                for _ in range(3):
                    _, logp, entropy = choose(model, xs, masks, actions)
                    ratio = (logp - old_logp).exp()
                    policy_loss = -torch.minimum(ratio * advantages, ratio.clamp(.8, 1.2) * advantages).mean()
                    loss = policy_loss + .5 * (value(xs).squeeze(-1) - returns).square().mean() - .01 * entropy.mean()
                    optimizer.zero_grad(); loss.backward(); nn.utils.clip_grad_norm_(list(model.parameters()) + list(value.parameters()), .5); optimizer.step()
                if iteration % 10 == 9: frozen = copy.deepcopy(model).eval()
                print(f'{personality} PPO {iteration + 1}/{rounds}', flush=True)
            # Calibrate hidden activation scales on observed states, including the first observation quantization.
            sample = torch.as_tensor(np.concatenate(calibration), device=device)
            layers = []
            input_scale = 1 / 127
            for i in (0, 2, 4):
                layer = model.net[i]
                with torch.no_grad():
                    raw = layer(sample)
                    if i != 4:
                        sample = raw.relu()
                        output_scale = max(float(sample.max().cpu()) / 127, 1e-8)
                    else:
                        output_scale = 1.0
                layers.append(quantize_layer(layer.weight.detach().cpu().numpy(), layer.bias.detach().cpu().numpy(), input_scale, output_scale))
                input_scale = output_scale
            checkpoint = output / f'{personality}.json'
            checkpoint.write_text(json.dumps({'metadata': {'personality': personality, 'seed': args.seed}, 'layers': layers}, separators=(',', ':')))
            checkpoints.append(checkpoint)
        finally:
            env.close()
    subprocess.run([args.eval_bin, 'pack-mod', '--out-dir', str(output), '--duelist', str(checkpoints[0]), '--castle-rusher', str(checkpoints[1]), '--coop-wingman', str(checkpoints[2])], check=True)
    subprocess.run([args.eval_bin, 'eval', '--mod-dir', str(output), '--episodes', '4', '--seed', str(args.seed + 100000)], check=True)


if __name__ == '__main__':
    main()
