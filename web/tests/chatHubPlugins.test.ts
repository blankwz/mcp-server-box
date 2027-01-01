import test from 'node:test';
import assert from 'node:assert/strict';
import {
  BRIDGE_CONSOLE_VIRTUAL_ID,
  CHAT_HUB_VIRTUAL_ID,
  aggregateNavPlugins,
  computeChatHubAvailability,
  isBridgeConsoleRouteId,
  isChatHubPlugin,
  isChatHubRouteId,
  normalizePluginTransitionKey,
  resolveChatHubRouteIntent,
} from '../src/utils/chatHubPluginsMeta.ts';

function mkPlugins(flags: { aiChat?: boolean; geminiWeb?: boolean; botFactory?: boolean }) {
  return [
    { id: 'ai-chat', spec: 'builtin:ai-chat', enabled: Boolean(flags.aiChat) },
    { id: 'gemini-web', spec: 'builtin:gemini-web', enabled: Boolean(flags.geminiWeb) },
    { id: 'bot-factory', spec: 'builtin:bot-factory', enabled: Boolean(flags.botFactory) },
    { id: 'tunnel', spec: 'builtin:tunnel', enabled: true },
  ];
}

test('isChatHubRouteId and isChatHubPlugin recognize virtual and built-in IDs', () => {
  assert.equal(isChatHubRouteId('chat-hub'), true);
  assert.equal(isChatHubRouteId('ai-chat'), true);
  assert.equal(isChatHubRouteId('builtin:gemini-web'), true);
  assert.equal(isChatHubRouteId('bot-factory'), true);
  assert.equal(isChatHubRouteId('tunnel'), false);
  assert.equal(isChatHubRouteId(''), false);

  assert.equal(isBridgeConsoleRouteId(BRIDGE_CONSOLE_VIRTUAL_ID), true);
  assert.equal(isBridgeConsoleRouteId('gemini-web-console'), true);
  assert.equal(isBridgeConsoleRouteId('chat-hub'), false);
  assert.equal(isBridgeConsoleRouteId('gemini-web'), false);
  assert.equal(isChatHubRouteId(BRIDGE_CONSOLE_VIRTUAL_ID), false);

  assert.equal(isChatHubPlugin({ id: 'ai-chat' }), true);
  assert.equal(isChatHubPlugin({ spec: 'builtin:bot-factory' }), true);
  assert.equal(isChatHubPlugin({ id: 'chat-hub' }), false);
  assert.equal(isChatHubPlugin({ id: 'sessions-usage' }), false);
});

test('normalizePluginTransitionKey keeps Chat Hub routes identical to prevent AppShell remount', () => {
  const kHub = normalizePluginTransitionKey('plugin', '', 'chat-hub');
  const kAi = normalizePluginTransitionKey('plugin', '', 'ai-chat');
  const kGw = normalizePluginTransitionKey('plugin', '', 'gemini-web');
  const kBot = normalizePluginTransitionKey('plugin', '', 'bot-factory');
  const kTunnel = normalizePluginTransitionKey('plugin', '', 'tunnel');

  assert.equal(kHub, `plugin::${CHAT_HUB_VIRTUAL_ID}`);
  assert.equal(kAi, kHub);
  assert.equal(kGw, kHub);
  assert.equal(kBot, kHub);
  assert.equal(kTunnel, 'plugin::tunnel');
});

test('8+1 plugin enable/disable degradation matrix behaves accurately', () => {
  // 1: all 3 enabled
  const m1 = computeChatHubAvailability(mkPlugins({ aiChat: true, geminiWeb: true, botFactory: true }));
  assert.equal(m1.anyEnabled, true);
  assert.equal(m1.showSectionSwitcher, true);
  assert.equal(m1.defaultSection, 'direct');
  assert.equal(m1.defaultChannel, 'magpie');

  // 2: ai-chat + gemini-web only (no bot)
  const m2 = computeChatHubAvailability(mkPlugins({ aiChat: true, geminiWeb: true, botFactory: false }));
  assert.equal(m2.showSectionSwitcher, false);
  assert.equal(m2.defaultSection, 'direct');
  const r2Bot = resolveChatHubRouteIntent({ id: 'bot-factory' }, m2);
  assert.equal(r2Bot.section, 'direct');
  assert.equal(r2Bot.degradedFrom, 'bot-factory');

  // 3: ai-chat + bot-factory only (no gemini-web)
  const m3 = computeChatHubAvailability(mkPlugins({ aiChat: true, geminiWeb: false, botFactory: true }));
  assert.equal(m3.showSectionSwitcher, true);
  const r3Gw = resolveChatHubRouteIntent({ id: 'gemini-web' }, m3);
  assert.equal(r3Gw.section, 'direct');
  assert.equal(r3Gw.channel, 'magpie');
  assert.equal(r3Gw.degradedFrom, 'gemini-web');

  // 4: ai-chat only
  const m4 = computeChatHubAvailability(mkPlugins({ aiChat: true }));
  assert.equal(m4.showSectionSwitcher, false);
  assert.equal(m4.defaultSection, 'direct');
  assert.equal(m4.defaultChannel, 'magpie');

  // 5: gemini-web + bot-factory (no ai-chat)
  const m5 = computeChatHubAvailability(mkPlugins({ geminiWeb: true, botFactory: true }));
  assert.equal(m5.showSectionSwitcher, true);
  assert.equal(m5.defaultSection, 'direct');
  assert.equal(m5.defaultChannel, 'gemini-web');
  const r5Ai = resolveChatHubRouteIntent({ id: 'ai-chat' }, m5);
  assert.equal(r5Ai.section, 'direct');
  assert.equal(r5Ai.channel, 'gemini-web');
  assert.equal(r5Ai.degradedFrom, 'ai-chat');

  // 6: gemini-web only
  const m6 = computeChatHubAvailability(mkPlugins({ geminiWeb: true }));
  assert.equal(m6.showSectionSwitcher, false);
  assert.equal(m6.defaultSection, 'direct');
  assert.equal(m6.defaultChannel, 'gemini-web');

  // 7: bot-factory only
  const m7 = computeChatHubAvailability(mkPlugins({ botFactory: true }));
  assert.equal(m7.showSectionSwitcher, false);
  assert.equal(m7.directEnabled, false);
  assert.equal(m7.defaultSection, 'bot');
  const r7Ai = resolveChatHubRouteIntent({ id: 'ai-chat' }, m7);
  assert.equal(r7Ai.section, 'bot');
  assert.equal(r7Ai.degradedFrom, 'ai-chat');

  // 8: none enabled
  const m8 = computeChatHubAvailability(mkPlugins({}));
  assert.equal(m8.anyEnabled, false);
  assert.deepEqual(m8.enabledPluginIds, []);
  assert.deepEqual(m8.disabledPluginIds, ['ai-chat', 'gemini-web', 'bot-factory']);

  // 9: ai-chat + gemini-web enabled, but Magpie gateway disabled -> prefer gemini-web on generic hub route
  const r9 = resolveChatHubRouteIntent({ id: 'chat-hub' }, m1, { magpieGatewayEnabled: false });
  assert.equal(r9.section, 'direct');
  assert.equal(r9.channel, 'gemini-web');
  assert.equal(r9.degradedFrom, undefined);

  // Explicit ai-chat / channel=magpie stays on magpie even when Magpie gateway is off (shows enable banner)
  const r9Explicit = resolveChatHubRouteIntent({ id: 'ai-chat' }, m1, { magpieGatewayEnabled: false });
  assert.equal(r9Explicit.section, 'direct');
  assert.equal(r9Explicit.channel, 'magpie');

  // Deep link open modal parameter is preserved through intent resolution
  const rModal = resolveChatHubRouteIntent({ id: 'gemini-web', open: 'profiles' }, m1);
  assert.equal(rModal.section, 'direct');
  assert.equal(rModal.channel, 'gemini-web');
  assert.equal(rModal.openModal, 'profiles');
});

test('aggregateNavPlugins collapses 1..3 enabled Chat Hub plugins into 1 virtual entry in place', () => {
  const enabled = [
    { id: 'ai-chat', enabled: true },
    { id: 'sessions-usage', enabled: true },
    { id: 'bot-factory', enabled: true },
    { id: 'gemini-web', enabled: true },
    { id: 'tunnel', enabled: true },
  ];
  const agg = aggregateNavPlugins(enabled);
  assert.equal(agg.length, 3);
  assert.equal(agg[0].kind, 'chat-hub');
  if (agg[0].kind === 'chat-hub') {
    assert.equal(agg[0].plugins.length, 3);
  }
  assert.equal(agg[1].kind, 'plugin');
  assert.equal(agg[1].id, 'sessions-usage');
  assert.equal(agg[2].id, 'tunnel');

  const noHub = aggregateNavPlugins([{ id: 'tunnel', enabled: true }]);
  assert.equal(noHub.length, 1);
  assert.equal(noHub[0].kind, 'plugin');
});
