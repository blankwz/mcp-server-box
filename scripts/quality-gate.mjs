#!/usr/bin/env node
/**
 * Standard Engineering Quality Gate for mcp-server-box.
 * Checks:
 *   1. Version parity across Cargo.toml, Cargo.lock, and web/package.json
 *   2. Monolith size audit (enforces source files <= 2000 lines)
 *   3. README.md zero-emoji constitution & zero `debugger;` statements in web/src
 *   4. Optional --full mode: runs full local CI mirror (typecheck, lint:ui, web test, web build, cargo fmt, cargo clippy, cargo test --locked)
 */
import fs from 'node:fs';
import path from 'node:path';
import { execSync } from 'node:child_process';

const root = path.resolve(
  path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')),
  '..'
);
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
      const content = fs.readFileSync(full, 'utf8');
      const lines = content.split(/\r?\n/).length;
      out.push({ rel: path.relative(root, full).replace(/\\/g, '/'), lines, content });
    }
  }
  return out;
}

function auditFileSizesAndHygiene() {
  const rsFiles = walk(path.join(root, 'src'), ['.rs']);
  const webFiles = walk(path.join(root, 'web/src'), ['.ts', '.tsx']);
  const files = [...rsFiles, ...webFiles].sort((a, b) => b.lines - a.lines);

  const MAX_LINES = 2000;
  const oversized = files.filter((f) => f.lines > MAX_LINES);
  console.log('[quality-gate] Top 5 largest source files:');
  for (const f of files.slice(0, 5)) {
    console.log(`  - ${String(f.lines).padStart(5, ' ')} lines  ${f.rel}`);
  }
  if (oversized.length > 0) {
    console.error(`[quality-gate] FAIL: ${oversized.length} file(s) exceed ${MAX_LINES} lines.`);
    process.exit(1);
  }
  console.log(`[quality-gate] PASS no source file exceeds ${MAX_LINES} lines.`);

  const debuggerHits = webFiles.filter((f) => /\bdebugger\s*;/.test(f.content)).map((f) => f.rel);
  if (debuggerHits.length > 0) {
    console.error(`[quality-gate] FAIL: found debugger statement in: ${debuggerHits.join(', ')}`);
    process.exit(1);
  }
  console.log('[quality-gate] PASS zero debugger statements in web/src.');

  const readmePath = path.join(root, 'README.md');
  if (fs.existsSync(readmePath)) {
    const readme = fs.readFileSync(readmePath, 'utf8');
    const emojiMatches = readme.match(/\p{Extended_Pictographic}/gu) || [];
    if (emojiMatches.length > 0) {
      console.error(
        `[quality-gate] FAIL: README.md contains ${emojiMatches.length} emoji character(s) (zero-emoji policy).`
      );
      process.exit(1);
    }
    console.log('[quality-gate] PASS README.md zero-emoji policy.');
  }
}

checkVersionParity();
auditFileSizesAndHygiene();

if (fullMode) {
  const steps = [
    ['Web typecheck', 'npm --prefix web run typecheck'],
    ['Web UI lint', 'npm --prefix web run lint:ui'],
    ['Web unit tests', 'npm --prefix web test'],
    ['Web production build', 'npm --prefix web run build'],
    ['Rust rustfmt check', 'cargo fmt --all -- --check'],
    ['Rust clippy (-D warnings)', 'cargo clippy --all-targets --locked -- -D warnings'],
    ['Rust unit & integration tests', 'cargo test --locked'],
  ];
  for (const [label, cmd] of steps) {
    console.log(`[quality-gate] Running ${label}...`);
    execSync(cmd, { cwd: root, stdio: 'inherit' });
  }
  console.log('[quality-gate] ALL FULL CHECKS PASSED.');
}
