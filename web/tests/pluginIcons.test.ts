import assert from 'node:assert/strict';
import test from 'node:test';
import { getPluginIconTone, resolvePluginIconKey } from '../src/utils/pluginIconsMeta.ts';

test('all 13 built-in plugins resolve to their own distinct bespoke icon keys', () => {
  const builtinIds = [
    'ai-chat',
    'sessions-usage',
    'magpie-gateway',
    'quick-phrases',
    'tunnel',
    'protocol-bridge',
    'rustxng',
    'ops-toolbox',
    'channels',
    'gemini-api',
    'gemini-web',
    'batch-pipeline',
    'bot-factory',
  ] as const;

  const keys = new Set<string>();
  for (const id of builtinIds) {
    const key = resolvePluginIconKey(id, 'page', `builtin:${id}`);
    assert.equal(key, id, `expected ${id} to resolve to bespoke icon key ${id}`);
    keys.add(key);
    const tone = getPluginIconTone(id, 'page', `builtin:${id}`);
    assert.ok(tone.length > 0);
  }
  assert.equal(keys.size, builtinIds.length, 'every built-in plugin must have a unique icon key');
});

test('virtual routes and community discover plugins resolve to semantic icon keys even without icon field', () => {
  assert.equal(resolvePluginIconKey(null, 'page', 'chat-hub'), 'chat-hub');
  assert.equal(resolvePluginIconKey(null, 'page', 'bridge-console'), 'gemini-web');
  assert.equal(
    resolvePluginIconKey(null, 'page', '@magpie-community/page-feishu-sidebar'),
    'feishu'
  );
  assert.equal(
    resolvePluginIconKey(null, 'page', '@magpie-community/page-free-tokens'),
    'free-tokens'
  );
  assert.equal(
    resolvePluginIconKey(null, 'middleware', '@magpie-community/middleware-word-guard'),
    'word-guard'
  );
  assert.equal(getPluginIconTone(null, 'middleware', 'custom-filter'), 'rose');
});
