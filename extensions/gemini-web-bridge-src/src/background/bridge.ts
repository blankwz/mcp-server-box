// mcp-server-box Gemini Web Bridge — MV3 Service Worker Module
// Bridges logged-in gemini.google.com tabs to local mcp-server-box via loopback WebSocket.

import {
  loadStoredSiteProfiles,
  saveStoredSiteProfiles,
  type WebAiSiteProfile,
} from '../shared/siteProfiles';
import { syncDynamicSiteScripts } from './dynamicScripts';
import { isQuotaSyncTab } from './quotaSync';
import { handleChatRequest } from './chatDispatch';
import { handleTabAction } from './tabActions';
import {
  getActiveTabsMap,
  isAllowedTargetUrl,
  isGeminiUsageUrl,
  scanWebAiTabs,
  setCachedSiteProfiles,
} from './tabScanner';

const DEFAULT_WS_URL = 'ws://127.0.0.1:18787/ws/gemini-web-ext';
const RECONNECT_ALARM = 'mcpbox-gemini-ext-keepalive';

let ws: WebSocket | null = null;
let wsState: 'disconnected' | 'connecting' | 'connected' = 'disconnected';
let lastError = '';
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

function detectDefaultBrowserLabel(clientId: string): string {
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent || '' : '';
  const family = /Edg\//i.test(ua)
    ? 'Edge'
    : /OPR\//i.test(ua)
      ? 'Opera'
      : /Vivaldi/i.test(ua)
        ? 'Vivaldi'
        : /Brave/i.test(ua)
          ? 'Brave'
          : 'Chrome';
  const suffix = clientId.replace(/^br_/, '').slice(0, 4) || '0000';
  return `${family}-${suffix}`;
}

async function getConfig(): Promise<{
  wsUrl: string;
  token: string;
  clientId: string;
  browserLabel: string;
}> {
  const data = await chrome.storage.local.get(['wsUrl', 'token', 'clientId', 'browserLabel']);
  let clientId = String(data.clientId || '').trim();
  if (!clientId) {
    clientId = `br_${Math.random().toString(36).slice(2, 10)}`;
    try {
      await chrome.storage.local.set({ clientId });
    } catch {
      // ignore storage error
    }
  }
  const customLabel = String(data.browserLabel || '').trim();
  return {
    wsUrl: String(data.wsUrl || DEFAULT_WS_URL).trim(),
    token: String(data.token || '').trim(),
    clientId,
    browserLabel: customLabel || detectDefaultBrowserLabel(clientId),
  };
}

function buildSocketUrl(base: string, token: string): string | null {
  try {
    const u = new URL(base);
    if (!['ws:', 'wss:'].includes(u.protocol)) {
      throw new Error('仅支持 ws:// 或 wss:// 协议');
    }
    if (!['127.0.0.1', 'localhost', '[::1]', '::1'].includes(u.hostname)) {
      throw new Error('出于安全限制，仅允许连接本机环回地址');
    }
    if (token) {
      u.searchParams.set('token', token);
    }
    return u.toString();
  } catch (e) {
    lastError = e instanceof Error ? e.message : String(e);
    return null;
  }
}

function sendJson(obj: Record<string, unknown>): void {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify(obj));
  }
}

async function pushTabsUpdate(): Promise<void> {
  const [tabs, cfg] = await Promise.all([scanWebAiTabs(), getConfig()]);
  sendJson({
    type: 'tabs_update',
    client_id: cfg.clientId,
    browser_label: cfg.browserLabel,
    tabs,
  });
}

function scheduleReconnect(): void {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    void connect();
  }, 4000);
}

async function connect(): Promise<void> {
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
    return;
  }
  const { wsUrl, token, clientId, browserLabel } = await getConfig();
  if (!token) {
    wsState = 'disconnected';
    lastError = '请先填入 mcp-server-box 的插件配对 Token';
    return;
  }
  const fullUrl = buildSocketUrl(wsUrl, token);
  if (!fullUrl) {
    wsState = 'disconnected';
    return;
  }

  wsState = 'connecting';
  lastError = '';
  let socket: WebSocket;
  try {
    socket = new WebSocket(fullUrl);
    ws = socket;
  } catch (e) {
    wsState = 'disconnected';
    lastError = e instanceof Error ? e.message : String(e);
    scheduleReconnect();
    return;
  }

  socket.onopen = async () => {
    if (ws !== socket) return;
    wsState = 'connected';
    lastError = '';
    const tabs = await scanWebAiTabs();
    if (ws !== socket) return;
    const version = (() => {
      try {
        return chrome.runtime.getManifest().version || '2.0.0';
      } catch {
        return '2.0.0';
      }
    })();
    sendJson({
      type: 'hello',
      version,
      client_id: clientId,
      browser_label: browserLabel,
      tabs,
    });
  };

  socket.onmessage = async (event) => {
    if (ws !== socket) return;
    let msg: Record<string, unknown>;
    try {
      msg = JSON.parse(String(event.data || '{}')) as Record<string, unknown>;
    } catch {
      return;
    }
    if (msg.type === 'ping') {
      sendJson({ type: 'pong' });
      return;
    }
    if (msg.type === 'profiles_sync' && Array.isArray(msg.profiles)) {
      const nextProfiles = msg.profiles as WebAiSiteProfile[];
      setCachedSiteProfiles(nextProfiles);
      void syncDynamicSiteScripts(nextProfiles);
      void saveStoredSiteProfiles(nextProfiles).then(async () => {
        const tabs = await scanWebAiTabs();
        for (const t of tabs) {
          void chrome.tabs
            .sendMessage(t.tab_id, { type: 'profiles_updated', profiles: nextProfiles })
            .catch(() => {});
        }
        sendJson({ type: 'tabs_update', tabs });
      });
      return;
    }
    if (msg.type === 'chat_request') {
      void handleChatRequest(msg, { sendJson, pushTabsUpdate });
      return;
    }
    if (msg.type === 'tab_action') {
      void handleTabAction(msg, { sendJson, pushTabsUpdate });
    }
  };

  socket.onerror = () => {
    if (ws !== socket) return;
    lastError = 'WebSocket 连接失败，请检查 mcp-server-box 是否运行及 Token 是否正确';
  };

  socket.onclose = (ev) => {
    if (ws !== socket) return;
    ws = null;
    wsState = 'disconnected';
    if (ev.code === 1008 || ev.code === 4001) {
      lastError = '配对 Token 校验失败或被拒绝';
    }
    scheduleReconnect();
  };
}

export function initBridge(): void {
  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg !== 'object') return undefined;

    if (msg.type === 'popup_status') {
      (async () => {
        const cfg = await getConfig();
        const tabs = await scanWebAiTabs();
        sendResponse({
          state: wsState,
          lastError,
          wsUrl: cfg.wsUrl,
          token: cfg.token,
          clientId: cfg.clientId,
          browserLabel: cfg.browserLabel,
          tabs,
        });
      })();
      return true;
    }

    if (msg.type === 'popup_save_and_connect') {
      (async () => {
        await chrome.storage.local.set({
          wsUrl: String(msg.wsUrl || DEFAULT_WS_URL).trim(),
          token: String(msg.token || '').trim(),
          browserLabel: String(msg.browserLabel || '').trim(),
        });
        if (reconnectTimer) {
          clearTimeout(reconnectTimer);
          reconnectTimer = null;
        }
        if (ws) {
          const oldWs = ws;
          ws = null;
          try {
            oldWs.close();
          } catch {
            // ignore
          }
        }
        await connect();
        sendResponse({ ok: true });
      })();
      return true;
    }

    if (msg.type === 'content_delta') {
      sendJson({
        type: 'chat_delta',
        request_id: msg.request_id,
        text: msg.text || '',
      });
    }
    return undefined;
  });

  let tabUpdateTimer: ReturnType<typeof setTimeout> | null = null;
  chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
    if (
      (changeInfo.status === 'complete' || Boolean(changeInfo.url)) &&
      tab.url &&
      isAllowedTargetUrl(tab.url) &&
      !isQuotaSyncTab(tabId) &&
      !isGeminiUsageUrl(tab.url)
    ) {
      if (tabUpdateTimer) clearTimeout(tabUpdateTimer);
      tabUpdateTimer = setTimeout(() => {
        tabUpdateTimer = null;
        void pushTabsUpdate();
      }, 250);
    }
  });

  chrome.tabs.onRemoved.addListener((tabId) => {
    if (getActiveTabsMap().has(tabId)) {
      void pushTabsUpdate();
    }
  });

  chrome.alarms.create(RECONNECT_ALARM, { periodInMinutes: 0.5 });
  chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === RECONNECT_ALARM) {
      if (!ws || ws.readyState !== WebSocket.OPEN) {
        void connect();
      } else {
        sendJson({ type: 'ping' });
        void pushTabsUpdate();
      }
    }
  });

  chrome.runtime.onStartup.addListener(() => {
    void connect();
  });

  chrome.runtime.onInstalled.addListener(() => {
    void connect();
  });

  void loadStoredSiteProfiles().then((profiles) => {
    setCachedSiteProfiles(profiles);
    void syncDynamicSiteScripts(profiles);
  });

  void connect();
}
