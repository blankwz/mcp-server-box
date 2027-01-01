#!/usr/bin/env node
/**
 * Unified release build script for mcp-server-box.
 *
 * Guarantees a single Cargo build cache (`target/release/`, NEVER passing `--target`
 * on local native builds) and copies the final binary directly to the repository root:
 *   - Windows: `mcp-server-box-v<version>-windows-x64.exe` + `mcp-server-box.exe`
 *   - Non-Windows: `mcp-server-box-v<version>-<platform>-<arch>`
 *
 * Usage:
 *   node scripts/build-release.mjs [--skip-web]
 */

import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const repoRoot = path.resolve(__dirname, '..');
const skipWeb = process.argv.includes('--skip-web');

function readCargoVersion() {
  const cargoToml = fs.readFileSync(path.join(repoRoot, 'Cargo.toml'), 'utf8');
  const m = cargoToml.match(/^version\s*=\s*"([^"]+)"/m);
  if (!m) {
    throw new Error('Could not parse package version from Cargo.toml');
  }
  return m[1].trim();
}

function run(cmd, args) {
  const isWin = process.platform === 'win32';
  const resolvedCmd = isWin && cmd === 'npm' ? 'npm.cmd' : cmd;
  console.log(`\n> ${resolvedCmd} ${args.join(' ')}`);
  execFileSync(resolvedCmd, args, {
    cwd: repoRoot,
    stdio: 'inherit',
    shell: isWin && resolvedCmd.endsWith('.cmd'),
  });
}

function main() {
  const version = readCargoVersion();
  console.log(`[build-release] mcp-server-box v${version} (root output, single target/release cache)`);

  if (!skipWeb) {
    run('npm', ['--prefix', 'web', 'run', 'build']);
  }

  // Strictly omit `--target` on local native builds to avoid duplicating caches under target/<triple>/release/
  run('cargo', ['build', '--release', '--locked']);

  const isWin = process.platform === 'win32';
  const builtName = isWin ? 'mcp-server-box.exe' : 'mcp-server-box';
  const builtPath = path.join(repoRoot, 'target', 'release', builtName);
  if (!fs.existsSync(builtPath)) {
    throw new Error(`Expected release binary not found at ${builtPath}`);
  }

  const versionedName = isWin
    ? `mcp-server-box-v${version}-windows-x64.exe`
    : `mcp-server-box-v${version}-${process.platform}-${process.arch}`;
  const versionedOut = path.join(repoRoot, versionedName);
  fs.copyFileSync(builtPath, versionedOut);

  const stableOut = path.join(repoRoot, builtName);
  fs.copyFileSync(builtPath, stableOut);

  const sizeMb = (fs.statSync(versionedOut).size / 1048576).toFixed(2);
  console.log(`\n[build-release] Done (${sizeMb} MB):`);
  console.log(`  - ${versionedOut}`);
  console.log(`  - ${stableOut}`);
}

main();
