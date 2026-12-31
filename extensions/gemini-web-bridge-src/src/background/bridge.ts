// mcp-server-box Gemini Web Bridge — MV3 Service Worker Module
// Bridges logged-in gemini.google.com tabs to local mcp-server-box via loopback WebSocket.

import type { BridgeTabInfo } from '../shared/types';
import {
  DEFAULT_GEMINI_PROFILE,
  loadStoredSiteProfiles,
  matchSiteProfile,
  saveStoredSiteProfiles,
  type WebAiSiteProfile,
} from '../shared/siteProfiles';
import { isQuotaSyncTab } from './quotaSync';

const DEFAULT_WS_URL = 'ws://127.0.0.1:18787/ws/gemini-web-ext';
const RECONNECT_ALARM = 'mcpbox-gemini-ext-keepalive';

let ws: WebSocket | null = null;
let wsState: 'disconnected' | 'connecting' | 'connected' = 'disconnected';
let lastError = '';
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
let activeTabs = new Map<number, BridgeTabInfo>();
let cachedSiteProfiles: WebAiSiteProfile[] = [DEFAULT_GEMINI_PROFILE];
const tabQueues = new Map<number, Promise<unknown>>();
const tabQueueDepths = new Map<number, number>();

function getTabQueueDepth(tabId: number): number {
  return tabQueueDepths.get(tabId) || 0;
}

function enqueueTabOp<T>(tabId: number, fn: () => Promise<T>): Promise<T> {
  const prevDepth = tabQueueDepths.get(tabId) || 0;
  tabQueueDepths.set(tabId, prevDepth + 1);
  const prev = tabQueues.get(tabId) || Promise.resolve();
  const run = prev.then(fn, fn);
  const settled = run.finally(() => {
    const nextDepth = Math.max(0, (tabQueueDepths.get(tabId) || 1) - 1);
    if (nextDepth === 0) {
      tabQueueDepths.delete(tabId);
    } else {
      tabQueueDepths.set(tabId, nextDepth);
    }
    if (tabQueues.get(tabId) === settled) {
      tabQueues.delete(tabId);
    }
  });
  tabQueues.set(tabId, settled);
  return run;
}

async function ensureProfilesLoaded(): Promise<WebAiSiteProfile[]> {
  cachedSiteProfiles = await loadStoredSiteProfiles();
  return cachedSiteProfiles;
}

async function getConfig(): Promise<{ wsUrl: string; token: string }> {
  const data = await chrome.storage.local.get(['wsUrl', 'token']);
  return {
    wsUrl: (String(data.wsUrl || DEFAULT_WS_URL)).trim(),
    token: (String(data.token || '')).trim(),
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

function isGeminiUsageUrl(url?: string): boolean {
  if (!url) return false;
  try {
    const parsed = new URL(url);
    return parsed.hostname === 'gemini.google.com' && /\/usage(?:\/|$)/i.test(parsed.pathname);
  } catch {
    return false;
  }
}

async function scanGeminiTabs(): Promise<BridgeTabInfo[]> {
  const profiles = await ensureProfilesLoaded();
  const urlPatterns = new Set<string>(['https://gemini.google.com/*']);
  for (const p of profiles) {
    if (!p.enabled) continue;
    for (const h of p.host_patterns || []) {
      const clean = String(h || '').trim().toLowerCase();
      if (clean) urlPatterns.add(`https://${clean}/*`);
    }
  }
  const tabs = await chrome.tabs.query({ url: Array.from(urlPatterns) });
  const next = new Map<number, BridgeTabInfo>();
  for (const tab of tabs) {
    if (!tab.id) continue;
    // Skip temporary quota-sync background tabs and ignored paths (e.g. /usage)
    if (isQuotaSyncTab(tab.id)) continue;
    if (isGeminiUsageUrl(tab.url)) continue;
    const matchedProfile = matchSiteProfile(tab.url || '', profiles);
    if (!matchedProfile) continue;

    let model = matchedProfile.id === 'gemini' ? 'gemini-web' : matchedProfile.id;
    let busy = false;
    try {
      const info = await chrome.tabs.sendMessage(tab.id, { type: 'probe' });
      if (info && typeof info === 'object') {
        if (info.model) model = String(info.model);
        busy = Boolean(info.busy);
      }
    } catch {
      // Content script may still be loading
    }
    next.set(tab.id, {
      tab_id: tab.id,
      url: tab.url || '',
      title: tab.title || matchedProfile.name || 'Web AI',
      model,
      busy,
      site_id: matchedProfile.id,
      queue_depth: getTabQueueDepth(tab.id),
    });
  }
  activeTabs = next;
  return Array.from(activeTabs.values());
}

function sendJson(obj: Record<string, unknown>): void {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify(obj));
  }
}

async function pushTabsUpdate(): Promise<void> {
  const tabs = await scanGeminiTabs();
  sendJson({ type: 'tabs_update', tabs });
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
  const { wsUrl, token } = await getConfig();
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
    const tabs = await scanGeminiTabs();
    if (ws !== socket) return;
    const version = (() => {
      try {
        return chrome.runtime.getManifest().version || '2.0.0';
      } catch {
        return '2.0.0';
      }
    })();
    sendJson({ type: 'hello', version, tabs });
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
      cachedSiteProfiles = nextProfiles;
      void saveStoredSiteProfiles(nextProfiles).then(async () => {
        const tabs = await scanGeminiTabs();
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
      void handleChatRequest(msg);
      return;
    }
    if (msg.type === 'tab_action') {
      void handleTabAction(msg);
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

function friendlyTabError(err: unknown): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (
    msg.includes('Receiving end does not exist') ||
    msg.includes('Could not establish connection')
  ) {
    return '页面内容脚本尚未注入，请刷新已打开的 gemini.google.com 标签页后再试';
  }
  return msg;
}

async function handleTabAction(msg: Record<string, unknown>): Promise<void> {
  const request_id = String(msg.request_id || '');
  const tab_id = typeof msg.tab_id === 'number' ? msg.tab_id : undefined;
  const action = String(msg.action || '');
  const model = String(msg.model || '');
  const navUrl = String(msg.url || '');

  const tabs = await scanGeminiTabs();
  const target =
    tab_id != null ? tabs.find((t) => t.tab_id === tab_id) : tabs[0];
  if (!target) {
    sendJson({
      type: 'action_result',
      request_id,
      ok: false,
      error: tab_id != null ? `未找到目标 Chrome 标签页 #${tab_id}（可能已关闭）` : '未找到目标 Gemini 标签页',
    });
    return;
  }
  if (action === 'stop') {
    // Stop bypasses per-tab queue so the user can abort an active generation immediately
    try {
      const res = await chrome.tabs.sendMessage(target.tab_id, { type: 'stop_chat' });
      sendJson({
        type: 'action_result',
        request_id,
        ok: Boolean(res && res.ok),
        error: (res && res.error) || '',
        data: {},
      });
    } catch (e) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await pushTabsUpdate();
    }
    return;
  }

  await enqueueTabOp(target.tab_id, async () => {
    await executeQueuedTabAction(target, request_id, action, model, navUrl);
  });
}

async function executeQueuedTabAction(
  target: BridgeTabInfo,
  request_id: string,
  action: string,
  model: string,
  navUrl: string
): Promise<void> {
  const isAllowedTargetUrl = (u: string) =>
    u.startsWith('https://gemini.google.com/') ||
    Boolean(matchSiteProfile(u, cachedSiteProfiles));
  if (action === 'reload') {
    try {
      await chrome.tabs.reload(target.tab_id);
      let sawLoading = false;
      for (let i = 0; i < 25; i++) {
        await new Promise((r) => setTimeout(r, 300));
        const updated = await chrome.tabs.get(target.tab_id);
        if (updated.status === 'loading') {
          sawLoading = true;
        } else if (updated.status === 'complete' && (sawLoading || i >= 3)) {
          break;
        }
      }
      // Actively probe until the newly injected content script responds
      let scriptReady = false;
      for (let attempt = 0; attempt < 15; attempt++) {
        await new Promise((r) => setTimeout(r, 400));
        try {
          const info = await chrome.tabs.sendMessage(target.tab_id, { type: 'probe' });
          if (info && typeof info === 'object') {
            scriptReady = true;
            break;
          }
        } catch {
          // Content script still mounting
        }
      }
      sendJson({
        type: 'action_result',
        request_id,
        ok: true,
        error: '',
        data: { reloaded: true, ready: scriptReady, tab_id: target.tab_id },
      });
    } catch (e) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await pushTabsUpdate();
    }
    return;
  }
  if (action === 'navigate') {
    if (!isAllowedTargetUrl(navUrl)) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: '仅允许跳转到已启用 Web AI 站点配方中的会话地址',
      });
      return;
    }
    try {
      await chrome.tabs.update(target.tab_id, { url: navUrl });
      sendJson({
        type: 'action_result',
        request_id,
        ok: true,
        error: '',
        data: { url: navUrl },
      });
    } catch (e) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await pushTabsUpdate();
    }
    return;
  }
  if (action === 'open_session') {
    if (!isAllowedTargetUrl(navUrl)) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: '仅允许打开已启用 Web AI 站点配方中的会话地址',
      });
      return;
    }
    try {
      let res = await chrome.tabs.sendMessage(target.tab_id, {
        type: 'open_session',
        url: navUrl,
      });
      if (res && res.need_tab_navigate) {
        await chrome.tabs.update(target.tab_id, { url: navUrl });
        // Wait for tab load complete (up to 6s) then poll until DOM messages render
        let sawLoading = false;
        for (let i = 0; i < 20; i++) {
          await new Promise((r) => setTimeout(r, 300));
          const updated = await chrome.tabs.get(target.tab_id);
          if (updated.status === 'loading') {
            sawLoading = true;
          } else if (updated.status === 'complete' && (sawLoading || i >= 3)) {
            break;
          }
        }
        let navRes: Record<string, unknown> | null = null;
        let emptyOkCount = 0;
        for (let attempt = 0; attempt < 8; attempt++) {
          await new Promise((r) => setTimeout(r, 550));
          try {
            const polled = await chrome.tabs.sendMessage(target.tab_id, { type: 'read_messages' });
            if (polled && polled.ok) {
              navRes = polled;
              if (Array.isArray(polled.messages) && polled.messages.length > 0) {
                break;
              }
              emptyOkCount += 1;
              if (emptyOkCount >= 3) break;
            }
          } catch {
            // Content script may still be initializing
          }
        }
        res = navRes || { ok: true, cid: '', url: navUrl, title: '', messages: [] };
      }
      sendJson({
        type: 'action_result',
        request_id,
        ok: Boolean(res && res.ok),
        error: (res && res.error) || '',
        data: {
          cid: (res && res.cid) || '',
          url: (res && res.url) || navUrl,
          title: (res && res.title) || '',
          messages: Array.isArray(res && res.messages) ? res.messages : [],
        },
      });
    } catch (e) {
      sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await pushTabsUpdate();
    }
    return;
  }
  const msgType =
    action === 'stop'
      ? 'stop_chat'
      : action === 'list_models'
        ? 'list_models'
        : action === 'switch_model'
          ? 'switch_model'
          : action === 'list_sessions'
            ? 'list_sessions'
            : action === 'read_messages'
              ? 'read_messages'
              : 'new_chat';
  try {
    const res = await chrome.tabs.sendMessage(target.tab_id, {
      type: msgType,
      model,
    });
    sendJson({
      type: 'action_result',
      request_id,
      ok: Boolean(res && res.ok),
      error: (res && res.error) || '',
      data: {
        model: (res && res.model) || '',
        current: (res && res.current) || '',
        models: Array.isArray(res && res.models) ? res.models : [],
        sessions: Array.isArray(res && res.sessions) ? res.sessions : [],
        current_cid: (res && res.current_cid) || '',
        current_url: (res && res.current_url) || '',
        cid: (res && res.cid) || '',
        url: (res && res.url) || '',
        title: (res && res.title) || '',
        messages: Array.isArray(res && res.messages) ? res.messages : [],
      },
    });
  } catch (e) {
    sendJson({
      type: 'action_result',
      request_id,
      ok: false,
      error: friendlyTabError(e),
    });
  } finally {
    await pushTabsUpdate();
  }
}

async function handleChatRequest(msg: Record<string, unknown>): Promise<void> {
  const request_id = String(msg.request_id || '');
  const tab_id = typeof msg.tab_id === 'number' ? msg.tab_id : undefined;
  const prompt = String(msg.prompt || '');
  const system_prompt = String(msg.system_prompt || '');
  const new_chat = Boolean(msg.new_chat);
  const fire_and_forget = Boolean(msg.fire_and_forget);
  const timeout_secs = Number(msg.timeout_secs) || 180;

  const tabs = await scanGeminiTabs();
  let target = tab_id != null ? tabs.find((t) => t.tab_id === tab_id) : undefined;
  if (tab_id == null) {
    target = tabs.find((t) => !t.busy) || tabs[0];
  }
  if (!target) {
    sendJson({
      type: 'chat_error',
      request_id,
      error:
        tab_id != null
          ? `指定的 Chrome 标签页 #${tab_id} 已关闭，请重新选择标签页或切换为自动调度`
          : 'Chrome 中没有打开且已登录的受支持 Web AI 标签页',
    });
    return;
  }

  const targetTab = target;
  const combinedPrompt = system_prompt
    ? `[System Instruction]\n${system_prompt}\n\n[User]\n${prompt}`
    : prompt;

  await enqueueTabOp(targetTab.tab_id, async () => {
    const liveTab = activeTabs.get(targetTab.tab_id) || targetTab;
    liveTab.busy = true;
    liveTab.queue_depth = getTabQueueDepth(targetTab.tab_id);
    activeTabs.set(targetTab.tab_id, liveTab);
    sendJson({ type: 'tabs_update', tabs: Array.from(activeTabs.values()) });

    try {
      const res = await chrome.tabs.sendMessage(targetTab.tab_id, {
        type: 'run_chat',
        request_id,
        prompt: combinedPrompt,
        new_chat,
        fire_and_forget,
        timeout_secs,
      });
      if (res && res.ok) {
        sendJson({
          type: 'chat_done',
          request_id,
          content: res.content || '',
          model: res.model || liveTab.model || 'gemini-web',
          tab_id: targetTab.tab_id,
          queued_async: Boolean(res.queued_async),
        });
      } else {
        sendJson({
          type: 'chat_error',
          request_id,
          error: (res && res.error) || '页面执行对话失败',
        });
      }
    } catch (e) {
      sendJson({
        type: 'chat_error',
        request_id,
        error: friendlyTabError(e),
      });
    } finally {
      await pushTabsUpdate();
    }
  });
}

export function initBridge(): void {
  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg !== 'object') return undefined;

    if (msg.type === 'popup_status') {
      (async () => {
        const cfg = await getConfig();
        const tabs = await scanGeminiTabs();
        sendResponse({
          state: wsState,
          lastError,
          wsUrl: cfg.wsUrl,
          token: cfg.token,
          tabs,
        });
      })();
      return true;
    }

    if (msg.type === 'popup_save_and_connect') {
      (async () => {
        await chrome.storage.local.set({
          wsUrl: (String(msg.wsUrl || DEFAULT_WS_URL)).trim(),
          token: (String(msg.token || '')).trim(),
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
      tab.url.startsWith('https://gemini.google.com/') &&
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
    if (activeTabs.has(tabId)) {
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

  void connect();
}
