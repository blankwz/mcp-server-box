#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const repoRoot = path.resolve(__dirname, '..');

const exe = path.join(repoRoot, 'mcp-server-box.exe');
if (!fs.existsSync(exe)) {
  console.error(`Binary not found: ${exe}`);
  process.exit(1);
}

const versionOut = execFileSync(exe, ['--version'], { encoding: 'utf8' }).trim();
console.log(`VERSION: ${versionOut}`);

const distIndex = fs.readFileSync(path.join(repoRoot, 'web', 'dist', 'index.html'), 'utf8');
const expectedBundle = (distIndex.match(/assets\/index-[^"']+\.js/) || [])[0] || '';

const port = 18787;
const child = spawn(exe, ['dev', '--port', String(port), '--no-open', '--show-console'], {
  cwd: repoRoot,
  stdio: 'ignore',
});

try {
  let ready = false;
  for (let i = 0; i < 30; i += 1) {
    await new Promise((r) => setTimeout(r, 300));
    try {
      const hRes = await fetch(`http://127.0.0.1:${port}/healthz`);
      if (hRes.ok) {
        const hText = await hRes.text();
        console.log(`HEALTHZ: ${hRes.status} ${hText}`);
        const rootHtml = await (await fetch(`http://127.0.0.1:${port}/`)).text();
        const embeddedBundle = (rootHtml.match(/assets\/index-[^"']+\.js/) || [])[0] || '';
        console.log(`EMBEDDED_BUNDLE: ${embeddedBundle}`);
        console.log(`EXPECTED_BUNDLE: ${expectedBundle}`);
        console.log(`BUNDLE_MATCH: ${embeddedBundle === expectedBundle}`);
        ready = true;
        break;
      }
    } catch {
      // retry until listening
    }
  }
  if (!ready) {
    console.error('TIMEOUT waiting for /healthz');
    process.exitCode = 1;
  }
} finally {
  child.kill();
}
