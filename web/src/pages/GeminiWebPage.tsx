import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Modal, Segmented, Select, Switch, Tooltip, message } from 'antd';
import {
  AppstoreOutlined,
  BookOutlined,
  ChromeOutlined,
  CodeOutlined,
  LinkOutlined,
  ReloadOutlined,
  SendOutlined,
  SettingOutlined,
  StopOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { ADMIN_UNAUTHORIZED_EVENT, apiFetch, getAdminToken, setAdminToken } from '../api';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import { PageHeader } from '../components/ui';
import { GeminiWebGuideModal } from './geminiWeb/GeminiWebGuideModal';
import {
  GeminiWebSidebar,
  type WebSidebarSessionItem,
} from './geminiWeb/GeminiWebSidebar';
import {
  applyAutoMcpPrefix,
  ASYNC_MODE_KEY,
  AUTO_MCP_ENABLED_KEY,
  AUTO_MCP_NAME_KEY,
  formatClock,
  isNeedReloadTabError,
  loadStoredThreads,
  makeThread,
  mapDomMessagesToItems,
  MAX_MSGS_PER_THREAD,
  MAX_THREADS,
  QUICK_PROMPTS,
  saveStoredThreads,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWeb/geminiWebUtils';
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
import { GeminiWebProfilesModal } from './geminiWeb/GeminiWebProfilesModal';
import { GeminiWebChatHeader } from './geminiWeb/GeminiWebChatHeader';
import { GeminiWebMessageFeed } from './geminiWeb/GeminiWebMessageFeed';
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
  const [draft, setDraft] = useState<string>('');
  const [asyncQueueMode, setAsyncQueueMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem(ASYNC_MODE_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [pendingAsyncCount, setPendingAsyncCount] = useState<number>(0);
  const asyncQueueChainRef = useRef<Promise<void>>(Promise.resolve());
  const [webSessionsByTab, setWebSessionsByTab] = useState<Record<number, WebSidebarSessionItem[]>>({});
  const [loadingTabId, setLoadingTabId] = useState<number | null>(null);
  const [activeWebSessionId, setActiveWebSessionId] = useState<string>('');
  const [activeWebSessionTitle, setActiveWebSessionTitle] = useState<string>('新会话');
  const [webSessionMessages, setWebSessionMessages] = useState<ChatMessageItem[]>([]);
  const lastSyncedTabRef = useRef<number | null>(null);
  const sessionReqSeqRef = useRef<number>(0);
  const reloadModalOpenRef = useRef<boolean>(false);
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

  // Persist auto-@MCP settings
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

  // Persist threads
  useEffect(() => {
    saveStoredThreads(threads);
  }, [threads]);

  const modeThreads = useMemo(
    () => threads.filter((t) => t.mode === 'sidecar'),
    [threads]
  );

  // Ensure activeThreadId always points to a sidecar thread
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

  const handleRefreshWebSessionsForTab = useCallback(
    async (tabId: number, silent = false, loadCurrentMessagesIfEmpty = false) => {
      const target = extTabs.find((t) => t.tab_id === tabId) || activeExtTab;
      if (!target) {
        if (!silent) message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      setLoadingTabId(target.tab_id);
      try {
        const res = await apiFetch<{
          ok: boolean;
          data?: {
            sessions?: WebSidebarSessionItem[];
            current_cid?: string;
            current_url?: string;
          };
        }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/sessions`);
        const list = res.data?.sessions || [];
        setWebSessionsByTab((prev) => ({ ...prev, [target.tab_id]: list }));
        const curCid = res.data?.current_cid || '';
        const isTargetActive = activeExtTab?.tab_id === target.tab_id;
        if (isTargetActive && curCid) {
          const matched = list.find((s) => s.id === curCid);
          setActiveWebSessionId(curCid);
          if (matched?.title) {
            setActiveWebSessionTitle(matched.title);
          }
          if (loadCurrentMessagesIfEmpty) {
            const seq = ++sessionReqSeqRef.current;
            const msgRes = await apiFetch<{
              ok: boolean;
              data?: {
                cid?: string;
                messages?: Array<{ role?: string; content?: string }>;
              };
            }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/messages`).catch(() => null);
            if (
              seq === sessionReqSeqRef.current &&
              msgRes?.data?.messages &&
              msgRes.data.messages.length > 0
            ) {
              setWebSessionMessages(mapDomMessagesToItems(msgRes.data.messages, target.model));
            }
          }
        }
        if (!silent) {
          message.success(`已同步标签页 #${target.tab_id} 真实会话 ${list.length} 条`);
        }
      } catch (e: unknown) {
        const errText = e instanceof Error ? e.message : '同步 Chrome 真实会话列表失败';
        if (
          !promptReloadGeminiTab(errText, () =>
            handleRefreshWebSessionsForTab(target.tab_id, silent, loadCurrentMessagesIfEmpty)
          )
        ) {
          if (!silent) message.error(errText);
        }
      } finally {
        setLoadingTabId((prev) => (prev === target.tab_id ? null : prev));
      }
    },
    [extTabs, activeExtTab, promptReloadGeminiTab]
  );

  const handleRefreshWebSessions = useCallback(
    async (silent = false, loadCurrentMessagesIfEmpty = false) => {
      if (!activeExtTab) {
        if (!silent) message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      await handleRefreshWebSessionsForTab(
        activeExtTab.tab_id,
        silent,
        loadCurrentMessagesIfEmpty
      );
    },
    [activeExtTab, handleRefreshWebSessionsForTab]
  );

  const handlePullWebMessages = useCallback(async () => {
    const target = activeExtTab;
    if (!target) {
      message.warning('请先连接至少 1 个 Chrome 标签页');
      return;
    }
    setActionBusy(true);
    try {
      const seq = ++sessionReqSeqRef.current;
      const res = await apiFetch<{
        ok: boolean;
        data?: {
          cid?: string;
          title?: string;
          messages?: Array<{ role?: string; content?: string }>;
        };
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/messages`);
      if (seq !== sessionReqSeqRef.current) return;
      const mapped = mapDomMessagesToItems(res.data?.messages || [], target.model);
      setWebSessionMessages(mapped);
      if (res.data?.cid) setActiveWebSessionId(res.data.cid);
      message.success(`已从标签页 #${target.tab_id} 同步 ${mapped.length} 条网页消息`);
    } catch (e: unknown) {
      const errText = e instanceof Error ? e.message : '拉取网页消息失败';
      if (!promptReloadGeminiTab(errText, handlePullWebMessages)) {
        message.error(errText);
      }
    } finally {
      setActionBusy(false);
    }
  }, [activeExtTab, promptReloadGeminiTab]);

  // Auto-sync real Web sidebar sessions & models when active Chrome tab connects or changes
  useEffect(() => {
    if (!isExtMode || !activeExtTab || !status?.reachable) {
      if (!isExtMode || !status?.reachable) {
        lastSyncedTabRef.current = null;
      }
      return;
    }
    if (lastSyncedTabRef.current !== activeExtTab.tab_id) {
      lastSyncedTabRef.current = activeExtTab.tab_id;
      void handleRefreshWebSessions(true, true);
      // Also auto-load web model menu once silently so dropdown has real models without manual click
      void apiFetch<{ ok: boolean; data?: { models?: string[] } }>(
        `/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/models`
      )
        .then((res) => {
          if (res.data?.models && res.data.models.length > 0) {
            setExtWebModels(res.data.models);
          }
        })
        .catch(() => {});
    }
  }, [isExtMode, activeExtTab, status?.reachable, handleRefreshWebSessions]);

  // Two-way auto-sync: only react when Chrome tab URL genuinely changes to another /app/<cid>
  const activeExtTabUrl = activeExtTab?.url || '';
  const lastObservedTabUrlRef = useRef<string>('');
  useEffect(() => {
    if (!isExtMode || !activeExtTab || !status?.reachable) {
      lastObservedTabUrlRef.current = '';
      return;
    }
    if (!activeExtTabUrl || activeExtTabUrl === lastObservedTabUrlRef.current) {
      return;
    }
    lastObservedTabUrlRef.current = activeExtTabUrl;
    if (chatBusy || webSessionsLoading) return;
    const m = activeExtTabUrl.match(/\/(?:u\/\d+\/)?app\/([a-zA-Z0-9_-]+)/);
    const urlCid = m ? m[1] : '';
    if (!urlCid || urlCid === activeWebSessionId) return;
    setActiveWebSessionId(urlCid);
    const matched = webSessions.find((s) => s.id === urlCid);
    if (matched?.title) {
      setActiveWebSessionTitle(matched.title);
    }
    const seq = ++sessionReqSeqRef.current;
    void apiFetch<{
      ok: boolean;
      data?: { messages?: Array<{ role?: string; content?: string }> };
    }>(`/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/messages`)
      .then((res) => {
        if (seq === sessionReqSeqRef.current && res.data?.messages) {
          setWebSessionMessages(mapDomMessagesToItems(res.data.messages, activeExtTab.model));
        }
      })
      .catch(() => {});
  }, [
    isExtMode,
    activeExtTab,
    activeExtTabUrl,
    status?.reachable,
    chatBusy,
    webSessionsLoading,
    activeWebSessionId,
    webSessions,
  ]);

  const handleSelectWebSessionForTab = async (tabId: number, sess: WebSidebarSessionItem) => {
    const target = extTabs.find((t) => t.tab_id === tabId) || activeExtTab;
    if (!target) {
      message.warning('请先连接至少 1 个 Chrome 标签页');
      return;
    }
    if (extTabs.length > 1 && selectedExtTabId !== target.tab_id) {
      setSelectedExtTabId(target.tab_id);
      lastSyncedTabRef.current = target.tab_id;
    }
    // Allow switching sessions while waiting for an ongoing reply: abort current mcpbox wait cleanly first
    if (abortRef.current) {
      abortRef.current.abort();
      abortRef.current = null;
      setChatBusy(false);
    }
    const seq = ++sessionReqSeqRef.current;
    setLoadingTabId(target.tab_id);
    try {
      const res = await apiFetch<{
        ok: boolean;
        data?: {
          cid?: string;
          url?: string;
          title?: string;
          messages?: Array<{ role?: string; content?: string }>;
        };
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/open-session`, {
        method: 'POST',
        body: JSON.stringify({ url: sess.url }),
      });
      if (seq !== sessionReqSeqRef.current) return;
      const mapped = mapDomMessagesToItems(res.data?.messages || [], target.model);
      const nextCid = res.data?.cid || sess.id;
      setActiveWebSessionId(nextCid);
      setActiveWebSessionTitle(sess.title);
      lastObservedTabUrlRef.current = res.data?.url || sess.url;
      setWebSessionMessages(mapped);
      setWebSessionsByTab((prev) => ({
        ...prev,
        [target.tab_id]: (prev[target.tab_id] || []).map((item) => ({
          ...item,
          active: item.id === nextCid,
        })),
      }));
      void load(true);
    } catch (e: unknown) {
      if (seq === sessionReqSeqRef.current) {
        const errText = e instanceof Error ? e.message : '切换 Chrome 网页会话失败';
        if (!promptReloadGeminiTab(errText, () => handleSelectWebSessionForTab(target.tab_id, sess))) {
          message.error(errText);
        }
      }
    } finally {
      if (seq === sessionReqSeqRef.current) {
        setLoadingTabId((prev) => (prev === target.tab_id ? null : prev));
      }
    }
  };

  const handleCreateNewThread = async () => {
    if (isExtMode) {
      if (abortRef.current) {
        abortRef.current.abort();
        abortRef.current = null;
        setChatBusy(false);
      }
      sessionReqSeqRef.current += 1;
      setActiveWebSessionId('');
      setActiveWebSessionTitle('新会话');
      if (activeExtTab) {
        setWebSessionsByTab((prev) => ({
          ...prev,
          [activeExtTab.tab_id]: (prev[activeExtTab.tab_id] || []).map((item) => ({
            ...item,
            active: false,
          })),
        }));
        try {
          await apiFetch(`/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/new-chat`, {
            method: 'POST',
          });
          setWebSessionMessages([
            {
              id: `sys_${Date.now()}`,
              role: 'system',
              content: `已在 Chrome 标签页 #${activeExtTab.tab_id} 开启全新对话`,
              time: formatClock(),
            },
          ]);
        } catch (e: unknown) {
          setWebSessionMessages([]);
          const errText = e instanceof Error ? e.message : '同步网页端新对话失败';
          if (!promptReloadGeminiTab(errText, handleCreateNewThread)) {
            message.warning(errText);
          }
        }
      } else {
        setWebSessionMessages([]);
      }
      return;
    }
    const fresh = makeThread('sidecar', '新会话');
    setThreads((prev) => [fresh, ...prev].slice(0, MAX_THREADS));
    setActiveThreadId(fresh.id);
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
        setExtWebModels([]);
        message.info('当前网页模式或账号等级未提供模型切换菜单（如任务模式/自动模型）');
      }
    } catch (e: unknown) {
      const errText = e instanceof Error ? e.message : '读取网页模型列表失败';
      if (!promptReloadGeminiTab(errText, handleRefreshExtModels)) {
        message.error(errText);
      }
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
      const errText = e instanceof Error ? e.message : '远程切换网页模型失败';
      if (!promptReloadGeminiTab(errText, () => handleSwitchExtWebModel(targetModelName))) {
        message.error(errText);
      }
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
      if (action === 'new-chat' && tabId === activeExtTab?.tab_id) {
        sessionReqSeqRef.current += 1;
        setActiveWebSessionId('');
        setActiveWebSessionTitle('新会话');
        setWebSessionsByTab((prev) => ({
          ...prev,
          [tabId]: (prev[tabId] || []).map((item) => ({ ...item, active: false })),
        }));
        setWebSessionMessages([]);
      }
      appendSystemNote(tip);
      await load(true);
    } catch (e: unknown) {
      const errText = e instanceof Error ? e.message : '执行标签页控制失败';
      if (!promptReloadGeminiTab(errText, () => handleExtTabAction(tabId, action))) {
        message.error(errText);
      }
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
    const rawPrompt = (overridePrompt ?? draft).trim();
    if (!rawPrompt) {
      message.warning('请输入要发送的内容');
      return;
    }
    const promptToSend = applyAutoMcpPrefix(rawPrompt, autoMcpEnabled, autoMcpName);
    if (!status?.reachable) {
      message.warning(
        isExtMode
          ? '请先在 Chrome 加载扩展并打开 gemini.google.com'
          : '请先启动本地 Go 边车并导入至少 1 个账号'
      );
      return;
    }

    let threadId = activeThread?.id;
    if (!isExtMode && !threadId) {
      const fresh = makeThread('sidecar', rawPrompt.slice(0, 20));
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
    const userMessageObj: ChatMessageItem = {
      id: userMsgId,
      role: 'user',
      content: promptToSend,
      targetLabel,
      model: effectiveModel,
      time: formatClock(),
    };
    if (isExtMode) {
      setWebSessionMessages((prev) => [...prev, userMessageObj].slice(-MAX_MSGS_PER_THREAD));
      if (activeWebSessionTitle === '新会话') {
        setActiveWebSessionTitle(rawPrompt.slice(0, 20));
      }
    } else if (threadId) {
      updateThreadMessages(threadId, (prev) => [...prev, userMessageObj], rawPrompt);
    }
    if (!overridePrompt) setDraft('');

    // Async queue mode (Chrome extension): enqueue trigger click & return immediately without blocking UI
    if (isExtMode && asyncQueueMode) {
      const sentTabId = activeExtTab?.tab_id ?? null;
      const sentSessionId = activeWebSessionId;
      setPendingAsyncCount((c) => c + 1);
      const runQueuedSend = async () => {
        try {
          await apiFetch<{
            ok: boolean;
            queued_async?: boolean;
            model?: string;
          }>('/api/admin/gemini-web/chat', {
            method: 'POST',
            body: JSON.stringify({
              prompt: promptToSend,
              model: effectiveModel,
              new_chat: chatNewTabSession,
              stream: false,
              async_mode: true,
            }),
          });
          const sameContext =
            activeExtTabIdRef.current === sentTabId &&
            activeWebSessionIdRef.current === sentSessionId;
          const noteText = `已按队列触发网页发送（异步，${targetLabel}）。网页端正在后台生成，随时可点右上角「同步消息」拉取回复`;
          if (sameContext) {
            appendSystemNote(noteText);
          } else {
            message.info(`异步队列已触发发送（${targetLabel}）`);
          }
          void load(true);
          if (sentTabId != null) {
            window.setTimeout(() => {
              void handleRefreshWebSessionsForTab(sentTabId, true, false);
            }, 3000);
          }
        } catch (e: unknown) {
          const errText = e instanceof Error ? e.message : '异步队列发送失败';
          if (
            activeExtTabIdRef.current === sentTabId &&
            activeWebSessionIdRef.current === sentSessionId
          ) {
            appendSystemNote(`异步发送失败：${errText}`);
          }
          if (!promptReloadGeminiTab(errText)) {
            message.error(errText);
          }
        } finally {
          setPendingAsyncCount((c) => Math.max(0, c - 1));
        }
      };
      asyncQueueChainRef.current = asyncQueueChainRef.current.then(runQueuedSend, runQueuedSend);
      return;
    }

    setChatBusy(true);

    const t0 = performance.now();
    const controller = new AbortController();
    abortRef.current = controller;

    if (isExtMode) {
      const assistantId = `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
      setWebSessionMessages((prev) =>
        [
          ...prev,
          {
            id: assistantId,
            role: 'assistant' as const,
            content: '',
            model: activeExtTab?.model || 'gemini-web-ext',
            streaming: true,
            time: formatClock(),
          },
        ].slice(-MAX_MSGS_PER_THREAD)
      );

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
                setWebSessionMessages((prev) =>
                  prev.map((m) =>
                    m.id === assistantId ? { ...m, content: fullText, model: finalModel } : m
                  )
                );
              }
              const delta = payload.choices?.[0]?.delta?.content;
              if (delta) {
                setWebSessionMessages((prev) =>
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
        setWebSessionMessages((prev) =>
          prev
            .map((m) =>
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
            .filter((m) => !(m.id === assistantId && !m.content.trim()))
        );
        if (streamErr) {
          appendSystemNote(`调用异常：${streamErr}`);
          if (!promptReloadGeminiTab(streamErr)) {
            message.error(streamErr);
          }
        }
        void load(true);
        void handleRefreshWebSessions(true, false);
      } catch (e: unknown) {
        const isAbort = e instanceof DOMException && e.name === 'AbortError';
        const latencyMs = Math.max(1, Math.round(performance.now() - t0));
        setWebSessionMessages((prev) =>
          prev
            .map((m) => (m.id === assistantId ? { ...m, streaming: false, latencyMs } : m))
            .filter((m) => !(m.id === assistantId && !m.content.trim()))
        );
        if (!isAbort) {
          const errText = e instanceof Error ? e.message : '流式调用失败';
          appendSystemNote(`调用失败：${errText}`);
          if (!promptReloadGeminiTab(errText)) {
            message.error(errText);
          }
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

  const currentHeaderTitle = isExtMode
    ? activeWebSessionTitle || '新会话'
    : activeThread?.title || '新会话';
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
          <>
            <Tooltip title="Chrome 插件：直控已登录的浏览器标签页（零风控）；Go 边车：使用 Cookie 协议在后台直连">
              <span>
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
              </span>
            </Tooltip>
            <Tooltip title="查看插件配对步骤、两种运行模式对比与常见问题排查">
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
            </Tooltip>
            {isExtMode && (
              <Tooltip title="配置化管理 Web AI 网页 DOM 选择器与模拟点击规则，保存后热推送至扩展无需重装">
                <Button
                  size="small"
                  icon={<CodeOutlined />}
                  onClick={() => setProfilesModalOpen(true)}
                >
                  站点配方
                </Button>
              </Tooltip>
            )}
            <Tooltip
              title={
                isExtMode
                  ? '查看配对 Token、导出内置 Chrome 扩展及管理在线标签页'
                  : '管理 Go 边车进程与导入/核验 Google Cookie 账号'
              }
            >
              <Button
                size="small"
                type={status?.reachable ? 'default' : 'primary'}
                icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
                onClick={() => setConnModalOpen(true)}
              >
                {isExtMode ? `配对与标签页 (${extTabs.length})` : `账号与引擎 (${accounts.length})`}
              </Button>
            </Tooltip>
            {!isExtMode && (
              <Tooltip title="查看并筛选当前 Go 边车返回的可用模型列表">
                <Button
                  size="small"
                  icon={<AppstoreOutlined />}
                  onClick={() => setModelsModalOpen(true)}
                >
                  模型 ({catalog?.models.length ?? status?.available_models ?? 0})
                </Button>
              </Tooltip>
            )}
            <Tooltip title="配置端口、超时时间、默认模型、连续会话与扩展配对参数">
              <Button
                size="small"
                icon={<SettingOutlined />}
                onClick={() => setSettingsModalOpen(true)}
              >
                {isDirty ? '设置 *' : '设置'}
              </Button>
            </Tooltip>
            <Tooltip title="重新拉取插件/边车连接状态、在线标签页与模型列表">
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
        {/* Left Sidebar: Tab-grouped Real Web Sessions (Extension) or Local Threads (Sidecar) */}
        <GeminiWebSidebar
          isExtMode={isExtMode}
          status={status}
          actionBusy={actionBusy}
          chatBusy={chatBusy}
          webSessionsByTab={webSessionsByTab}
          loadingTabId={loadingTabId}
          activeWebSessionId={activeWebSessionId}
          onRefreshWebSessionsForTab={(tabId) => void handleRefreshWebSessionsForTab(tabId, false, false)}
          onSelectWebSessionForTab={(tabId, sess) => void handleSelectWebSessionForTab(tabId, sess)}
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

        {/* Right Main Chatroom Pane */}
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

          {/* Chat Feed */}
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
                        disabled={!activeExtTab || chatBusy || extWebModelOptions.length === 0}
                        value={activeExtModelSelectValue}
                        placeholder={
                          extWebModelOptions.length === 0
                            ? activeExtTab?.model && activeExtTab.model !== 'gemini-web'
                              ? `${activeExtTab.model}（当前模式不可切）`
                              : '当前模式无模型菜单'
                            : activeExtTab?.model || '远程切换网页模型'
                        }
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
                  <Tooltip title="开启后发送消息时自动在开头注入 @MCP名称（若已包含则不重复注入）">
                    <Switch
                      size="small"
                      checked={autoMcpEnabled}
                      onChange={setAutoMcpEnabled}
                      checkedChildren="自动 @MCP"
                      unCheckedChildren="不注入 @"
                    />
                  </Tooltip>
                  {autoMcpEnabled && (
                    <Input
                      size="small"
                      prefix="@"
                      maxLength={32}
                      className={botStyles.mcpPrefixInput}
                      value={autoMcpName.replace(/^@+/, '')}
                      onChange={(e) => setAutoMcpName(e.target.value.replace(/^@+/, ''))}
                      placeholder="McpHome"
                    />
                  )}
                </div>
                {isExtMode && (
                  <div className="mb-row">
                    <Tooltip title="同步模式：发送后实时等待并流式展示网页回复；异步队列：按队列触发网页发送后立即返回，不阻塞当前页面操作或会话切换">
                      <Switch
                        size="small"
                        checked={asyncQueueMode}
                        onChange={setAsyncQueueMode}
                        checkedChildren="异步队列"
                        unCheckedChildren="同步实时"
                      />
                    </Tooltip>
                    <Tooltip title="开启后每次发送都会先让网页端点击「新对话」；关闭则继续在当前网页会话中追问">
                      <Switch
                        size="small"
                        checked={chatNewTabSession}
                        onChange={setChatNewTabSession}
                        checkedChildren="每次新开对话"
                        unCheckedChildren="续接当前对话"
                      />
                    </Tooltip>
                  </div>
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
                      ? autoMcpEnabled && autoMcpName.trim()
                        ? `输入消息（自动注入 @${autoMcpName.trim().replace(/^@+/, '')}），按 Enter 发送（Shift+Enter 换行）…`
                        : '输入消息，按 Enter 发送（Shift+Enter 换行）…'
                      : '请先在右上角完成配对或启动边车…'
                  }
                  autoSize={{ minRows: 2, maxRows: 5 }}
                  onKeyDown={(e) => {
                    if (
                      e.key === 'Enter' &&
                      !e.shiftKey &&
                      !e.nativeEvent.isComposing &&
                      status?.reachable &&
                      (!chatBusy || (isExtMode && asyncQueueMode))
                    ) {
                      e.preventDefault();
                      void handleSendChat();
                    }
                  }}
                />
                {chatBusy && !(isExtMode && asyncQueueMode) ? (
                  <Tooltip title="中止当前流式等待并向 Chrome 标签页发送停止指令">
                    <Button
                      danger
                      type="primary"
                      size="middle"
                      icon={<StopOutlined />}
                      onClick={() => void handleAbortChat()}
                    >
                      中止
                    </Button>
                  </Tooltip>
                ) : (
                  <Tooltip
                    title={
                      isExtMode && asyncQueueMode
                        ? '异步入队：立即排队触发网页发送，不阻塞当前界面（Enter 发送，Shift+Enter 换行）'
                        : '同步发送：实时等待并流式接收网页端回复（Enter 发送，Shift+Enter 换行）'
                    }
                  >
                    <Button
                      type="primary"
                      size="middle"
                      icon={<SendOutlined />}
                      disabled={!status?.reachable}
                      onClick={() => void handleSendChat()}
                    >
                      {isExtMode && asyncQueueMode
                        ? pendingAsyncCount > 0
                          ? `入队 (${pendingAsyncCount})`
                          : '入队发送'
                        : '发送'}
                    </Button>
                  </Tooltip>
                )}
              </div>
            </div>
          </div>
        </section>
      </div>

      {/* Modals */}
      <GeminiWebProfilesModal
        open={profilesModalOpen}
        onClose={() => setProfilesModalOpen(false)}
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
