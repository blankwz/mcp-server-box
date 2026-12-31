import assert from 'node:assert/strict';
import test from 'node:test';
import { enqueueTabOp, getTabQueueDepth } from '../src/background/tabQueue.ts';
import { collectDynamicMatchPatterns } from '../src/background/dynamicScripts.ts';
import {
  DEFAULT_GEMINI_PROFILE,
  matchSiteProfile,
  type WebAiSiteProfile,
} from '../src/shared/siteProfiles.ts';

test('tabQueue serializes operations on same tab and isolates errors', async () => {
  const order: string[] = [];
  const p1 = enqueueTabOp(101, async () => {
    order.push('start-1');
    await new Promise((r) => setTimeout(r, 30));
    order.push('end-1');
    return 'ok-1';
  });
  const p2 = enqueueTabOp(101, async () => {
    order.push('start-2');
    throw new Error('boom');
  });
  const p3 = enqueueTabOp(101, async () => {
    order.push('start-3');
    return 'ok-3';
  });

  assert.ok(getTabQueueDepth(101) >= 2);
  assert.equal(await p1, 'ok-1');
  await assert.rejects(p2, /boom/);
  assert.equal(await p3, 'ok-3');
  assert.equal(getTabQueueDepth(101), 0);
  assert.deepEqual(order, ['start-1', 'end-1', 'start-2', 'start-3']);
});

test('tabQueue allows parallel execution across different tabs', async () => {
  const events: string[] = [];
  await Promise.all([
    enqueueTabOp(201, async () => {
      events.push('a-start');
      await new Promise((r) => setTimeout(r, 25));
      events.push('a-end');
    }),
    enqueueTabOp(202, async () => {
      events.push('b-start');
      await new Promise((r) => setTimeout(r, 5));
      events.push('b-end');
    }),
  ]);
  assert.equal(events[0], 'a-start');
  assert.equal(events[1], 'b-start');
});

test('matchSiteProfile respects enabled flag, host_patterns, and ignore_path_regex', () => {
  const custom: WebAiSiteProfile = {
    ...DEFAULT_GEMINI_PROFILE,
    id: 'chatgpt',
    name: 'ChatGPT',
    enabled: true,
    host_patterns: ['chatgpt.com'],
    ignore_path_regex: '^/(auth|settings)',
  };
  const disabled: WebAiSiteProfile = {
    ...custom,
    id: 'claude',
    host_patterns: ['claude.ai'],
    enabled: false,
  };
  const list = [DEFAULT_GEMINI_PROFILE, custom, disabled];

  assert.equal(matchSiteProfile('https://gemini.google.com/app', list)?.id, 'gemini');
  assert.equal(matchSiteProfile('https://gemini.google.com/usage', list), null);
  assert.equal(matchSiteProfile('https://chatgpt.com/c/abc123', list)?.id, 'chatgpt');
  assert.equal(matchSiteProfile('https://chatgpt.com/settings', list), null);
  assert.equal(matchSiteProfile('https://claude.ai/chat/1', list), null);
});

test('collectDynamicMatchPatterns filters static manifest hosts and disabled profiles', () => {
  const profiles: WebAiSiteProfile[] = [
    DEFAULT_GEMINI_PROFILE,
    {
      ...DEFAULT_GEMINI_PROFILE,
      id: 'chatgpt',
      enabled: true,
      host_patterns: ['chatgpt.com', 'https://chat.openai.com/'],
    },
    {
      ...DEFAULT_GEMINI_PROFILE,
      id: 'claude',
      enabled: false,
      host_patterns: ['claude.ai'],
    },
  ];
  assert.deepEqual(collectDynamicMatchPatterns(profiles), [
    'https://chatgpt.com/*',
    'https://chat.openai.com/*',
  ]);
});

test('matchSiteProfile handles wildcard subdomain patterns and invalid URLs safely', () => {
  const wildcard: WebAiSiteProfile = {
    ...DEFAULT_GEMINI_PROFILE,
    id: 'corp_ai',
    enabled: true,
    host_patterns: ['*.internal.example.com'],
    ignore_path_regex: '',
  };
  assert.equal(matchSiteProfile('https://chat.internal.example.com/c/1', [wildcard])?.id, 'corp_ai');
  assert.equal(matchSiteProfile('not-a-valid-url', [wildcard]), null);
});
