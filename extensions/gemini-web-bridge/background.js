// mcp-server-box Gemini Web Bridge — MV3 Service Worker
// Bridges logged-in gemini.google.com tabs to local mcp-server-box via loopback WebSocket.

const DEFAULT_WS_URL = 'ws://127.0.0.1:18787/ws/gemini-web-ext';
const RECONNECT_ALARM = 'mcpbox-gemini-ext-keepalive';

let ws = null;
let wsState = 'disconnected'; // 'disconnected' | 'connecting' | 'connected'
let lastError = '';
let reconnectTimer = null;
let activeTabs = new Map(); // tabId -> { tab_id, url, title, model, busy }

async function getConfig() {
  const data = await chrome.storage.local.get(['wsUrl', 'token']);
  return {
    wsUrl: (data.wsUrl || DEFAULT_WS_URL).trim(),
    token: (data.token || '').trim(),
  };
}

function buildSocketUrl(base, token) {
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

async function scanGeminiTabs() {
  const tabs = await chrome.tabs.query({ url: 'https://gemini.google.com/*' });
  const next = new Map();
  for (const tab of tabs) {
    if (!tab.id) continue;
    let model = 'gemini-web';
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
      title: tab.title || 'Gemini',
      model,
      busy,
    });
  }
  activeTabs = next;
  return Array.from(activeTabs.values());
}

function sendJson(obj) {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify(obj));
  }
}

async function pushTabsUpdate() {
  const tabs = await scanGeminiTabs();
  sendJson({ type: 'tabs_update', tabs });
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    void connect();
  }, 4000);
}

async function connect() {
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
  let socket;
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
    sendJson({ type: 'hello', version: '1.0.0', tabs });
  };

  socket.onmessage = async (event) => {
    if (ws !== socket) return;
    let msg;
    try {
      msg = JSON.parse(String(event.data || '{}'));
    } catch {
      return;
    }
    if (msg.type === 'ping') {
      sendJson({ type: 'pong' });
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

function friendlyTabError(err) {
  const msg = err instanceof Error ? err.message : String(err);
  if (msg.includes('Receiving end does not exist') || msg.includes('Could not establish connection')) {
    return '页面内容脚本尚未注入，请刷新已打开的 gemini.google.com 标签页后再试';
  }
  return msg;
}

async function handleTabAction(msg) {
  const { request_id, tab_id, action, model } = msg;
  const tabs = await scanGeminiTabs();
  const target = tabs.find((t) => tab_id && t.tab_id === tab_id) || tabs[0];
  if (!target) {
    sendJson({ type: 'action_result', request_id, ok: false, error: '未找到目标 Gemini 标签页' });
    return;
  }
  const msgType =
    action === 'stop'
      ? 'stop_chat'
      : action === 'list_models'
        ? 'list_models'
        : action === 'switch_model'
          ? 'switch_model'
          : 'new_chat';
  try {
    const res = await chrome.tabs.sendMessage(target.tab_id, {
      type: msgType,
      model: model || '',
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

async function handleChatRequest(msg) {
  const { request_id, tab_id, prompt, system_prompt, new_chat, timeout_secs } = msg;
  const tabs = await scanGeminiTabs();
  let target = tabs.find((t) => tab_id && t.tab_id === tab_id);
  if (!target) {
    target = tabs.find((t) => !t.busy) || tabs[0];
  }
  if (!target) {
    sendJson({
      type: 'chat_error',
      request_id,
      error: 'Chrome 中没有打开且已登录的 gemini.google.com 标签页',
    });
    return;
  }

  target.busy = true;
  sendJson({ type: 'tabs_update', tabs });

  const combinedPrompt = system_prompt
    ? `[System Instruction]\n${system_prompt}\n\n[User]\n${prompt}`
    : prompt;

  try {
    const res = await chrome.tabs.sendMessage(target.tab_id, {
      type: 'run_chat',
      request_id,
      prompt: combinedPrompt,
      new_chat: Boolean(new_chat),
      timeout_secs: Number(timeout_secs) || 180,
    });
    if (res && res.ok) {
      sendJson({
        type: 'chat_done',
        request_id,
        content: res.content || '',
        model: res.model || target.model || 'gemini-web',
        tab_id: target.tab_id,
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
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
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
        wsUrl: (msg.wsUrl || DEFAULT_WS_URL).trim(),
        token: (msg.token || '').trim(),
      });
      if (ws) {
        try {
          ws.close();
        } catch {}
        ws = null;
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
});

chrome.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
  if (changeInfo.status === 'complete' && tab.url && tab.url.startsWith('https://gemini.google.com/')) {
    void pushTabsUpdate();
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
