#!/usr/bin/env node
/**
 * Standard Engineering Quality Gate for mcp-server-box.
 * Checks:
 *   1. Version parity across Cargo.toml, Cargo.lock, and web/package.json
 *   2. Monolith size audit (enforces source files <= 2000 lines)
 *   3. Optional --full mode: runs web build + cargo test --locked
 */
import fs from 'node:fs';
import path from 'node:path';
import { execSync } from 'node:child_process';

const root = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), '..');
const fullMode = process.argv.includes('--full');

function readText(rel) {
  return fs.readFileSync(path.join(root, rel), 'utf8');
}

function checkVersionParity() {
  const cargoToml = readText('Cargo.toml');
  const pkgJson = JSON.parse(readText('web/package.json'));
  const cargoLock = readText('Cargo.lock');

  const cargoVerMatch = cargoToml.match(/^version\s*=\s*"([^"]+)"/m);
  const cargoVer = cargoVerMatch ? cargoVerMatch[1] : null;
  const webVer = pkgJson.version || null;
  const lockMatch = cargoLock.match(/name = "mcp-server-box"\r?\nversion = "([^"]+)"/);
  const lockVer = lockMatch ? lockMatch[1] : null;

  if (!cargoVer || cargoVer !== webVer || cargoVer !== lockVer) {
    console.error(
      `[quality-gate] FAIL version mismatch: Cargo.toml=${cargoVer}, web/package.json=${webVer}, Cargo.lock=${lockVer}`
    );
    process.exit(1);
  }
  console.log(`[quality-gate] PASS version parity: v${cargoVer}`);
}

function walk(dir, exts, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === 'dist' || entry.name === 'target') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(full, exts, out);
    } else if (exts.some((ext) => entry.name.endsWith(ext))) {
      const lines = fs.readFileSync(full, 'utf8').split(/\r?\n/).length;
      out.push({ rel: path.relative(root, full).replace(/\\/g, '/'), lines });
    }
  }
  return out;
}

function auditFileSizes() {
  const files = [
    ...walk(path.join(root, 'src'), ['.rs']),
    ...walk(path.join(root, 'web/src'), ['.ts', '.tsx']),
  ].sort((a, b) => b.lines - a.lines);

  const MAX_LINES = 2000;
  const oversized = files.filter((f) => f.lines > MAX_LINES);
  console.log(`[quality-gate] Top 5 largest source files:`);
  for (const f of files.slice(0, 5)) {
    console.log(`  - ${String(f.lines).padStart(5, ' ')} lines  ${f.rel}`);
  }
  if (oversized.length > 0) {
    console.error(`[quality-gate] FAIL: ${oversized.length} file(s) exceed ${MAX_LINES} lines.`);
    process.exit(1);
  } else {
    console.log(`[quality-gate] PASS no source file exceeds ${MAX_LINES} lines.`);
  }
}

checkVersionParity();
auditFileSizes();

if (fullMode) {
  console.log('[quality-gate] Running web build...');
  execSync('npm --prefix web run build', { cwd: root, stdio: 'inherit' });
  console.log('[quality-gate] Running cargo test --locked...');
  execSync('cargo test --locked', { cwd: root, stdio: 'inherit' });
  console.log('[quality-gate] ALL FULL CHECKS PASSED.');
}
