import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Popconfirm, Segmented, Select, Switch, Tooltip, message } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  BookOutlined,
  ChromeOutlined,
  CopyOutlined,
  DeleteOutlined,
  LinkOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SendOutlined,
  SettingOutlined,
  StopOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { ADMIN_UNAUTHORIZED_EVENT, apiFetch, getAdminToken, setAdminToken } from '../api';
import { copyTextToClipboard } from '../utils/clipboard';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import { PageHeader, StatusChip, StatusDot } from '../components/ui';
import { ChatMarkdown } from './chat/ChatMarkdown';
import { GeminiWebGuideModal } from './geminiWeb/GeminiWebGuideModal';
import {
  formatAccountUsage,
  GeminiWebConnectionModal,
  GeminiWebModelsModal,
  GeminiWebSettingsModal,
  THINKING_OPTIONS,
  type BridgeAccountItem,
  type BridgeGemItem,
  type GeminiWebCatalog,
  type GeminiWebStatus,
} from './geminiWeb/GeminiWebModals';
import botStyles from './bots/BotChatroomWorkspace.module.css';

interface BridgeAccountsResponse {
  version?: string;
  total: number;
  available: number;
  accounts: BridgeAccountItem[];
}

interface ChatMessageItem {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  reasoning?: string | null;
  model?: string;
  finishReason?: string;
  latencyMs?: number;
  targetLabel?: string;
  streaming?: boolean;
  time: string;
}

interface ChatThread {
  id: string;
  mode: 'extension' | 'sidecar';
  title: string;
  updatedAt: string;
  chatUrl?: string;
  messages: ChatMessageItem[];
}

function isConcreteGeminiChatUrl(url?: string): boolean {
  return Boolean(url && /^https:\/\/gemini\.google\.com\/(?:u\/\d+\/)?app\/[a-zA-Z0-9_-]+/.test(url));
}

const THREADS_STORAGE_KEY = 'mcpbox.gemini_web.threads.v2';
const MAX_THREADS = 30;
const MAX_MSGS_PER_THREAD = 60;

const QUICK_PROMPTS = [
  '用一句话验证当前模型连通性与身份',
  '列出 3 个提升 Rust 异步性能的关键技巧（带示例代码）',
  '返回一段合法 JSON：{"status":"ok","engine":"gemini-web"}',
];

const FALLBACK_WEB_MODELS = ['Fast', 'Thinking', 'Pro'];

function formatClock(date = new Date()): string {
  return date.toLocaleTimeString('zh-CN', { hour12: false });
}

function makeThread(mode: 'extension' | 'sidecar', title = '新会话'): ChatThread {
  return {
    id: `th_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    mode,
    title,
    updatedAt: formatClock(),
    messages: [],
  };
}

function loadStoredThreads(): ChatThread[] {
  try {
    const raw = localStorage.getItem(THREADS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as ChatThread[];
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((t) => t && typeof t.id === 'string' && Array.isArray(t.messages))
      .slice(0, MAX_THREADS)
      .map((t) => ({
        ...t,
        mode: t.mode === 'sidecar' ? 'sidecar' : 'extension',
        messages: t.messages.slice(-MAX_MSGS_PER_THREAD).map((m) => ({ ...m, streaming: false })),
      }));
  } catch {
    return [];
  }
}

function saveStoredThreads(threads: ChatThread[]): void {
  try {
    const trimmed = threads.slice(0, MAX_THREADS).map((t) => ({
      ...t,
      messages: t.messages.slice(-MAX_MSGS_PER_THREAD).map((m) => ({ ...m, streaming: false })),
    }));
    localStorage.setItem(THREADS_STORAGE_KEY, JSON.stringify(trimmed));
  } catch {
    // Ignore storage quota errors
  }
}

export function GeminiWebPage() {
  const [status, setStatus] = useState<GeminiWebStatus | null>(null);
  const [catalog, setCatalog] = useState<GeminiWebCatalog | null>(null);
  const [accounts, setAccounts] = useState<BridgeAccountItem[]>([]);
  const [gems, setGems] = useState<BridgeGemItem[]>([]);

  // Modal visibility
  const [connModalOpen, setConnModalOpen] = useState(false);
  const [settingsModalOpen, setSettingsModalOpen] = useState(false);
  const [modelsModalOpen, setModelsModalOpen] = useState(false);
  const [guideModalOpen, setGuideModalOpen] = useState(false);
  const [guideDefaultTab, setGuideDefaultTab] = useState<'compare' | 'extension' | 'sidecar' | 'upstream'>('compare');

  // Busy states
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [accountBusy, setAccountBusy] = useState(false);
  const [chatBusy, setChatBusy] = useState(false);
  const [extModelBusy, setExtModelBusy] = useState(false);
  const [extWebModels, setExtWebModels] = useState<string[]>([]);

  // Config form state (inside Settings Modal)
  const [portInput, setPortInput] = useState<number>(18007);
  const [externalUrlInput, setExternalUrlInput] = useState('');
  const [binPathInput, setBinPathInput] = useState('');
  const [defaultModelInput, setDefaultModelInput] = useState('');
  const [defaultThinkingInput, setDefaultThinkingInput] = useState('');
  const [contextLimitInput, setContextLimitInput] = useState<number | null>(null);
  const [continueSessionInput, setContinueSessionInput] = useState(true);
  const [autoStartInput, setAutoStartInput] = useState(false);
  const [cdpAddressInput, setCdpAddressInput] = useState('127.0.0.1:9222');
  const [timeoutInput, setTimeoutInput] = useState<number>(180);
  const [cookieInput, setCookieInput] = useState('');

  // Models modal filter
  const [modelSearch, setModelSearch] = useState('');
  const [modelFilter, setModelFilter] = useState<'all' | 'thinking' | 'multimodal'>('all');

  // Target routing & multi-thread state
  const [selectedExtTabId, setSelectedExtTabId] = useState<number | null>(null);
  const [selectedAccountId, setSelectedAccountId] = useState<string>('');
  const [chatModel, setChatModel] = useState<string>('');
  const [chatThinking, setChatThinking] = useState<string>('');
  const [chatNewTabSession, setChatNewTabSession] = useState<boolean>(false);
  const [draft, setDraft] = useState<string>('');
  const [threads, setThreads] = useState<ChatThread[]>(() => {
    const stored = loadStoredThreads();
    return stored.length > 0 ? stored : [makeThread('extension', '默认会话')];
  });
  const [activeThreadId, setActiveThreadId] = useState<string>(() => {
    const stored = loadStoredThreads();
    return stored[0]?.id || '';
  });

  const feedRef = useRef<HTMLDivElement | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  const syncFromStatus = useCallback((data: GeminiWebStatus) => {
    setPortInput(data.port || 18007);
    setExternalUrlInput(data.external_url || '');
    setBinPathInput(data.configured_bin_path || '');
    setDefaultModelInput(data.default_model || '');
    setDefaultThinkingInput(data.default_thinking_level || '');
    setContextLimitInput(data.context_limit ?? null);
    setContinueSessionInput(data.continue_session);
    setChatNewTabSession(!data.continue_session);
    setAutoStartInput(data.auto_start);
    setCdpAddressInput(data.cdp_address || '127.0.0.1:9222');
    setTimeoutInput(data.timeout_secs || 180);
  }, []);

  const isDirty = useMemo(() => {
    if (!status) return false;
    return (
      portInput !== (status.port || 18007) ||
      externalUrlInput.trim() !== (status.external_url || '') ||
      binPathInput.trim() !== (status.configured_bin_path || '') ||
      defaultModelInput.trim() !== (status.default_model || '') ||
      defaultThinkingInput.trim() !== (status.default_thinking_level || '') ||
      (contextLimitInput ?? null) !== (status.context_limit ?? null) ||
      continueSessionInput !== status.continue_session ||
      autoStartInput !== status.auto_start ||
      cdpAddressInput.trim() !== (status.cdp_address || '127.0.0.1:9222') ||
      timeoutInput !== (status.timeout_secs || 180)
    );
  }, [
    status,
    portInput,
    externalUrlInput,
    binPathInput,
    defaultModelInput,
    defaultThinkingInput,
    contextLimitInput,
    continueSessionInput,
    autoStartInput,
    cdpAddressInput,
    timeoutInput,
  ]);

  const load = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      try {
        const data = await apiFetch<GeminiWebStatus>('/api/admin/gemini-web/status');
        setStatus(data);
        if (!silent) {
          syncFromStatus(data);
        }

        if (data.reachable || data.running) {
          const isExt = data.backend_mode !== 'sidecar';
          const [cat, accRes, gemRes] = await Promise.all([
            data.reachable
              ? apiFetch<GeminiWebCatalog>('/api/admin/gemini-web/models').catch(() => null)
              : Promise.resolve(null),
            !isExt
              ? apiFetch<BridgeAccountsResponse>('/api/admin/gemini-web/accounts').catch(() => null)
              : Promise.resolve(null),
            !isExt
              ? apiFetch<{ items?: BridgeGemItem[] }>('/api/admin/gemini-web/gems').catch(() => null)
              : Promise.resolve(null),
          ]);
          setCatalog(cat);
          setAccounts(accRes?.accounts || []);
          setGems(gemRes?.items || []);
        } else {
          setCatalog(null);
          setAccounts([]);
          setGems([]);
        }
      } catch (e: unknown) {
        if (!silent) {
          message.error(e instanceof Error ? e.message : '加载 Gemini Web 桥接状态失败');
        }
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [syncFromStatus]
  );

  useEffect(() => {
    void load();
  }, [load]);

  useVisibilityPolling(() => load(true), 15_000, !isDirty);

  // Default to Chrome extension mode
  const backendMode: 'extension' | 'sidecar' =
    status?.backend_mode === 'sidecar' ? 'sidecar' : 'extension';
  const isExtMode = backendMode === 'extension';
  const extTabs = useMemo(() => status?.extension_tabs || [], [status?.extension_tabs]);
  const bridgeAlive = Boolean(status?.reachable || status?.running);
  const bridgePath = status?.bridge_base_path || '/v1/gemini-web';

  // Auto-fallback if selected Chrome tab was closed
  useEffect(() => {
    if (isExtMode && selectedExtTabId != null && status != null) {
      if (!extTabs.some((t) => t.tab_id === selectedExtTabId)) {
        setSelectedExtTabId(null);
      }
    }
  }, [isExtMode, selectedExtTabId, extTabs, status]);

  // Persist threads
  useEffect(() => {
    saveStoredThreads(threads);
  }, [threads]);

  const modeThreads = useMemo(
    () => threads.filter((t) => t.mode === backendMode),
    [threads, backendMode]
  );

  // Ensure activeThreadId always points to a thread of the current mode
  useEffect(() => {
    if (modeThreads.length === 0) {
      const fresh = makeThread(backendMode, '新会话');
      setThreads((prev) => [fresh, ...prev]);
      setActiveThreadId(fresh.id);
    } else if (!modeThreads.some((t) => t.id === activeThreadId)) {
      setActiveThreadId(modeThreads[0].id);
    }
  }, [modeThreads, activeThreadId, backendMode]);

  const activeThread = useMemo(
    () => modeThreads.find((t) => t.id === activeThreadId) || modeThreads[0] || null,
    [modeThreads, activeThreadId]
  );

  const messages = useMemo(() => activeThread?.messages || [], [activeThread]);

  const updateThreadMessages = useCallback(
    (threadId: string, updater: (prev: ChatMessageItem[]) => ChatMessageItem[], nextTitle?: string) => {
      setThreads((prev) =>
        prev.map((t) => {
          if (t.id !== threadId) return t;
          const updatedMsgs = updater(t.messages).slice(-MAX_MSGS_PER_THREAD);
          const autoTitle =
            nextTitle && (t.title === '新会话' || t.title === '默认会话')
              ? nextTitle.slice(0, 20)
              : t.title;
          return {
            ...t,
            title: autoTitle,
            updatedAt: formatClock(),
            messages: updatedMsgs,
          };
        })
      );
    },
    []
  );

  useEffect(() => {
    if (feedRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
    }
  }, [messages, chatBusy]);

  const activeExtTab = useMemo(
    () =>
      selectedExtTabId != null
        ? extTabs.find((t) => t.tab_id === selectedExtTabId) || null
        : extTabs[0] || null,
    [extTabs, selectedExtTabId]
  );

  // Bind concrete Chrome Gemini conversation URL to the active thread automatically
  useEffect(() => {
    if (!isExtMode || !activeThread || !activeExtTab?.url) return;
    if (!isConcreteGeminiChatUrl(activeExtTab.url)) return;
    if (activeThread.chatUrl === activeExtTab.url) return;
    if (activeThread.messages.length === 0) return;
    // Do not steal a URL already owned by another thread
    if (threads.some((t) => t.id !== activeThread.id && t.chatUrl === activeExtTab.url)) return;
    setThreads((prev) =>
      prev.map((t) => (t.id === activeThread.id ? { ...t, chatUrl: activeExtTab.url } : t))
    );
  }, [isExtMode, activeThread, activeExtTab?.url, threads]);

  const appendSystemNote = useCallback(
    (text: string, threadId = activeThread?.id) => {
      if (!threadId) return;
      updateThreadMessages(threadId, (prev) => [
        ...prev,
        {
          id: `sys_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
          role: 'system',
          content: text,
          time: formatClock(),
        },
      ]);
    },
    [activeThread?.id, updateThreadMessages]
  );

  const handleSelectThread = async (th: ChatThread) => {
    setActiveThreadId(th.id);
    if (isExtMode && activeExtTab && th.chatUrl && activeExtTab.url !== th.chatUrl) {
      try {
        await apiFetch(`/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/navigate`, {
          method: 'POST',
          body: JSON.stringify({ url: th.chatUrl }),
        });
        await load(true);
      } catch (e: unknown) {
        message.warning(e instanceof Error ? e.message : '同步切换 Chrome 会话失败');
      }
    }
  };

  const handleCreateNewThread = async () => {
    const prevActiveId = activeThread?.id;
    const prevUrl = activeExtTab?.url;
    const fresh = makeThread(backendMode, '新会话');
    setThreads((prev) => {
      const updatedPrev = prev.map((t) =>
        t.id === prevActiveId && !t.chatUrl && isConcreteGeminiChatUrl(prevUrl)
          ? { ...t, chatUrl: prevUrl }
          : t
      );
      return [fresh, ...updatedPrev].slice(0, MAX_THREADS);
    });
    setActiveThreadId(fresh.id);
    if (isExtMode && activeExtTab) {
      try {
        await apiFetch(`/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/new-chat`, {
          method: 'POST',
        });
        updateThreadMessages(fresh.id, () => [
          {
            id: `sys_${Date.now()}`,
            role: 'system',
            content: `已在 Chrome 标签页 #${activeExtTab.tab_id} 开启全新对话`,
            time: formatClock(),
          },
        ]);
      } catch (e: unknown) {
        message.warning(e instanceof Error ? e.message : '同步网页端新对话失败');
      }
    }
  };

  const handleDeleteThread = (threadId: string) => {
    setThreads((prev) => prev.filter((t) => t.id !== threadId));
  };

  const handleRefreshExtModels = async () => {
    const target = activeExtTab;
    if (!target) {
      message.warning('请先连接至少 1 个 Chrome Gemini 标签页');
      return;
    }
    setExtModelBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        data?: { models?: string[]; current?: string };
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/models`);
      const list = res.data?.models || [];
      if (list.length > 0) {
        setExtWebModels(list);
        message.success(`已读取网页端 ${list.length} 个可选模型`);
      } else {
        message.info('未能读取到网页端模型菜单，已保留常用模型预设');
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取网页模型列表失败');
    } finally {
      setExtModelBusy(false);
    }
  };

  const handleSwitchExtWebModel = async (targetModelName: string) => {
    const target = activeExtTab;
    if (!target) {
      message.warning('请先连接至少 1 个 Chrome Gemini 标签页');
      return;
    }
    setExtModelBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        data?: { model?: string; models?: string[] };
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/model`, {
        method: 'POST',
        body: JSON.stringify({ model: targetModelName }),
      });
      if (res.data?.models && res.data.models.length > 0) {
        setExtWebModels(res.data.models);
      }
      const nextLabel = res.data?.model || targetModelName;
      message.success(`已远程切换标签页 #${target.tab_id} 模型为：${nextLabel}`);
      appendSystemNote(`已远程切换网页模型 → ${nextLabel}`);
      await load(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '远程切换网页模型失败');
    } finally {
      setExtModelBusy(false);
    }
  };

  const handleSwitchBackendMode = async (nextMode: 'extension' | 'sidecar') => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({ backend_mode: nextMode }),
      });
      message.success(
        nextMode === 'extension' ? '已切换为 Chrome 插件直控模式' : '已切换为内置 Go 边车模式'
      );
      setSelectedExtTabId(null);
      setSelectedAccountId('');
      setChatModel('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换运行模式失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleInstall = async () => {
    setInstalling(true);
    try {
      const res = await apiFetch<{ ok: boolean; tag_name: string; asset_name: string }>(
        '/api/admin/gemini-web/install',
        { method: 'POST' }
      );
      message.success(`本地桥接引擎编译完成：${res.asset_name}（${res.tag_name}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '编译本地桥接引擎失败');
    } finally {
      setInstalling(false);
    }
  };

  const handleStart = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; pid: number }>('/api/admin/gemini-web/start', {
        method: 'POST',
      });
      message.success(`gemini-web-bridge 边车已启动（PID ${res.pid}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleStop = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/stop', { method: 'POST' });
      message.success('已停止 gemini-web-bridge 边车');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停止边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleKeepalive = async (force: boolean) => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        action: string;
        usable_models_before: number;
        usable_models_after: number;
        stderr: string;
      }>('/api/admin/gemini-web/keepalive', {
        method: 'POST',
        body: JSON.stringify({ force }),
      });
      if (res.action === 'healthy') {
        message.info(`当前已有 ${res.usable_models_after} 个可用模型，无需刷新`);
      } else if (res.ok) {
        message.success(
          `CDP 会话刷新完成（可用模型：${res.usable_models_before} -> ${res.usable_models_after}）`
        );
      } else {
        message.warning(`CDP 刷新返回异常：${res.stderr || '请确认本机 Chrome 已开启远程调试端口'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'CDP 保活刷新失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleDoctor = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        drift_detected?: boolean;
        live_models?: number;
        unavailable_models?: number;
        error?: string;
      }>('/api/admin/gemini-web/doctor');
      if (res.ok) {
        message.success(
          `核验通过：在线 ${res.live_models ?? 0} 个可用模型${
            res.drift_detected ? '（已刷新缓存）' : ''
          }`
        );
      } else {
        message.error(`核验失败：${res.error || '未知错误'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '核验失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleRotateExtensionToken = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/extension/rotate-token', { method: 'POST' });
      message.success('已重新生成 Chrome 扩展配对 Token，请在浏览器扩展弹窗中更新');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重置配对 Token 失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleExtTabAction = async (tabId: number, action: 'stop' | 'new-chat') => {
    setActionBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/extension/tabs/${tabId}/${action}`, {
        method: 'POST',
      });
      const tip = action === 'stop' ? `已中止标签页 #${tabId} 生成` : `已让标签页 #${tabId} 新开对话`;
      message.success(tip);
      appendSystemNote(tip);
      await load(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '执行标签页控制失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleImportChrome = async () => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; imported?: string[]; errors?: string[] }>(
        '/api/admin/gemini-web/accounts/import/chrome',
        { method: 'POST', body: JSON.stringify({}) }
      );
      if (res.imported && res.imported.length > 0) {
        message.success(`已从本机 Chrome 导入 ${res.imported.length} 个账号`);
      } else {
        message.warning(res.errors?.join('；') || '未发现可导入的 Chrome 账号');
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '从 Chrome 导入账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleImportCdp = async () => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; imported?: string[]; errors?: string[] }>(
        '/api/admin/gemini-web/accounts/import/cdp',
        { method: 'POST', body: JSON.stringify({ address: cdpAddressInput.trim() || '127.0.0.1:9222' }) }
      );
      if (res.imported && res.imported.length > 0) {
        message.success(`已从 CDP 导入 ${res.imported.length} 个账号`);
      } else {
        message.warning(res.errors?.join('；') || 'CDP 导入未发现账号');
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '从 CDP 导入账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleImportCookie = async () => {
    const raw = cookieInput.trim();
    if (!raw) {
      message.warning('请先粘贴 Google Cookie 或 cURL 命令');
      return;
    }
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; id?: string }>(
        '/api/admin/gemini-web/accounts/import/cookie',
        { method: 'POST', body: JSON.stringify({ cookies: raw }) }
      );
      message.success(`已导入账号：${res.id || '成功'}`);
      setCookieInput('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导入 Cookie 失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleVerifyAccount = async (id: string) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/verify`, {
        method: 'POST',
      });
      message.success(`已触发账号 ${id} 重新核验`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重新核验账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleFetchAccountUsage = async (id: string) => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok?: boolean; usage?: Record<string, unknown> | null; note?: string }>(
        `/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/usage`,
        { method: 'POST' }
      );
      if (res.usage) {
        message.success(`账号 ${id} 额度：${formatAccountUsage(res.usage)}`);
      } else {
        message.info(res.note || `账号 ${id} 官网未下发限流窗口（免费版账号通常不返回具体配额）`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '查询账号额度失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleToggleAccount = async (id: string, enabled: boolean) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/toggle`, {
        method: 'POST',
        body: JSON.stringify({ enabled }),
      });
      message.success(enabled ? `已启用账号 ${id}` : `已停用账号 ${id}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换账号启停状态失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleDeleteAccount = async (id: string) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success(`已删除账号 ${id}`);
      if (selectedAccountId === id) setSelectedAccountId('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleSaveConfig = async () => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({
          port: portInput,
          external_url: externalUrlInput.trim(),
          bin_path: binPathInput.trim(),
          default_model: defaultModelInput.trim(),
          default_thinking_level: defaultThinkingInput.trim(),
          context_limit: contextLimitInput ?? undefined,
          clear_context_limit: contextLimitInput == null,
          continue_session: continueSessionInput,
          auto_start: autoStartInput,
          cdp_address: cdpAddressInput.trim(),
          timeout_secs: timeoutInput,
        }),
      });
      message.success('Gemini Web 配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const handleAbortChat = async () => {
    if (abortRef.current) {
      abortRef.current.abort();
      abortRef.current = null;
    }
    if (isExtMode) {
      const targetTab = activeExtTab || extTabs.find((t) => t.busy) || extTabs[0];
      if (targetTab) {
        try {
          await apiFetch(`/api/admin/gemini-web/extension/tabs/${targetTab.tab_id}/stop`, {
            method: 'POST',
          });
        } catch {
          // Best-effort remote stop
        }
      }
    }
    setChatBusy(false);
    appendSystemNote('已手动中止本次生成');
  };

  const handleSendChat = async (overridePrompt?: string) => {
    const promptToSend = (overridePrompt ?? draft).trim();
    if (!promptToSend) {
      message.warning('请输入要发送的内容');
      return;
    }
    if (!status?.reachable) {
      message.warning(
        isExtMode
          ? '请先在 Chrome 加载扩展并打开 gemini.google.com'
          : '请先启动本地 Go 边车并导入至少 1 个账号'
      );
      return;
    }

    let threadId = activeThread?.id;
    if (!threadId) {
      const fresh = makeThread(backendMode, promptToSend.slice(0, 20));
      setThreads((prev) => [fresh, ...prev]);
      setActiveThreadId(fresh.id);
      threadId = fresh.id;
    }

    const effectiveModel = isExtMode
      ? selectedExtTabId != null
        ? `gemini-ext-tab-${selectedExtTabId}`
        : 'gemini-web-ext'
      : chatModel.trim() || undefined;

    const targetLabel = isExtMode
      ? activeExtTab
        ? `#${activeExtTab.tab_id} ${activeExtTab.model || 'Gemini'}`
        : 'Chrome 自动调度'
      : selectedAccountId
        ? `账号 ${selectedAccountId}`
        : '边车自动轮换';

    const userMsgId = `u_${Date.now()}`;
    updateThreadMessages(
      threadId,
      (prev) => [
        ...prev,
        {
          id: userMsgId,
          role: 'user',
          content: promptToSend,
          targetLabel,
          model: effectiveModel,
          time: formatClock(),
        },
      ],
      promptToSend
    );
    if (!overridePrompt) setDraft('');
    setChatBusy(true);

    const t0 = performance.now();
    const controller = new AbortController();
    abortRef.current = controller;

    if (isExtMode) {
      const assistantId = `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
      updateThreadMessages(threadId, (prev) => [
        ...prev,
        {
          id: assistantId,
          role: 'assistant',
          content: '',
          model: activeExtTab?.model || 'gemini-web-ext',
          streaming: true,
          time: formatClock(),
        },
      ]);

      try {
        const token = getAdminToken();
        const headers: Record<string, string> = { 'Content-Type': 'application/json' };
        if (token) headers['x-admin-token'] = token;

        const resp = await fetch('/api/admin/gemini-web/chat', {
          method: 'POST',
          headers,
          credentials: 'same-origin',
          signal: controller.signal,
          body: JSON.stringify({
            prompt: promptToSend,
            model: effectiveModel,
            new_chat: chatNewTabSession,
            stream: true,
          }),
        });

        if (resp.status === 401) {
          setAdminToken(null);
          if (typeof window !== 'undefined') {
            window.dispatchEvent(new Event(ADMIN_UNAUTHORIZED_EVENT));
          }
          throw new Error('管理登录已失效，请重新登录');
        }
        if (!resp.ok || !resp.body) {
          let errMsg = `HTTP ${resp.status}`;
          try {
            const errJson = (await resp.json()) as { error?: string | { message?: string } };
            if (typeof errJson.error === 'string') errMsg = errJson.error;
            else if (errJson.error?.message) errMsg = errJson.error.message;
          } catch {
            // fallback
          }
          throw new Error(errMsg);
        }

        const reader = resp.body.getReader();
        const decoder = new TextDecoder('utf-8');
        let buffer = '';
        let finalModel = activeExtTab?.model || 'gemini-web-ext';
        let streamErr: string | null = null;

        while (true) {
          const { done, value } = await reader.read();
          if (done) break;
          buffer += decoder.decode(value, { stream: true });
          const lines = buffer.split(/\r?\n/);
          buffer = lines.pop() || '';
          for (const rawLine of lines) {
            const line = rawLine.trim();
            if (!line.startsWith('data:')) continue;
            const dataStr = line.slice(5).trim();
            if (!dataStr || dataStr === '[DONE]') continue;
            try {
              const payload = JSON.parse(dataStr) as {
                model?: string;
                replace_content?: string;
                error?: { message?: string } | string;
                choices?: Array<{ delta?: { content?: string }; finish_reason?: string | null }>;
              };
              if (payload.error) {
                streamErr =
                  typeof payload.error === 'string'
                    ? payload.error
                    : payload.error.message || '流式输出中断';
                continue;
              }
              if (payload.model) finalModel = payload.model;
              if (typeof payload.replace_content === 'string' && payload.replace_content.length > 0) {
                const fullText = payload.replace_content;
                updateThreadMessages(threadId, (prev) =>
                  prev.map((m) =>
                    m.id === assistantId ? { ...m, content: fullText, model: finalModel } : m
                  )
                );
              }
              const delta = payload.choices?.[0]?.delta?.content;
              if (delta) {
                updateThreadMessages(threadId, (prev) =>
                  prev.map((m) =>
                    m.id === assistantId ? { ...m, content: m.content + delta, model: finalModel } : m
                  )
                );
              }
            } catch {
              // ignore keepalive
            }
          }
        }

        const latencyMs = Math.max(1, Math.round(performance.now() - t0));
        updateThreadMessages(threadId, (prev) =>
          prev.map((m) =>
            m.id === assistantId
              ? {
                  ...m,
                  model: finalModel,
                  latencyMs,
                  streaming: false,
                  content: m.content || (streamErr ? '' : '（空回复）'),
                }
              : m
          )
        );
        if (streamErr) {
          appendSystemNote(`调用异常：${streamErr}`, threadId);
          message.error(streamErr);
        }
        void load(true);
      } catch (e: unknown) {
        const isAbort = e instanceof DOMException && e.name === 'AbortError';
        const latencyMs = Math.max(1, Math.round(performance.now() - t0));
        updateThreadMessages(threadId, (prev) =>
          prev
            .map((m) => (m.id === assistantId ? { ...m, streaming: false, latencyMs } : m))
            .filter((m) => !(m.id === assistantId && !m.content.trim()))
        );
        if (!isAbort) {
          const errText = e instanceof Error ? e.message : '流式调用失败';
          appendSystemNote(`调用失败：${errText}`, threadId);
          message.error(errText);
        }
      } finally {
        if (abortRef.current === controller) abortRef.current = null;
        setChatBusy(false);
      }
      return;
    }

    // Sidecar mode: JSON call
    try {
      const res = await apiFetch<{
        model: string;
        finish_reason: string;
        content: string;
        reasoning_content?: string | null;
      }>('/api/admin/gemini-web/chat', {
        method: 'POST',
        signal: controller.signal,
        body: JSON.stringify({
          prompt: promptToSend,
          model: effectiveModel,
          reasoning_effort: chatThinking.trim() || undefined,
          account_id: selectedAccountId.trim() || undefined,
        }),
      });
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      updateThreadMessages(threadId, (prev) => [
        ...prev,
        {
          id: `a_${Date.now()}`,
          role: 'assistant',
          content: res.content,
          reasoning: res.reasoning_content,
          model: res.model,
          finishReason: res.finish_reason,
          latencyMs,
          time: formatClock(),
        },
      ]);
      void load(true);
    } catch (e: unknown) {
      const isAbort = e instanceof DOMException && e.name === 'AbortError';
      if (!isAbort) {
        const errText = e instanceof Error ? e.message : '调用失败';
        appendSystemNote(`调用失败：${errText}`, threadId);
        message.error(errText);
      }
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setChatBusy(false);
    }
  };

  const filteredModels = useMemo(() => {
    const list = catalog?.models || [];
    const q = modelSearch.trim().toLowerCase();
    return list.filter((m) => {
      if (modelFilter === 'thinking' && (!m.thinking_levels || m.thinking_levels.length === 0)) {
        return false;
      }
      if (
        modelFilter === 'multimodal' &&
        (!m.input_modalities || m.input_modalities.length <= 1)
      ) {
        return false;
      }
      if (!q) return true;
      return (
        m.id.toLowerCase().includes(q) || (m.display_name || '').toLowerCase().includes(q)
      );
    });
  }, [catalog?.models, modelSearch, modelFilter]);

  const currentHeaderTitle = activeThread?.title || '新会话';
  const currentHeaderSubline = isExtMode
    ? activeExtTab
      ? `Chrome 标签页 #${activeExtTab.tab_id} · 网页模型：${activeExtTab.model || 'gemini-web'}`
      : `等待连接 Chrome Gemini 标签页 · 端点 ${bridgePath}`
    : `${selectedAccountId ? `账号 ${selectedAccountId}` : '自动轮换全部账号'} · 可用模型 ${status?.available_models ?? 0}/${status?.total_models ?? 0}`;

  const modelSelectOptions = useMemo(() => {
    const base = [{ value: '', label: `默认模型 (${defaultModelInput || 'gemini-auto'})` }];
    const items = (catalog?.models || []).map((m) => ({
      value: m.id,
      label: m.display_name ? `${m.display_name} (${m.id})` : m.id,
    }));
    return [...base, ...items];
  }, [catalog?.models, defaultModelInput]);

  const extWebModelOptions = useMemo(() => {
    const set = new Set<string>();
    if (activeExtTab?.model && activeExtTab.model !== 'gemini-web') {
      set.add(activeExtTab.model);
    }
    for (const m of extWebModels) set.add(m);
    if (extWebModels.length === 0) {
      for (const f of FALLBACK_WEB_MODELS) set.add(f);
    }
    return Array.from(set).map((m) => ({ value: m, label: m }));
  }, [activeExtTab?.model, extWebModels]);

  return (
    <div className="mb-stack-12">
      <PageHeader
        title="Gemini Web 逆向桥接"
        description="默认使用 Chrome 插件直控（零风控、自动保留 Markdown），右侧可切换 Go 边车模式；左侧管理多会话与目标通道。"
        actions={
          <>
            <Segmented
              size="small"
              disabled={actionBusy}
              value={backendMode}
              options={[
                { label: 'Chrome 插件', value: 'extension' },
                { label: 'Go 边车', value: 'sidecar' },
              ]}
              onChange={(val) => void handleSwitchBackendMode(val as 'extension' | 'sidecar')}
            />
            <Button
              size="small"
              icon={<BookOutlined />}
              onClick={() => {
                setGuideDefaultTab(isExtMode ? 'compare' : 'sidecar');
                setGuideModalOpen(true);
              }}
            >
              使用指南
            </Button>
            <Button
              size="small"
              type={status?.reachable ? 'default' : 'primary'}
              icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
              onClick={() => setConnModalOpen(true)}
            >
              {isExtMode ? `配对与标签页 (${extTabs.length})` : `账号与引擎 (${accounts.length})`}
            </Button>
            {!isExtMode && (
              <Button
                size="small"
                icon={<AppstoreOutlined />}
                onClick={() => setModelsModalOpen(true)}
              >
                模型 ({catalog?.models.length ?? status?.available_models ?? 0})
              </Button>
            )}
            <Button
              size="small"
              icon={<SettingOutlined />}
              onClick={() => setSettingsModalOpen(true)}
            >
              {isDirty ? '设置 *' : '设置'}
            </Button>
            <Tooltip title="刷新状态">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={loading}
                onClick={() => void load()}
              />
            </Tooltip>
          </>
        }
      />

      <div className={botStyles.shell}>
        {/* Left Sidebar: Sessions + Live Tabs / Accounts */}
        <aside className={botStyles.sidebar}>
          <div className={botStyles.sidebarHeader}>
            <div className="mb-row-between">
              <div className="mb-row">
                <StatusDot
                  status={status?.reachable ? 'ok' : status?.running ? 'warn' : 'idle'}
                />
                <span className={botStyles.channelName}>
                  {isExtMode
                    ? status?.reachable
                      ? '插件在线'
                      : status?.extension_connected
                        ? '等待标签页'
                        : '插件未连接'
                    : status?.reachable
                      ? '边车在线'
                      : status?.running
                        ? '边车启动中'
                        : '边车未运行'}
                </span>
              </div>
              <Button size="small" type="link" onClick={() => setConnModalOpen(true)}>
                {isExtMode ? '配对' : '管理'}
              </Button>
            </div>
            <Button
              size="small"
              type="primary"
              icon={<PlusOutlined />}
              loading={actionBusy}
              onClick={() => void handleCreateNewThread()}
            >
              新建会话
            </Button>
            {!isExtMode && !status?.reachable && status?.installed && (
              <Button
                size="small"
                icon={<PlayCircleOutlined />}
                loading={actionBusy}
                onClick={() => void handleStart()}
              >
                启动本地边车
              </Button>
            )}
          </div>

          <div className={botStyles.channelList}>
            <div className={botStyles.channelMeta}>会话列表 ({modeThreads.length})</div>
            {modeThreads.map((th) => {
              const active = th.id === activeThread?.id;
              return (
                <div
                  key={th.id}
                  className={`${botStyles.channelItem} ${active ? botStyles.channelItemActive : ''}`}
                  onClick={() => void handleSelectThread(th)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName} title={th.title}>
                      {th.title}
                    </span>
                    <span className={botStyles.channelMeta}>
                      {th.messages.length} 条 · {th.updatedAt}
                    </span>
                  </div>
                  {modeThreads.length > 1 && (
                    <Popconfirm
                      title={`删除会话「${th.title}」？`}
                      okText="删除"
                      cancelText="取消"
                      onConfirm={(e) => {
                        e?.stopPropagation();
                        handleDeleteThread(th.id);
                      }}
                    >
                      <Button
                        size="small"
                        type="text"
                        danger
                        icon={<DeleteOutlined />}
                        onClick={(e) => e.stopPropagation()}
                      />
                    </Popconfirm>
                  )}
                </div>
              );
            })}

            <div className={botStyles.sidebarHeader}>
              <span className={botStyles.channelMeta}>
                {isExtMode ? `目标 Chrome 标签页 (${extTabs.length})` : `目标账号与 Gem (${accounts.length})`}
              </span>
            </div>

            {isExtMode ? (
              <>
                <button
                  type="button"
                  className={`${botStyles.channelItem} ${
                    selectedExtTabId === null ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => setSelectedExtTabId(null)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName}>自动调度（空闲优先）</span>
                    <span className={botStyles.channelMeta}>默认选择第一个空闲标签页</span>
                  </div>
                </button>
                {extTabs.map((tab) => {
                  const active = selectedExtTabId === tab.tab_id;
                  return (
                    <button
                      key={tab.tab_id}
                      type="button"
                      className={`${botStyles.channelItem} ${
                        active ? botStyles.channelItemActive : ''
                      }`}
                      onClick={() => setSelectedExtTabId(tab.tab_id)}
                    >
                      <div className={botStyles.channelMain}>
                        <span className={botStyles.channelName} title={tab.title || 'Gemini'}>
                          #{tab.tab_id} {tab.title || 'Gemini'}
                        </span>
                        <span className={botStyles.channelMeta}>{tab.model || 'gemini-web'}</span>
                      </div>
                      <div className={botStyles.sidebarBadgeGroup}>
                        {tab.busy ? (
                          <span className={`${botStyles.liveBadge} ${botStyles.liveBadgeRunning}`}>
                            <span className={botStyles.pulseDot} />
                            生成中
                          </span>
                        ) : (
                          <span className={`${botStyles.softBadge} ${botStyles.softBadgeCyan}`}>
                            空闲
                          </span>
                        )}
                      </div>
                    </button>
                  );
                })}
              </>
            ) : (
              <>
                <button
                  type="button"
                  className={`${botStyles.channelItem} ${
                    selectedAccountId === '' ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => setSelectedAccountId('')}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName}>自动轮换（全部账号）</span>
                    <span className={botStyles.channelMeta}>均衡调度所有就绪账号</span>
                  </div>
                </button>
                {accounts.map((acc) => {
                  const active = selectedAccountId === acc.account_id;
                  const ready = acc.state === 'ready' || acc.state === 'available';
                  return (
                    <button
                      key={acc.account_id}
                      type="button"
                      className={`${botStyles.channelItem} ${
                        active ? botStyles.channelItemActive : ''
                      }`}
                      onClick={() => setSelectedAccountId(acc.account_id)}
                    >
                      <div className={botStyles.channelMain}>
                        <span className={botStyles.channelName} title={acc.email || acc.account_id}>
                          {acc.email || acc.account_id}
                        </span>
                        <span className={botStyles.channelMeta}>{acc.tier || acc.account_id}</span>
                      </div>
                      <span
                        className={`${botStyles.softBadge} ${
                          ready ? botStyles.softBadgeCyan : ''
                        }`}
                      >
                        {acc.state}
                      </span>
                    </button>
                  );
                })}
                {gems.map((g) => (
                  <button
                    key={g.id}
                    type="button"
                    className={`${botStyles.channelItem} ${
                      chatModel === g.id ? botStyles.channelItemActive : ''
                    }`}
                    onClick={() => {
                      setChatModel(g.id);
                      setSelectedAccountId(g.account_id);
                    }}
                  >
                    <div className={botStyles.channelMain}>
                      <span className={botStyles.channelName}>{g.display_name}</span>
                      <span className={botStyles.channelMeta}>
                        {g.kind === 'deep_research' ? 'Deep Research' : 'Gem'}
                      </span>
                    </div>
                  </button>
                ))}
              </>
            )}
          </div>
        </aside>

        {/* Right Main Chatroom Pane */}
        <section className={botStyles.chatCard}>
          <header className={botStyles.chatHeader}>
            <div className={botStyles.chatHeaderLeft}>
              <div className={botStyles.chatTitle}>
                <span>{currentHeaderTitle}</span>
                <span className={`${botStyles.softBadge} ${botStyles.softBadgeAccent}`}>
                  {isExtMode ? 'Chrome 插件 · SSE 流式' : 'Go 边车协议'}
                </span>
                {status?.last_error && !status.reachable && (
                  <StatusChip tone="danger">异常</StatusChip>
                )}
              </div>
              <div className={botStyles.headerSubline} title={currentHeaderSubline}>
                {currentHeaderSubline}
              </div>
            </div>

            <div className={botStyles.chatActions}>
              {isExtMode && activeExtTab && (
                <>
                  <Button
                    size="small"
                    icon={<PlusOutlined />}
                    loading={actionBusy}
                    onClick={() => void handleExtTabAction(activeExtTab.tab_id, 'new-chat')}
                  >
                    重置网页对话
                  </Button>
                  <Button
                    size="small"
                    danger
                    icon={<StopOutlined />}
                    loading={actionBusy}
                    disabled={!activeExtTab.busy}
                    onClick={() => void handleExtTabAction(activeExtTab.tab_id, 'stop')}
                  >
                    中止
                  </Button>
                </>
              )}
              <Button
                size="small"
                icon={<SafetyCertificateOutlined />}
                loading={actionBusy}
                onClick={() => void handleDoctor()}
              >
                核验
              </Button>
              <Popconfirm
                title={`确认清空会话「${currentHeaderTitle}」的消息记录？`}
                okText="清空"
                cancelText="取消"
                disabled={messages.length === 0}
                onConfirm={() => activeThread && updateThreadMessages(activeThread.id, () => [])}
              >
                <Tooltip title="清空当前会话">
                  <Button
                    size="small"
                    danger
                    icon={<DeleteOutlined />}
                    disabled={messages.length === 0}
                  />
                </Tooltip>
              </Popconfirm>
            </div>
          </header>

          {/* Chat Feed */}
          <div className={botStyles.feed} ref={feedRef}>
            {messages.length === 0 ? (
              <div className={botStyles.emptyFeed}>
                {status?.reachable ? (
                  <>
                    已就绪：按 <kbd>Enter</kbd> 直接发送，<kbd>Shift+Enter</kbd> 换行。
                    <br />
                    左侧可随时「新建会话」或切换历史会话与目标标签页/账号。
                  </>
                ) : (
                  <div className="mb-stack-12">
                    <div>
                      {isExtMode
                        ? '尚未检测到已连接的 Chrome Gemini 标签页。导出内置扩展填入配对 Token 并打开 gemini.google.com 即可开始对话。'
                        : 'Go 边车尚未在线或未导入账号。启动本地引擎并导入 Google Cookie 即可使用。'}
                    </div>
                    {status?.last_error && <div className="mb-muted">{status.last_error}</div>}
                    <div className="mb-row-wrap">
                      {!isExtMode && status?.installed && (
                        <Button
                          type="primary"
                          size="small"
                          icon={<PlayCircleOutlined />}
                          loading={actionBusy}
                          onClick={() => void handleStart()}
                        >
                          一键启动边车
                        </Button>
                      )}
                      <Button
                        type={isExtMode || !status?.installed ? 'primary' : 'default'}
                        size="small"
                        icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
                        onClick={() => setConnModalOpen(true)}
                      >
                        {isExtMode ? '打开插件配对向导' : '打开账号与引擎管理'}
                      </Button>
                      <Button
                        size="small"
                        icon={<BookOutlined />}
                        onClick={() => {
                          setGuideDefaultTab(isExtMode ? 'extension' : 'sidecar');
                          setGuideModalOpen(true);
                        }}
                      >
                        查看使用指南
                      </Button>
                    </div>
                  </div>
                )}
              </div>
            ) : (
              messages.map((msg) => {
                if (msg.role === 'system') {
                  return (
                    <div key={msg.id} className={botStyles.rowSystem}>
                      <div className={botStyles.bubbleSystem}>
                        <span>{msg.content}</span>
                        <span className={botStyles.monoId}>{msg.time}</span>
                      </div>
                    </div>
                  );
                }
                if (msg.role === 'user') {
                  return (
                    <div key={msg.id} className={botStyles.rowUser}>
                      <div className={botStyles.bubbleUser}>
                        <div className={botStyles.bubbleMeta}>
                          <span>你</span>
                          {msg.targetLabel && <span>→ {msg.targetLabel}</span>}
                          <span className={botStyles.monoId}>{msg.time}</span>
                          <Button
                            size="small"
                            type="text"
                            icon={<CopyOutlined />}
                            onClick={() => {
                              void copyTextToClipboard(msg.content).then((ok) => {
                                if (ok) message.success('已复制消息');
                                else message.error('复制失败，请手动选中复制');
                              });
                            }}
                          />
                        </div>
                        <div className={botStyles.bubbleText}>{msg.content}</div>
                      </div>
                    </div>
                  );
                }
                return (
                  <div key={msg.id} className={botStyles.rowAgent}>
                    <div className={botStyles.bubbleAgent}>
                      <div className={botStyles.bubbleMeta}>
                        <ApiOutlined />
                        <span>{msg.model || 'Gemini'}</span>
                        {msg.streaming && (
                          <span className={`${botStyles.liveBadge} ${botStyles.liveBadgeRunning}`}>
                            <span className={botStyles.pulseDot} />
                            生成中
                          </span>
                        )}
                        {msg.latencyMs != null && (
                          <span className={botStyles.monoId}>{msg.latencyMs}ms</span>
                        )}
                        <span className={botStyles.monoId}>{msg.time}</span>
                        {msg.content && (
                          <Button
                            size="small"
                            type="text"
                            icon={<CopyOutlined />}
                            onClick={() => {
                              void copyTextToClipboard(msg.content).then((ok) => {
                                if (ok) message.success('已复制回复');
                                else message.error('复制失败，请手动选中复制');
                              });
                            }}
                          />
                        )}
                      </div>
                      {msg.reasoning && (
                        <details className={botStyles.needsYouCard}>
                          <summary className={botStyles.channelMeta}>
                            思考过程（{msg.reasoning.length} 字）
                          </summary>
                          <div className={botStyles.bubbleText}>{msg.reasoning}</div>
                        </details>
                      )}
                      {msg.content ? (
                        <ChatMarkdown content={msg.content} />
                      ) : msg.streaming ? (
                        <div className={botStyles.channelMeta}>等待 Gemini 吐出首字…</div>
                      ) : null}
                    </div>
                  </div>
                );
              })
            )}
            {chatBusy && !isExtMode && (
              <div className={botStyles.rowSystem}>
                <div className={botStyles.bubbleSystem}>
                  <span className={botStyles.pulseDot} />
                  <span>Gemini 边车正在生成回复…</span>
                </div>
              </div>
            )}
          </div>

          {/* Bottom Composer */}
          <div className={botStyles.composer}>
            <div className={botStyles.composerBox}>
              <div className={botStyles.composerTop}>
                <div className={botStyles.composerControls}>
                  {isExtMode ? (
                    <>
                      <Select
                        size="small"
                        variant="borderless"
                        loading={extModelBusy}
                        disabled={!activeExtTab || chatBusy}
                        value={activeExtTab?.model || undefined}
                        placeholder="远程切换网页模型"
                        options={extWebModelOptions}
                        onChange={(val) => void handleSwitchExtWebModel(val)}
                      />
                      <Tooltip title="从 Chrome 网页端实时读取可选模型菜单">
                        <Button
                          size="small"
                          type="text"
                          icon={<SyncOutlined />}
                          loading={extModelBusy}
                          disabled={!activeExtTab || chatBusy}
                          onClick={() => void handleRefreshExtModels()}
                        />
                      </Tooltip>
                    </>
                  ) : (
                    <>
                      <Select
                        size="small"
                        variant="borderless"
                        value={chatModel}
                        onChange={setChatModel}
                        options={modelSelectOptions}
                      />
                      <Select
                        size="small"
                        variant="borderless"
                        value={chatThinking}
                        onChange={setChatThinking}
                        options={THINKING_OPTIONS}
                      />
                    </>
                  )}
                </div>
                {isExtMode && (
                  <Switch
                    size="small"
                    checked={chatNewTabSession}
                    onChange={setChatNewTabSession}
                    checkedChildren="每次新开对话"
                    unCheckedChildren="续接当前对话"
                  />
                )}
              </div>

              {!draft.trim() && (
                <div className={botStyles.quickPromptBar}>
                  <ThunderboltOutlined className="mb-muted" />
                  {QUICK_PROMPTS.map((qp) => (
                    <button
                      key={qp}
                      type="button"
                      className={botStyles.quickPromptChip}
                      disabled={!status?.reachable || chatBusy}
                      onClick={() => void handleSendChat(qp)}
                    >
                      {qp}
                    </button>
                  ))}
                </div>
              )}

              <div className={botStyles.composerInputRow}>
                <Input.TextArea
                  variant="borderless"
                  className={botStyles.composerTextarea}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  placeholder={
                    status?.reachable
                      ? '输入消息，按 Enter 发送（Shift+Enter 换行）…'
                      : '请先在右上角完成配对或启动边车…'
                  }
                  autoSize={{ minRows: 2, maxRows: 5 }}
                  onKeyDown={(e) => {
                    if (
                      e.key === 'Enter' &&
                      !e.shiftKey &&
                      !e.nativeEvent.isComposing &&
                      status?.reachable &&
                      !chatBusy
                    ) {
                      e.preventDefault();
                      void handleSendChat();
                    }
                  }}
                />
                {chatBusy ? (
                  <Button
                    danger
                    type="primary"
                    size="middle"
                    icon={<StopOutlined />}
                    onClick={() => void handleAbortChat()}
                  >
                    中止
                  </Button>
                ) : (
                  <Button
                    type="primary"
                    size="middle"
                    icon={<SendOutlined />}
                    disabled={!status?.reachable}
                    onClick={() => void handleSendChat()}
                  >
                    发送
                  </Button>
                )}
              </div>
            </div>
          </div>
        </section>
      </div>

      {/* Modals */}
      <GeminiWebGuideModal
        open={guideModalOpen}
        onClose={() => setGuideModalOpen(false)}
        defaultTab={guideDefaultTab}
        status={status}
        bridgePath={bridgePath}
      />

      <GeminiWebConnectionModal
        open={connModalOpen}
        onClose={() => setConnModalOpen(false)}
        isExtMode={isExtMode}
        status={status}
        bridgeAlive={bridgeAlive}
        extTabs={extTabs}
        accounts={accounts}
        cookieInput={cookieInput}
        onChangeCookieInput={setCookieInput}
        accountBusy={accountBusy}
        actionBusy={actionBusy}
        installing={installing}
        onRotateExtensionToken={() => void handleRotateExtensionToken()}
        onExtTabAction={(tabId, act) => void handleExtTabAction(tabId, act)}
        onSelectExtTab={(tabId) => setSelectedExtTabId(tabId)}
        onImportChrome={() => void handleImportChrome()}
        onImportCdp={() => void handleImportCdp()}
        onImportCookie={() => void handleImportCookie()}
        onToggleAccount={(id, en) => void handleToggleAccount(id, en)}
        onFetchAccountUsage={(id) => void handleFetchAccountUsage(id)}
        onVerifyAccount={(id) => void handleVerifyAccount(id)}
        onDeleteAccount={(id) => void handleDeleteAccount(id)}
        onSelectAccount={(id) => setSelectedAccountId(id)}
        onInstall={() => void handleInstall()}
        onStart={() => void handleStart()}
        onStop={() => void handleStop()}
        onKeepalive={(force) => void handleKeepalive(force)}
      />

      <GeminiWebSettingsModal
        open={settingsModalOpen}
        onClose={() => setSettingsModalOpen(false)}
        isExtMode={isExtMode}
        status={status}
        bridgePath={bridgePath}
        isDirty={isDirty}
        saving={saving}
        actionBusy={actionBusy}
        portInput={portInput}
        externalUrlInput={externalUrlInput}
        binPathInput={binPathInput}
        defaultModelInput={defaultModelInput}
        defaultThinkingInput={defaultThinkingInput}
        contextLimitInput={contextLimitInput}
        continueSessionInput={continueSessionInput}
        autoStartInput={autoStartInput}
        cdpAddressInput={cdpAddressInput}
        timeoutInput={timeoutInput}
        onChangePort={setPortInput}
        onChangeExternalUrl={setExternalUrlInput}
        onChangeBinPath={setBinPathInput}
        onChangeDefaultModel={setDefaultModelInput}
        onChangeDefaultThinking={setDefaultThinkingInput}
        onChangeContextLimit={setContextLimitInput}
        onChangeContinueSession={setContinueSessionInput}
        onChangeAutoStart={setAutoStartInput}
        onChangeCdpAddress={setCdpAddressInput}
        onChangeTimeout={setTimeoutInput}
        onRotateExtensionToken={() => void handleRotateExtensionToken()}
        onSave={() => void handleSaveConfig()}
        onDiscard={() => status && syncFromStatus(status)}
      />

      <GeminiWebModelsModal
        open={modelsModalOpen}
        onClose={() => setModelsModalOpen(false)}
        catalog={catalog}
        filteredModels={filteredModels}
        modelSearch={modelSearch}
        modelFilter={modelFilter}
        defaultModelInput={defaultModelInput}
        onChangeSearch={setModelSearch}
        onChangeFilter={setModelFilter}
        onSetDefaultModel={(id) => {
          setDefaultModelInput(id);
          message.info(`已填入默认模型：${id}（请在「设置」弹窗中保存生效）`);
        }}
        onPickModelForChat={(id) => {
          if (isExtMode && id.startsWith('gemini-ext-tab-')) {
            const parsed = Number(id.replace('gemini-ext-tab-', ''));
            if (Number.isFinite(parsed)) setSelectedExtTabId(parsed);
          } else {
            setChatModel(id);
          }
        }}
      />
    </div>
  );
}
