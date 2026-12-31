import test from 'node:test';
import assert from 'node:assert/strict';
import { isMagpieDependentPlugin } from '../src/utils/magpiePluginsMeta.ts';

test('isMagpieDependentPlugin marks only full Magpie-dependent plugins with <MG>', () => {
  assert.equal(isMagpieDependentPlugin('ai-chat'), true);
  assert.equal(isMagpieDependentPlugin('builtin:ai-chat'), true);
  assert.equal(isMagpieDependentPlugin({ id: 'sessions-usage', spec: 'builtin:sessions-usage' }), true);
  assert.equal(isMagpieDependentPlugin({ id: 'custom', spec: 'builtin:ai-chat' }), true);

  // Provider itself and standalone / partially dependent plugins must NOT get <MG>
  assert.equal(isMagpieDependentPlugin('magpie-gateway'), false);
  assert.equal(isMagpieDependentPlugin('builtin:magpie-gateway'), false);
  assert.equal(isMagpieDependentPlugin('ops-toolbox'), false);
  assert.equal(isMagpieDependentPlugin('channels'), false);
  assert.equal(isMagpieDependentPlugin('gemini-api'), false);
  assert.equal(isMagpieDependentPlugin('gemini-web'), false);
  assert.equal(isMagpieDependentPlugin('bot-factory'), false);
  assert.equal(isMagpieDependentPlugin(null), false);
  assert.equal(isMagpieDependentPlugin(undefined), false);
});
