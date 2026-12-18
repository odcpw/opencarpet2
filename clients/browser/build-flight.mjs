import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

// Inline the small, standalone input module into the hashed JS player.
// Hosted rooms and static campaigns get identical code with no extra request.
export function compileFlightInput() {
  const root = resolve(import.meta.dirname, '../..');
  mkdirSync(resolve(root, 'target'), { recursive: true });
  const dir = mkdtempSync(resolve(root, 'target', 'flight-input-'));
  try {
    const output = resolve(dir, 'input.wasm');
    execFileSync('rustc', ['--edition=2024', '--target=wasm32-unknown-unknown', '--crate-type=cdylib',
      '-Copt-level=z', '-Cpanic=abort', '-Cstrip=symbols', 'crates/sim-input/browser.rs', '-o', output],
      { cwd: root, stdio: 'inherit' });
    return readFileSync(output);
  } finally {
    rmSync(dir, { force: true, recursive: true });
  }
}
