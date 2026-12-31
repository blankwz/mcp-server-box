import test from 'node:test';
import assert from 'node:assert/strict';
import {
  applyAutoMcpPrefix,
  isNeedReloadTabError,
  mapDomMessagesToItems,
} from '../src/pages/geminiWeb/geminiWebUtils.ts';

test('applyAutoMcpPrefix injects @MCP name and deduplicates case-insensitively', () => {
  assert.equal(applyAutoMcpPrefix('hello', true, 'McpHome'), '@McpHome hello');
  assert.equal(applyAutoMcpPrefix('hello', true, '@McpHome'), '@McpHome hello');
  assert.equal(applyAutoMcpPrefix('hello', false, 'McpHome'), 'hello');
  assert.equal(applyAutoMcpPrefix('hello', true, '   '), 'hello');
  assert.equal(applyAutoMcpPrefix('@McpHome hello', true, 'McpHome'), '@McpHome hello');
  assert.equal(applyAutoMcpPrefix('@mcphome\nhello', true, 'McpHome'), '@mcphome\nhello');
  assert.equal(applyAutoMcpPrefix('test', true, 'Mcp.Home+1'), '@Mcp.Home+1 test');
  assert.equal(applyAutoMcpPrefix('@Mcp.Home+1 test', true, 'Mcp.Home+1'), '@Mcp.Home+1 test');
});

test('isNeedReloadTabError matches MV3 disconnect messages and ignores unrelated errors', () => {
  assert.equal(
    isNeedReloadTabError('页面内容脚本尚未注入，请刷新已打开的 gemini.google.com 标签页后再试'),
    true
  );
  assert.equal(isNeedReloadTabError('Could not establish connection. Receiving end does not exist.'), true);
  assert.equal(isNeedReloadTabError('等待 Gemini 网页响应超时（180s）'), false);
  assert.equal(isNeedReloadTabError('检测到 Chrome 标签页已切换到其他会话'), false);
});

test('mapDomMessagesToItems filters blank entries and preserves role/model mapping', () => {
  const items = mapDomMessagesToItems(
    [
      { role: 'user', content: 'hi' },
      { role: 'assistant', content: '   ' },
      { role: 'assistant', content: 'hello **world**' },
    ],
    'Neon'
  );
  assert.equal(items.length, 2);
  assert.equal(items[0].role, 'user');
  assert.equal(items[0].model, undefined);
  assert.equal(items[1].role, 'assistant');
  assert.equal(items[1].content, 'hello **world**');
  assert.equal(items[1].model, 'Neon');
});
