import assert from 'node:assert/strict';
import test from 'node:test';
import {
  buildDefaultDesktopPolicy,
  buildRecommendedPolicyReset,
  simulatePermissionCheck,
  summarizePolicyCapabilities,
} from '../src/pages/tools/policyHelpers.ts';
import type { PolicyProfile, WorkspaceItem } from '../src/api.ts';

function makePreset(level: 'low' | 'medium' | 'full'): PolicyProfile {
  return buildRecommendedPolicyReset({
    id: level,
    name: level,
    level,
    description: '',
    enabled_tools: {},
    shell_whitelist: [],
    proc_whitelist: [],
    allowed_apps: [],
    allowed_services: [],
    desktop_policy: buildDefaultDesktopPolicy(level),
    default_upstream_mode: 'deny_all',
    upstream_rules: {},
  });
}

test('summarizePolicyCapabilities produces plain human labels for low / medium / full presets', () => {
  const low = summarizePolicyCapabilities(makePreset('low'));
  assert.equal(low.find((x) => x.id === 'read')?.state, 'on');
  assert.equal(low.find((x) => x.id === 'write')?.state, 'off');
  assert.equal(low.find((x) => x.id === 'exec')?.state, 'off');
  // low only has readonly window/tree tools, should report off + '仅查窗口名' rather than scary desktop control
  assert.equal(low.find((x) => x.id === 'desktop')?.state, 'off');
  assert.equal(low.find((x) => x.id === 'desktop')?.statusText, '仅查窗口名');

  const medium = summarizePolicyCapabilities(makePreset('medium'));
  assert.equal(medium.find((x) => x.id === 'write')?.state, 'on');
  assert.equal(medium.find((x) => x.id === 'write')?.statusText, '允许（可撤销）');
  assert.equal(medium.find((x) => x.id === 'exec')?.state, 'off');
  assert.equal(medium.find((x) => x.id === 'desktop')?.state, 'partial');
  assert.equal(medium.find((x) => x.id === 'desktop')?.statusText, '后台静默点击');

  const full = summarizePolicyCapabilities(makePreset('full'));
  assert.equal(full.find((x) => x.id === 'exec')?.state, 'on');
  assert.ok(full.find((x) => x.id === 'exec')?.statusText.includes('白名单'));
  assert.equal(full.find((x) => x.id === 'desktop')?.state, 'on');
  assert.equal(full.find((x) => x.id === 'desktop')?.statusText, '可键鼠操作');
});

test('summarizePolicyCapabilities warns when command execution is enabled with empty whitelist', () => {
  const brokenExec = makePreset('low');
  brokenExec.enabled_tools.shell_exec = true;
  brokenExec.shell_whitelist = [];

  const summary = summarizePolicyCapabilities(brokenExec);
  const execRow = summary.find((x) => x.id === 'exec');
  assert.equal(execRow?.state, 'warn');
  assert.equal(execRow?.statusText, '未配允许名单');
});

test('simulatePermissionCheck diagnoses 3-gate pass/block states and 1-click fixes', () => {
  const rwWorkspaces: WorkspaceItem[] = [
    { name: 'app', path: '/demo/app', permission: 'RW' },
    { name: 'docs', path: '/demo/docs', permission: 'RO' },
  ];
  const roOnlyWorkspaces: WorkspaceItem[] = [
    { name: 'docs', path: '/demo/docs', permission: 'RO' },
  ];
  const medium = makePreset('medium');
  const full = makePreset('full');

  // 1. Global kill switch blocks everything
  const pausedRes = simulatePermissionCheck({
    scenario: 'read_code',
    paused: true,
    globalMode: 'readwrite',
    workspaces: rwWorkspaces,
    policy: full,
    policyLabel: '完全控制',
  });
  assert.equal(pausedRes.allowed, false);
  assert.equal(pausedRes.fixAction, 'resume_ai');

  // 2. Edit file blocked by global readonly switch
  const globalRoEdit = simulatePermissionCheck({
    scenario: 'edit_file',
    paused: false,
    globalMode: 'readonly',
    workspaces: rwWorkspaces,
    policy: medium,
    policyLabel: '可修改',
  });
  assert.equal(globalRoEdit.allowed, false);
  assert.equal(globalRoEdit.fixAction, 'enable_global');

  // 3. Edit file blocked when all workspaces are RO
  const roFoldersEdit = simulatePermissionCheck({
    scenario: 'edit_file',
    paused: false,
    globalMode: 'readwrite',
    workspaces: roOnlyWorkspaces,
    policy: medium,
    policyLabel: '可修改',
  });
  assert.equal(roFoldersEdit.allowed, false);
  assert.equal(roFoldersEdit.fixAction, 'go_folders');

  // 4. Edit file allowed when global RW + RW workspace + medium policy
  const okEdit = simulatePermissionCheck({
    scenario: 'edit_file',
    paused: false,
    globalMode: 'readwrite',
    workspaces: rwWorkspaces,
    policy: medium,
    policyLabel: '可修改',
  });
  assert.equal(okEdit.allowed, true);
  assert.equal(okEdit.gates.every((g) => g.passed), true);

  // 5. Run command on default medium offers 1-click enable_exec_with_cmds
  const mediumCmd = simulatePermissionCheck({
    scenario: 'run_cmd',
    paused: false,
    globalMode: 'readwrite',
    workspaces: rwWorkspaces,
    policy: medium,
    policyLabel: '可修改',
  });
  assert.equal(mediumCmd.allowed, false);
  assert.equal(mediumCmd.fixAction, 'enable_exec_with_cmds');

  // 6. Run command on full passes all 3 gates
  const fullCmd = simulatePermissionCheck({
    scenario: 'run_cmd',
    paused: false,
    globalMode: 'readwrite',
    workspaces: rwWorkspaces,
    policy: full,
    policyLabel: '完全控制',
  });
  assert.equal(fullCmd.allowed, true);
});
