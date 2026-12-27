import assert from 'node:assert/strict';
import test from 'node:test';
import { buildZipBlob } from '../src/utils/simpleZip.ts';
import {
  computeFolderAccess,
  getPolicyBadgeColor,
  getPolicyDisplayName,
} from '../src/utils/terminology.ts';
import { fmtTokens, QUICK_PROMPTS } from '../src/pages/chat/chatTypes.ts';
import { CADENCE_OPTIONS, SIMPLE_TEMPLATE_COPY } from '../src/pages/bots/botFactoryTypes.ts';

test('buildZipBlob produces valid PKZIP header and EOCD signature', async () => {
  const blob = buildZipBlob([
    { path: '/README.md', content: 'hello mcp' },
    { path: 'nested/config.json', content: '{"ok":true}' },
  ]);
  assert.equal(blob.type, 'application/zip');
  const bytes = new Uint8Array(await blob.arrayBuffer());
  assert.ok(bytes.length > 60);
  // Local file header magic: PK\x03\x04
  assert.deepEqual(Array.from(bytes.slice(0, 4)), [0x50, 0x4b, 0x03, 0x04]);
  // EOCD magic at end: PK\x05\x06 (22 bytes before EOF)
  const eocdOffset = bytes.length - 22;
  assert.deepEqual(Array.from(bytes.slice(eocdOffset, eocdOffset + 4)), [0x50, 0x4b, 0x05, 0x06]);
});

test('policy display names and badge colors map known and fallback IDs', () => {
  assert.equal(getPolicyDisplayName('low'), '只看');
  assert.equal(getPolicyDisplayName('medium'), '可修改');
  assert.equal(getPolicyDisplayName('full'), '完全控制');
  assert.equal(getPolicyDisplayName('custom', '自定义'), '自定义');
  assert.equal(getPolicyBadgeColor('low'), 'green');
  assert.equal(getPolicyBadgeColor('medium'), 'orange');
  assert.equal(getPolicyBadgeColor('full'), 'red');
  assert.equal(getPolicyBadgeColor('custom'), 'geekblue');
});

test('computeFolderAccess enforces readonly global mode and RO workspace guardrails', () => {
  const roFolder = { name: 'docs', path: '/tmp/docs', permission: 'RO' as const };
  const rwFolder = { name: 'app', path: '/tmp/app', permission: 'RW' as const };
  const fullPolicy = {
    id: 'full',
    name: 'Full',
    level: 'full',
    enabled_tools: { fs_read: true, fs_write: true, shell_exec: true },
    shell_whitelist: ['git'],
    proc_whitelist: [],
    allowed_apps: [],
    allowed_services: [],
    desktop_policy: {
      max_mode: 'disabled' as const,
      require_confirmation: true,
      allowed_processes: [],
      blocked_window_keywords: [],
      redact_passwords: true,
      max_actions_per_minute: 30,
      blocked_hotkeys: [],
      sensitive_action_keywords: [],
      allow_url_navigation: false,
    },
  };

  // Global readonly blocks both edit and exec even for RW folder + full policy
  const globalRo = computeFolderAccess('readonly', rwFolder, fullPolicy);
  assert.equal(globalRo.view.allowed, true);
  assert.equal(globalRo.edit.allowed, false);
  assert.equal(globalRo.exec.allowed, false);

  // RO folder blocks edit in readwrite mode
  const folderRo = computeFolderAccess('readwrite', roFolder, fullPolicy);
  assert.equal(folderRo.view.allowed, true);
  assert.equal(folderRo.edit.allowed, false);

  // RW folder + readwrite global + full policy allows view, edit, and exec
  const fullAccess = computeFolderAccess('readwrite', rwFolder, fullPolicy);
  assert.equal(fullAccess.view.allowed, true);
  assert.equal(fullAccess.edit.allowed, true);
  assert.equal(fullAccess.exec.allowed, true);
});

test('fmtTokens formats small, K, and M counts accurately', () => {
  assert.equal(fmtTokens(undefined), '0');
  assert.equal(fmtTokens(0), '0');
  assert.equal(fmtTokens(-5), '0');
  assert.equal(fmtTokens(420), '420');
  assert.equal(fmtTokens(12_500), '12.5K');
  assert.equal(fmtTokens(2_450_000), '2.45M');
  assert.ok(QUICK_PROMPTS.length >= 4);
});

test('bot factory cadence options and template copy definitions are well-formed', () => {
  assert.equal(CADENCE_OPTIONS.length, 5);
  for (const opt of CADENCE_OPTIONS) {
    assert.ok(opt.cron.split(' ').length === 5, `expected 5-field cron for ${opt.value}`);
    assert.ok(opt.mins > 0);
  }
  assert.ok(SIMPLE_TEMPLATE_COPY['sre-watchdog']?.title);
  assert.ok(SIMPLE_TEMPLATE_COPY['nightly-coder']?.desc);
});
