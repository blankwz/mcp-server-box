import assert from 'node:assert/strict';
import test from 'node:test';
import {
  buildExtTabModelId,
  buildExtTabQuery,
  findExtTabByKey,
  getExtTabKey,
  type ExtTabInfo,
} from '../src/pages/geminiWeb/geminiWebTypes.ts';

test('multi-browser colliding tab_ids produce unique keys, queries, model IDs and isolated session maps', () => {
  const tabs: ExtTabInfo[] = [
    {
      tab_id: 10,
      url: 'https://gemini.google.com/app/chrome_s1',
      title: 'Chrome Tab 10',
      model: '2.5 Pro',
      busy: false,
      connection_id: 'conn_chrome',
      client_id: 'br_chrome',
      browser_label: 'Chrome-主号',
      site_id: 'gemini',
    },
    {
      tab_id: 20,
      url: 'https://gemini.google.com/app/chrome_s2',
      title: 'Chrome Tab 20',
      model: '2.5 Flash',
      busy: false,
      connection_id: 'conn_chrome',
      client_id: 'br_chrome',
      browser_label: 'Chrome-主号',
      site_id: 'gemini',
    },
    {
      tab_id: 10,
      url: 'https://gemini.google.com/app/edge_s1',
      title: 'Edge Tab 10',
      model: '2.5 Pro',
      busy: false,
      connection_id: 'conn_edge',
      client_id: 'br_edge',
      browser_label: 'Edge-工作号',
      site_id: 'gemini',
    },
    {
      tab_id: 20,
      url: 'https://gemini.google.com/app/edge_s2',
      title: 'Edge Tab 20',
      model: '2.5 Flash',
      busy: false,
      connection_id: 'conn_edge',
      client_id: 'br_edge',
      browser_label: 'Edge-工作号',
      site_id: 'gemini',
    },
  ];

  const keys = tabs.map(getExtTabKey);
  assert.equal(new Set(keys).size, 4, 'all 4 (conn_id, tab_id) keys must be unique');
  assert.equal(keys[0], 'conn_chrome:10');
  assert.equal(keys[2], 'conn_edge:10');

  // Verify isolated session caches per composite key
  const sessionsByTab: Record<string, string[]> = {};
  sessionsByTab[keys[0]] = ['chrome_t10_s1', 'chrome_t10_s2'];
  sessionsByTab[keys[2]] = ['edge_t10_s1', 'edge_t10_s2'];
  assert.deepEqual(sessionsByTab['conn_chrome:10'], ['chrome_t10_s1', 'chrome_t10_s2']);
  assert.deepEqual(sessionsByTab['conn_edge:10'], ['edge_t10_s1', 'edge_t10_s2']);

  // Verify query strings and model IDs disambiguate colliding tab_id=10
  assert.equal(buildExtTabQuery(tabs[0]), '?conn_id=conn_chrome');
  assert.equal(buildExtTabQuery(tabs[2]), '?conn_id=conn_edge');
  assert.equal(buildExtTabModelId(tabs[0]), 'gemini-ext-tab-conn_chrome:10');
  assert.equal(buildExtTabModelId(tabs[2]), 'gemini-ext-tab-conn_edge:10');

  // Exact lookup by key never cross-matches the other browser
  assert.equal(findExtTabByKey(tabs, 'conn_edge:10')?.browser_label, 'Edge-工作号');
  assert.equal(findExtTabByKey(tabs, 'conn_chrome:10')?.browser_label, 'Chrome-主号');
  assert.equal(findExtTabByKey(tabs, 'conn_missing:10'), null);

  // Reconnect simulation: Edge gets new conn_id ("conn_edge_v2") while keeping client_id ("br_edge")
  const afterReconnect: ExtTabInfo[] = [
    tabs[0],
    tabs[1],
    { ...tabs[2], connection_id: 'conn_edge_v2' },
    { ...tabs[3], connection_id: 'conn_edge_v2' },
  ];
  const rebound = afterReconnect.find((t) => t.client_id === 'br_edge' && t.tab_id === 10);
  assert.ok(rebound);
  assert.equal(getExtTabKey(rebound), 'conn_edge_v2:10');
  assert.equal(rebound.browser_label, 'Edge-工作号');
});
