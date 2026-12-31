import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Modal, message } from 'antd';
import { apiFetch } from '../api';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import { PageHeader } from '../components/ui';
import { GeminiWebGuideModal } from './geminiWeb/GeminiWebGuideModal';
import {
  GeminiWebSidebar,
  type WebSidebarSessionItem,
} from './geminiWeb/GeminiWebSidebar';
import {
  ASYNC_MODE_KEY,
  AUTO_MCP_ENABLED_KEY,
  AUTO_MCP_NAME_KEY,
  formatClock,
  isNeedReloadTabError,
  loadStoredThreads,
  makeThread,
  MAX_MSGS_PER_THREAD,
  saveStoredThreads,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWeb/geminiWebUtils';
import {
  GeminiWebConnectionModal,
  GeminiWebModelsModal,
  GeminiWebSettingsModal,
  type BridgeAccountItem,
  type BridgeGemItem,
  type GeminiWebCatalog,
  type GeminiWebStatus,
} from './geminiWeb/GeminiWebModals';
import { GeminiWebProfilesModal } from './geminiWeb/GeminiWebProfilesModal';
import { GeminiWebChatHeader } from './geminiWeb/GeminiWebChatHeader';
import { GeminiWebMessageFeed } from './geminiWeb/GeminiWebMessageFeed';
import { GeminiWebComposer } from './geminiWeb/GeminiWebComposer';
import { GeminiWebTopActions } from './geminiWeb/GeminiWebTopActions';
import { useGeminiWebSidecarActions } from './geminiWeb/useGeminiWebSidecarActions';
import { useGeminiWebExtSessions } from './geminiWeb/useGeminiWebExtSessions';
import { useGeminiWebChatTransport } from './geminiWeb/useGeminiWebChatTransport';
import botStyles from './bots/BotChatroomWorkspace.module.css';

interface BridgeAccountsResponse {
  version?: string;
  total: number;
  available: number;
  accounts: BridgeAccountItem[];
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
  const [profilesModalOpen, setProfilesModalOpen] = useState(false);
  const [guideDefaultTab, setGuideDefaultTab] = useState<
    'compare' | 'extension' | 'sidecar' | 'upstream'
  >('compare');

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
  const [autoMcpEnabled, setAutoMcpEnabled] = useState<boolean>(() => {
    try {
      const saved = localStorage.getItem(AUTO_MCP_ENABLED_KEY);
      return saved === null ? true : saved === 'true';
    } catch {
      return true;
    }
  });
  const [autoMcpName, setAutoMcpName] = useState<string>(() => {
    try {
      return localStorage.getItem(AUTO_MCP_NAME_KEY) || 'McpHome';
    } catch {
      return 'McpHome';
    }
  });
  const [asyncQueueMode, setAsyncQueueMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem(ASYNC_MODE_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [draft, setDraft] = useState<string>('');
  const [webSessionsByTab, setWebSessionsByTab] = useState<Record<number, WebSidebarSessionItem[]>>(
    {}
  );
  const [loadingTabId, setLoadingTabId] = useState<number | null>(null);
  const [activeWebSessionId, setActiveWebSessionId] = useState<string>('');
  const [activeWebSessionTitle, setActiveWebSessionTitle] = useState<string>('新会话');
  const [webSessionMessages, setWebSessionMessages] = useState<ChatMessageItem[]>([]);
  const [threads, setThreads] = useState<ChatThread[]>(() => {
    const stored = loadStoredThreads();
    return stored.length > 0 ? stored : [makeThread('sidecar', '默认会话')];
  });
  const [activeThreadId, setActiveThreadId] = useState<string>(() => {
    const stored = loadStoredThreads();
    return stored[0]?.id || '';
  });

  const feedRef = useRef<HTMLDivElement | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const sessionReqSeqRef = useRef<number>(0);
  const reloadModalOpenRef = useRef<boolean>(false);

  useEffect(() => {
    return () => {
      abortRef.current?.abort();
      abortRef.current = null;
    };
  }, []);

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
        if (!silent) syncFromStatus(data);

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

  const backendMode: 'extension' | 'sidecar' =
    status?.backend_mode === 'sidecar' ? 'sidecar' : 'extension';
  const isExtMode = backendMode === 'extension';
  const extTabs = useMemo(() => status?.extension_tabs || [], [status?.extension_tabs]);
  const bridgeAlive = Boolean(status?.reachable || status?.running);
  const bridgePath = status?.bridge_base_path || '/v1/gemini-web';

  useEffect(() => {
    if (isExtMode && selectedExtTabId != null && status != null) {
      if (!extTabs.some((t) => t.tab_id === selectedExtTabId)) {
        setSelectedExtTabId(null);
      }
    }
  }, [isExtMode, selectedExtTabId, extTabs, status]);

  useEffect(() => {
    try {
      localStorage.setItem(AUTO_MCP_ENABLED_KEY, String(autoMcpEnabled));
    } catch {
      // ignore
    }
  }, [autoMcpEnabled]);

  useEffect(() => {
    try {
      localStorage.setItem(AUTO_MCP_NAME_KEY, autoMcpName);
    } catch {
      // ignore
    }
  }, [autoMcpName]);

  useEffect(() => {
    try {
      localStorage.setItem(ASYNC_MODE_KEY, String(asyncQueueMode));
    } catch {
      // ignore
    }
  }, [asyncQueueMode]);

  useEffect(() => {
    saveStoredThreads(threads);
  }, [threads]);

  const modeThreads = useMemo(() => threads.filter((t) => t.mode === 'sidecar'), [threads]);

  useEffect(() => {
    if (modeThreads.length === 0) {
      const fresh = makeThread('sidecar', '新会话');
      setThreads((prev) => [fresh, ...prev]);
      setActiveThreadId(fresh.id);
    } else if (!modeThreads.some((t) => t.id === activeThreadId)) {
      setActiveThreadId(modeThreads[0].id);
    }
  }, [modeThreads, activeThreadId]);

  const activeThread = useMemo(
    () => modeThreads.find((t) => t.id === activeThreadId) || modeThreads[0] || null,
    [modeThreads, activeThreadId]
  );

  const messages = useMemo(
    () => (isExtMode ? webSessionMessages : activeThread?.messages || []),
    [isExtMode, webSessionMessages, activeThread]
  );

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

  const webSessions = useMemo(
    () => (activeExtTab ? webSessionsByTab[activeExtTab.tab_id] || [] : []),
    [activeExtTab, webSessionsByTab]
  );
  const webSessionsLoading = loadingTabId !== null;

  const activeExtTabIdRef = useRef<number | null>(null);
  const activeWebSessionIdRef = useRef<string>('');
  useEffect(() => {
    activeExtTabIdRef.current = activeExtTab?.tab_id ?? null;
  }, [activeExtTab?.tab_id]);
  useEffect(() => {
    activeWebSessionIdRef.current = activeWebSessionId;
  }, [activeWebSessionId]);

  const appendSystemNote = useCallback(
    (text: string, threadId = activeThread?.id) => {
      if (isExtMode) {
        setWebSessionMessages((prev) =>
          [
            ...prev,
            {
              id: `sys_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
              role: 'system' as const,
              content: text,
              time: formatClock(),
            },
          ].slice(-MAX_MSGS_PER_THREAD)
        );
        return;
      }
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
    [isExtMode, activeThread?.id, updateThreadMessages]
  );

  const promptReloadGeminiTab = useCallback(
    (errText: string, retryFn?: () => Promise<void>): boolean => {
      if (!isExtMode || !activeExtTab || !isNeedReloadTabError(errText)) return false;
      if (reloadModalOpenRef.current) return true;
      reloadModalOpenRef.current = true;
      const tabId = activeExtTab.tab_id;
      Modal.confirm({
        title: '需要刷新 Gemini Web',
        content: `Chrome 标签页 #${tabId} 需要重新注入扩展脚本才能继续操作，是否立即自动刷新该页面？`,
        okText: '立即刷新',
        cancelText: '稍后再说',
        afterClose: () => {
          reloadModalOpenRef.current = false;
        },
        onCancel: () => {
          reloadModalOpenRef.current = false;
        },
        onOk: async () => {
          try {
            await apiFetch(`/api/admin/gemini-web/extension/tabs/${tabId}/reload`, {
              method: 'POST',
            });
            message.success(`已自动刷新 Chrome 标签页 #${tabId}`);
            await load(true);
            if (retryFn) await retryFn();
          } catch (e: unknown) {
            message.error(e instanceof Error ? e.message : '自动刷新 Gemini 网页失败');
          } finally {
            reloadModalOpenRef.current = false;
          }
        },
      });
      return true;
    },
    [isExtMode, activeExtTab, load]
  );

  const {
    handleRefreshWebSessionsForTab,
    handleRefreshWebSessions,
    handlePullWebMessages,
    handleSelectWebSessionForTab,
    handleCreateNewThread,
    handleRefreshExtModels,
    handleSwitchExtWebModel,
    handleExtTabAction,
  } = useGeminiWebExtSessions({
    isExtMode,
    status,
    extTabs,
    activeExtTab,
    selectedExtTabId,
    setSelectedExtTabId,
    chatBusy,
    setChatBusy,
    setActionBusy,
    setExtModelBusy,
    setExtWebModels,
    webSessions,
    webSessionsLoading,
    setWebSessionsByTab,
    setLoadingTabId,
    activeWebSessionId,
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    setWebSessionMessages,
    setThreads,
    setActiveThreadId,
    appendSystemNote,
    promptReloadGeminiTab,
    load,
    abortRef,
    sessionReqSeqRef,
  });

  const {
    handleInstall,
    handleStart,
    handleStop,
    handleKeepalive,
    handleImportChrome,
    handleImportCdp,
    handleImportCookie,
    handleVerifyAccount,
    handleFetchAccountUsage,
    handleToggleAccount,
    handleDeleteAccount,
  } = useGeminiWebSidecarActions({
    cdpAddressInput,
    cookieInput,
    selectedAccountId,
    setInstalling,
    setActionBusy,
    setAccountBusy,
    setCookieInput,
    setSelectedAccountId,
    load,
  });

  const { pendingAsyncCount, handleSendChat, handleAbortChat } = useGeminiWebChatTransport({
    isExtMode,
    status,
    activeExtTab,
    extTabs,
    selectedExtTabId,
    selectedAccountId,
    chatModel,
    chatThinking,
    chatNewTabSession,
    asyncQueueMode,
    autoMcpEnabled,
    autoMcpName,
    draft,
    setDraft,
    setChatBusy,
    activeThread,
    setThreads,
    setActiveThreadId,
    activeWebSessionId,
    activeWebSessionTitle,
    setActiveWebSessionTitle,
    setWebSessionMessages,
    updateThreadMessages,
    appendSystemNote,
    promptReloadGeminiTab,
    load,
    handleRefreshWebSessions,
    handleRefreshWebSessionsForTab,
    abortRef,
    activeExtTabIdRef,
    activeWebSessionIdRef,
  });

  const handleDeleteThread = (threadId: string) => {
    setThreads((prev) => prev.filter((t) => t.id !== threadId));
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

  const currentHeaderTitle = isExtMode
    ? activeWebSessionTitle || '新会话'
    : activeThread?.title || '新会话';

  const currentHeaderSubline = isExtMode
    ? activeExtTab
      ? `Chrome 标签页 #${activeExtTab.tab_id} · ${activeExtTab.model || 'gemini-web'} · ${activeExtTab.title || 'Gemini'}`
      : '等待 Chrome 插件连接并打开 gemini.google.com'
    : selectedAccountId
      ? `定向账号：${selectedAccountId} · 模型：${chatModel || status?.default_model || 'gemini-auto'}`
      : `自动轮换（${accounts.length} 个账号）· 模型：${chatModel || status?.default_model || 'gemini-auto'}`;

  const modelSelectOptions = useMemo(() => {
    const base = [{ value: '', label: `默认 (${status?.default_model || 'gemini-auto'})` }];
    for (const m of catalog?.models || []) {
      base.push({ value: m.id, label: m.display_name || m.id });
    }
    for (const g of gems) {
      base.push({
        value: g.id,
        label: `[${g.kind === 'deep_research' ? 'Deep Research' : 'Gem'}] ${g.display_name}`,
      });
    }
    return base;
  }, [catalog?.models, gems, status?.default_model]);

  const extWebModelOptions = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    for (const m of extWebModels) {
      const clean = m.trim();
      if (!clean || seen.has(clean.toLowerCase())) continue;
      seen.add(clean.toLowerCase());
      list.push(clean);
    }
    return list.map((m) => ({ value: m, label: m }));
  }, [extWebModels]);

  const activeExtModelSelectValue = useMemo(() => {
    const cur = (activeExtTab?.model || '').trim();
    if (!cur || cur === 'gemini-web') return undefined;
    const lower = cur.toLowerCase();
    const exact = extWebModelOptions.find((o) => o.value.toLowerCase() === lower);
    if (exact) return exact.value;
    const partial = extWebModelOptions.find(
      (o) => lower.includes(o.value.toLowerCase()) || o.value.toLowerCase().includes(lower)
    );
    return partial ? partial.value : undefined;
  }, [activeExtTab?.model, extWebModelOptions]);

  return (
    <div className="mb-stack-12">
      <PageHeader
        title="Gemini Web 逆向桥接"
        description="默认使用 Chrome 插件直控（零风控、自动保留 Markdown），右侧可切换 Go 边车模式；左侧管理多会话与目标通道。"
        actions={
          <GeminiWebTopActions
            backendMode={backendMode}
            isExtMode={isExtMode}
            reachable={Boolean(status?.reachable)}
            actionBusy={actionBusy}
            loading={loading}
            isDirty={isDirty}
            extTabCount={extTabs.length}
            accountCount={accounts.length}
            modelCount={catalog?.models.length ?? status?.available_models ?? 0}
            onSwitchBackendMode={(m) => void handleSwitchBackendMode(m)}
            onOpenGuide={() => {
              setGuideDefaultTab(isExtMode ? 'compare' : 'sidecar');
              setGuideModalOpen(true);
            }}
            onOpenProfiles={() => setProfilesModalOpen(true)}
            onOpenConn={() => setConnModalOpen(true)}
            onOpenModels={() => setModelsModalOpen(true)}
            onOpenSettings={() => setSettingsModalOpen(true)}
            onReload={() => void load()}
          />
        }
      />

      <div className={botStyles.shell}>
        <GeminiWebSidebar
          isExtMode={isExtMode}
          status={status}
          actionBusy={actionBusy}
          chatBusy={chatBusy}
          webSessionsByTab={webSessionsByTab}
          loadingTabId={loadingTabId}
          activeWebSessionId={activeWebSessionId}
          onRefreshWebSessionsForTab={(tabId) =>
            void handleRefreshWebSessionsForTab(tabId, false, false)
          }
          onSelectWebSessionForTab={(tabId, sess) =>
            void handleSelectWebSessionForTab(tabId, sess)
          }
          sidecarThreads={modeThreads.map((t) => ({
            id: t.id,
            title: t.title,
            updatedAt: t.updatedAt,
            messageCount: t.messages.length,
          }))}
          activeThreadId={activeThread?.id || ''}
          onSelectSidecarThread={(id) => setActiveThreadId(id)}
          onDeleteSidecarThread={handleDeleteThread}
          onOpenConnModal={() => setConnModalOpen(true)}
          onCreateNewThread={() => void handleCreateNewThread()}
          onStartSidecar={() => void handleStart()}
          extTabs={extTabs}
          selectedExtTabId={selectedExtTabId}
          activeExtTabId={activeExtTab?.tab_id ?? null}
          onSelectExtTab={setSelectedExtTabId}
          accounts={accounts}
          selectedAccountId={selectedAccountId}
          onSelectAccount={setSelectedAccountId}
          gems={gems}
          chatModel={chatModel}
          onSelectGem={(g) => {
            setChatModel(g.id);
            setSelectedAccountId(g.account_id);
          }}
        />

        <section className={botStyles.chatCard}>
          <GeminiWebChatHeader
            title={currentHeaderTitle}
            subline={currentHeaderSubline}
            isExtMode={isExtMode}
            asyncQueueMode={asyncQueueMode}
            pendingAsyncCount={pendingAsyncCount}
            status={status}
            activeExtTab={activeExtTab}
            actionBusy={actionBusy}
            messageCount={messages.length}
            onPullWebMessages={() => void handlePullWebMessages()}
            onResetWebChat={(tabId) => void handleExtTabAction(tabId, 'new-chat')}
            onStopWebChat={(tabId) => void handleExtTabAction(tabId, 'stop')}
            onDoctor={() => void handleDoctor()}
            onClearMessages={() => {
              if (isExtMode) {
                setWebSessionMessages([]);
              } else if (activeThread) {
                updateThreadMessages(activeThread.id, () => []);
              }
            }}
          />

          <GeminiWebMessageFeed
            feedRef={feedRef}
            messages={messages}
            status={status}
            isExtMode={isExtMode}
            actionBusy={actionBusy}
            chatBusy={chatBusy}
            onStartSidecar={() => void handleStart()}
            onOpenConnModal={() => setConnModalOpen(true)}
            onOpenGuide={() => {
              setGuideDefaultTab(isExtMode ? 'extension' : 'sidecar');
              setGuideModalOpen(true);
            }}
          />

          <GeminiWebComposer
            isExtMode={isExtMode}
            reachable={Boolean(status?.reachable)}
            chatBusy={chatBusy}
            extModelBusy={extModelBusy}
            activeExtTab={activeExtTab}
            extWebModelOptions={extWebModelOptions}
            activeExtModelSelectValue={activeExtModelSelectValue}
            onSwitchExtWebModel={(val) => void handleSwitchExtWebModel(val)}
            onRefreshExtModels={() => void handleRefreshExtModels()}
            chatModel={chatModel}
            onChangeChatModel={setChatModel}
            modelSelectOptions={modelSelectOptions}
            chatThinking={chatThinking}
            onChangeChatThinking={setChatThinking}
            autoMcpEnabled={autoMcpEnabled}
            onChangeAutoMcpEnabled={setAutoMcpEnabled}
            autoMcpName={autoMcpName}
            onChangeAutoMcpName={setAutoMcpName}
            asyncQueueMode={asyncQueueMode}
            onChangeAsyncQueueMode={setAsyncQueueMode}
            chatNewTabSession={chatNewTabSession}
            onChangeChatNewTabSession={setChatNewTabSession}
            pendingAsyncCount={pendingAsyncCount}
            draft={draft}
            onChangeDraft={setDraft}
            onSendChat={(qp) => void handleSendChat(qp)}
            onAbortChat={() => void handleAbortChat()}
          />
        </section>
      </div>

      <GeminiWebProfilesModal
        open={profilesModalOpen}
        onClose={() => setProfilesModalOpen(false)}
        extTabs={extTabs}
      />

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
