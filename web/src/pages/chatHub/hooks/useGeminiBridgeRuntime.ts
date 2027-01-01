import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Modal, message } from 'antd';
import { apiFetch } from '../../../api';
import {
  ASYNC_MODE_KEY,
  AUTO_MCP_ENABLED_KEY,
  AUTO_MCP_NAME_KEY,
  applyAutoMcpPrefix,
  formatClock,
  isNeedReloadTabError,
  MAX_MSGS_PER_THREAD,
  type ChatMessageItem,
} from '../../geminiWeb/geminiWebUtils';
import {
  buildExtTabQuery,
  findExtTabByKey,
  getExtTabKey,
  type AsyncQueueTaskItem,
  type ExtChatAttachment,
  type GeminiWebStatus,
} from '../../geminiWeb/geminiWebTypes';
import type { WebSidebarSessionItem } from '../../geminiWeb/GeminiWebSidebar';
import { useGeminiWebConfig } from '../../geminiWeb/useGeminiWebConfig';
import { useGeminiWebExtSessions } from '../../geminiWeb/useGeminiWebExtSessions';
import { useGeminiWebSidecarActions } from '../../geminiWeb/useGeminiWebSidecarActions';
import { geminiExtTransport, sendGeminiExtAsync } from '../transports/geminiExtTransport';
import type { UnifiedTurnMessage } from '../hubTypes';

const AUTO_PULL_ASYNC_KEY = 'mcpbox_gemini_web_auto_pull_async';
const MAX_ATTACHMENTS = 4;
const MAX_ATTACHMENT_BYTES = 5 * 1024 * 1024;

export type BridgeModalName = 'connection' | 'settings' | 'models' | 'guide' | 'profiles';

export interface UseGeminiBridgeRuntimeParams {
  enabled: boolean;
  pollingActive: boolean;
}

export function useGeminiBridgeRuntime({
  enabled,
  pollingActive,
}: UseGeminiBridgeRuntimeParams) {
  // Modals state
  const [connModalOpen, setConnModalOpen] = useState(false);
  const [settingsModalOpen, setSettingsModalOpen] = useState(false);
  const [modelsModalOpen, setModelsModalOpen] = useState(false);
  const [guideModalOpen, setGuideModalOpen] = useState(false);
  const [profilesModalOpen, setProfilesModalOpen] = useState(false);
  const [guideDefaultTab, setGuideDefaultTab] = useState<
    'compare' | 'extension' | 'sidecar' | 'upstream'
  >('compare');
  const [modalModeOverride, setModalModeOverride] = useState<'extension' | 'sidecar' | null>(null);

  const anyModalOpen =
    connModalOpen || settingsModalOpen || modelsModalOpen || guideModalOpen || profilesModalOpen;

  // Busy & selection state
  const [installing, setInstalling] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [accountBusy, setAccountBusy] = useState(false);
  const [extChatBusy, setExtChatBusy] = useState(false);
  const [extModelBusy, setExtModelBusy] = useState(false);
  const [extWebModels, setExtWebModels] = useState<string[]>([]);

  // Models modal filters
  const [modelSearch, setModelSearch] = useState('');
  const [modelFilter, setModelFilter] = useState<'all' | 'thinking' | 'multimodal'>('all');

  // Bridge targeting
  const [selectedExtTabKey, setSelectedExtTabKey] = useState<string | null>(null);
  const [selectedAccountId, setSelectedAccountId] = useState<string>('');
  const [sidecarModel, setSidecarModel] = useState<string>('');
  const [sidecarThinking, setSidecarThinking] = useState<string>('');
  const [chatNewTabSession, setChatNewTabSession] = useState<boolean>(false);

  // Inherited Gemini Web preferences (zero user config reset)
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
  const [autoPullAsync, setAutoPullAsync] = useState<boolean>(() => {
    try {
      const saved = localStorage.getItem(AUTO_PULL_ASYNC_KEY);
      return saved === null ? true : saved === 'true';
    } catch {
      return true;
    }
  });
  const [attachments, setAttachments] = useState<ExtChatAttachment[]>([]);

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
    try {
      localStorage.setItem(AUTO_PULL_ASYNC_KEY, String(autoPullAsync));
    } catch {
      // ignore
    }
  }, [autoPullAsync]);

  const handleAddAttachments = useCallback((filesLike: FileList | File[]) => {
    const incoming = Array.from(filesLike || []);
    if (incoming.length === 0) return;
    for (const file of incoming) {
      if (file.size > MAX_ATTACHMENT_BYTES) {
        message.warning(`附件「${file.name}」超过 5MB 限制，已跳过`);
        continue;
      }
      const reader = new FileReader();
      reader.onload = () => {
        const result = typeof reader.result === 'string' ? reader.result : '';
        const base64 = result.includes(',') ? result.split(',')[1] : result;
        if (!base64) return;
        setAttachments((prev) => {
          if (prev.length >= MAX_ATTACHMENTS) {
            message.warning(`单次最多附带 ${MAX_ATTACHMENTS} 个附件`);
            return prev;
          }
          return [
            ...prev,
            {
              name: file.name || `paste_${Date.now()}.png`,
              mime_type: file.type || 'application/octet-stream',
              data_base64: base64,
            },
          ];
        });
      };
      reader.readAsDataURL(file);
    }
  }, []);

  const handleRemoveAttachment = useCallback((index: number) => {
    setAttachments((prev) => prev.filter((_, i) => i !== index));
  }, []);

  const clearAttachments = useCallback(() => {
    setAttachments([]);
  }, []);

  const config = useGeminiWebConfig({
    enabled,
    pollingActive: pollingActive || anyModalOpen,
    setActionBusy,
    setChatNewTabSession,
    setSelectedExtTabKey,
    setSelectedAccountId,
    setChatModel: setSidecarModel,
  });

  const { status, catalog, accounts, gems, load } = config;
  const backendMode: 'extension' | 'sidecar' =
    status?.backend_mode === 'sidecar' ? 'sidecar' : 'extension';
  const isExtMode = backendMode === 'extension';
  const extTabs = useMemo(() => status?.extension_tabs || [], [status?.extension_tabs]);
  const bridgeAlive = Boolean(status?.reachable || status?.running);
  const bridgePath = status?.bridge_base_path || '/v1/gemini-web';

  // Seamless (client_id, tab_id) reconnect re-binding
  const pinnedClientTabRef = useRef<{ clientId: string; tabId: number } | null>(null);
  useEffect(() => {
    if (!isExtMode || selectedExtTabKey == null || status == null) {
      if (selectedExtTabKey == null) pinnedClientTabRef.current = null;
      return;
    }
    const found = findExtTabByKey(extTabs, selectedExtTabKey);
    if (found) {
      if (found.client_id) {
        pinnedClientTabRef.current = { clientId: found.client_id, tabId: found.tab_id };
      }
      return;
    }
    const prev = pinnedClientTabRef.current;
    if (prev) {
      const rebound = extTabs.find(
        (t) => t.client_id === prev.clientId && t.tab_id === prev.tabId
      );
      if (rebound) {
        setSelectedExtTabKey(getExtTabKey(rebound));
        return;
      }
    }
    setSelectedExtTabKey(null);
  }, [isExtMode, selectedExtTabKey, extTabs, status]);

  const activeExtTab = useMemo(
    () =>
      selectedExtTabKey != null
        ? findExtTabByKey(extTabs, selectedExtTabKey)
        : extTabs[0] || null,
    [extTabs, selectedExtTabKey]
  );

  const activeExtTabKey = useMemo(
    () => (activeExtTab ? getExtTabKey(activeExtTab) : null),
    [activeExtTab]
  );

  // Ephemeral in-memory browser DOM projection (NEVER persisted to mcp_box_hub_sessions_v2)
  const [webSessionsByTab, setWebSessionsByTab] = useState<
    Record<string, WebSidebarSessionItem[]>
  >({});
  const [loadingTabKey, setLoadingTabKey] = useState<string | null>(null);
  const [activeWebSessionId, setActiveWebSessionId] = useState<string>('');
  const [activeWebSessionTitle, setActiveWebSessionTitle] = useState<string>('新会话');
  const [webSessionMessages, setWebSessionMessages] = useState<ChatMessageItem[]>([]);

  const extAbortRef = useRef<AbortController | null>(null);
  const sessionReqSeqRef = useRef<number>(0);
  const reloadModalOpenRef = useRef<boolean>(false);
  const activeExtTabKeyRef = useRef<string | null>(null);
  const activeWebSessionIdRef = useRef<string>('');

  useEffect(() => {
    activeExtTabKeyRef.current = activeExtTabKey;
  }, [activeExtTabKey]);
  useEffect(() => {
    activeWebSessionIdRef.current = activeWebSessionId;
  }, [activeWebSessionId]);

  useEffect(() => {
    return () => {
      extAbortRef.current?.abort();
      extAbortRef.current = null;
    };
  }, []);

  const appendExtSystemNote = useCallback((text: string) => {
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
  }, []);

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
            await apiFetch(
              `/api/admin/gemini-web/extension/tabs/${tabId}/reload${buildExtTabQuery(activeExtTab)}`,
              { method: 'POST' }
            );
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

  // Dummy no-op thread setters because Sidecar threads now live in useDirectSessionStore
  const noopSetThreads = useCallback(() => {}, []);
  const noopSetActiveThreadId = useCallback(() => {}, []);

  const webSessions = useMemo(
    () => (activeExtTabKey ? webSessionsByTab[activeExtTabKey] || [] : []),
    [activeExtTabKey, webSessionsByTab]
  );

  const extSessions = useGeminiWebExtSessions({
    isExtMode: enabled && isExtMode,
    status,
    extTabs,
    activeExtTab,
    selectedExtTabKey,
    setSelectedExtTabKey,
    chatBusy: extChatBusy,
    setChatBusy: setExtChatBusy,
    setActionBusy,
    setExtModelBusy,
    setExtWebModels,
    webSessions,
    webSessionsLoading: loadingTabKey !== null,
    setWebSessionsByTab,
    setLoadingTabKey,
    activeWebSessionId,
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    setWebSessionMessages,
    setThreads: noopSetThreads,
    setActiveThreadId: noopSetActiveThreadId,
    appendSystemNote: appendExtSystemNote,
    promptReloadGeminiTab,
    load,
    abortRef: extAbortRef,
    sessionReqSeqRef,
  });

  const sidecarActions = useGeminiWebSidecarActions({
    cdpAddressInput: config.cdpAddressInput,
    cookieInput: config.cookieInput,
    selectedAccountId,
    setInstalling,
    setActionBusy,
    setAccountBusy,
    setCookieInput: config.setCookieInput,
    setSelectedAccountId,
    load,
  });

  // Async queue management for Chrome Extension mode
  const [pendingAsyncCount, setPendingAsyncCount] = useState(0);
  const [asyncQueueItems, setAsyncQueueItems] = useState<AsyncQueueTaskItem[]>([]);
  const asyncQueueChainRef = useRef<Promise<void>>(Promise.resolve());
  const cancelledAsyncIdsRef = useRef<Set<string>>(new Set());
  const autoPullTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (autoPullTimerRef.current != null) {
        window.clearTimeout(autoPullTimerRef.current);
        autoPullTimerRef.current = null;
      }
    };
  }, []);

  const cancelAsyncQueueItem = useCallback((id: string) => {
    cancelledAsyncIdsRef.current.add(id);
    setAsyncQueueItems((prev) =>
      prev.map((item) =>
        item.id === id && item.status === 'queued' ? { ...item, status: 'cancelled' } : item
      )
    );
  }, []);

  const clearAsyncQueueItems = useCallback(() => {
    setAsyncQueueItems((prev) =>
      prev.filter((item) => item.status === 'queued' || item.status === 'sending')
    );
  }, []);

  const scheduleAutoPullAfterAsync = useCallback(
    (tabKey: string, sessionId: string) => {
      if (autoPullTimerRef.current != null) {
        window.clearTimeout(autoPullTimerRef.current);
        autoPullTimerRef.current = null;
      }
      let attempt = 0;
      const delays = [5000, 6000, 8000, 10000, 10000, 12000, 12000, 15000];
      const pollOnce = async () => {
        autoPullTimerRef.current = null;
        if (
          activeExtTabKeyRef.current !== tabKey ||
          activeWebSessionIdRef.current !== sessionId
        ) {
          return;
        }
        try {
          const st = await apiFetch<GeminiWebStatus>('/api/admin/gemini-web/status');
          const liveTab = findExtTabByKey(st.extension_tabs || [], tabKey);
          if (liveTab && !liveTab.busy && (liveTab.queue_depth || 0) === 0) {
            await extSessions.handlePullWebMessages();
            return;
          }
        } catch {
          // ignore transient poll error
        }
        attempt += 1;
        if (attempt < delays.length) {
          autoPullTimerRef.current = window.setTimeout(() => {
            void pollOnce();
          }, delays[attempt]);
        }
      };
      autoPullTimerRef.current = window.setTimeout(() => {
        void pollOnce();
      }, delays[0]);
    },
    [extSessions]
  );

  const sendExtMessage = useCallback(
    async (rawPromptInput: string) => {
      const rawPrompt = rawPromptInput.trim();
      if (!rawPrompt) return;
      if (!status?.reachable) {
        message.warning('请先在 Chrome 加载扩展并打开 gemini.google.com');
        return;
      }
      const promptToSend = applyAutoMcpPrefix(rawPrompt, autoMcpEnabled, autoMcpName);
      const pinnedTab = selectedExtTabKey ? findExtTabByKey(extTabs, selectedExtTabKey) : null;
      const targetTab = pinnedTab || activeExtTab;
      const targetLabel = targetTab
        ? `#${targetTab.tab_id} ${targetTab.model || 'Gemini'}`
        : 'Chrome 自动调度';

      const outgoingAttachments = [...attachments];
      if (outgoingAttachments.length > 0) clearAttachments();

      const userMsg: ChatMessageItem = {
        id: `u_${Date.now()}`,
        role: 'user',
        content: promptToSend,
        targetLabel,
        time: formatClock(),
      };
      setWebSessionMessages((prev) => [...prev, userMsg].slice(-MAX_MSGS_PER_THREAD));
      if (activeWebSessionTitle === '新会话') {
        setActiveWebSessionTitle(rawPrompt.slice(0, 20));
      }

      if (asyncQueueMode) {
        const sentTabKey = targetTab ? getExtTabKey(targetTab) : null;
        const sentTabId = targetTab?.tab_id ?? null;
        const sentSessionId = activeWebSessionId;
        const taskId = `aq_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
        setAsyncQueueItems((prev) =>
          [
            {
              id: taskId,
              promptPreview: rawPrompt.slice(0, 48),
              targetLabel,
              tabId: sentTabId,
              status: 'queued' as const,
              createdAt: formatClock(),
            },
            ...prev,
          ].slice(0, 20)
        );
        setPendingAsyncCount((c) => c + 1);

        const runQueued = async () => {
          if (cancelledAsyncIdsRef.current.has(taskId)) {
            cancelledAsyncIdsRef.current.delete(taskId);
            setPendingAsyncCount((c) => Math.max(0, c - 1));
            return;
          }
          setAsyncQueueItems((prev) =>
            prev.map((item) => (item.id === taskId ? { ...item, status: 'sending' } : item))
          );
          try {
            const { forceNewChat } = await extSessions.waitPendingNewChat(sentTabKey);
            await sendGeminiExtAsync({
              prompt: promptToSend,
              extTab: pinnedTab,
              newChat: chatNewTabSession || forceNewChat,
              attachments: outgoingAttachments,
            });
            setAsyncQueueItems((prev) =>
              prev.map((item) => (item.id === taskId ? { ...item, status: 'sent' } : item))
            );
            const sameContext =
              activeExtTabKeyRef.current === sentTabKey &&
              activeWebSessionIdRef.current === sentSessionId;
            const noteText = autoPullAsync
              ? `已按队列触发网页发送（异步，${targetLabel}）。网页端生成完成后将自动静默回填回复，也可随时点「同步消息」`
              : `已按队列触发网页发送（异步，${targetLabel}）。网页端正在后台生成，随时可点「同步消息」拉取回复`;
            if (sameContext) appendExtSystemNote(noteText);
            else message.info(`异步队列已触发发送（${targetLabel}）`);
            void load(true);
            if (sentTabKey != null) {
              window.setTimeout(() => {
                void extSessions.handleRefreshWebSessionsForTab(sentTabKey, true, false);
              }, 3000);
              if (autoPullAsync) {
                scheduleAutoPullAfterAsync(sentTabKey, sentSessionId);
              }
            }
          } catch (e: unknown) {
            const errText = e instanceof Error ? e.message : '异步队列发送失败';
            setAsyncQueueItems((prev) =>
              prev.map((item) =>
                item.id === taskId ? { ...item, status: 'error', error: errText } : item
              )
            );
            if (
              activeExtTabKeyRef.current === sentTabKey &&
              activeWebSessionIdRef.current === sentSessionId
            ) {
              appendExtSystemNote(`异步发送失败：${errText}`);
            }
            if (!promptReloadGeminiTab(errText)) message.error(errText);
          } finally {
            setPendingAsyncCount((c) => Math.max(0, c - 1));
          }
        };
        asyncQueueChainRef.current = asyncQueueChainRef.current.then(runQueued, runQueued);
        return;
      }

      // Synchronous streaming SSE over Chrome Extension
      setExtChatBusy(true);
      const controller = new AbortController();
      extAbortRef.current = controller;
      const assistantId = `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
      setWebSessionMessages((prev) =>
        [
          ...prev,
          {
            id: assistantId,
            role: 'assistant' as const,
            content: '',
            model: targetTab?.model || 'gemini-web-ext',
            streaming: true,
            time: formatClock(),
          },
        ].slice(-MAX_MSGS_PER_THREAD)
      );

      try {
        const targetTabKey = targetTab ? getExtTabKey(targetTab) : null;
        const { forceNewChat } = await extSessions.waitPendingNewChat(targetTabKey);
        const finalMsg = await geminiExtTransport.send({
          sessionId: activeWebSessionId || 'ext',
          transportKind: 'gemini-ext',
          prompt: promptToSend,
          bridgeOptions: {
            extTab: pinnedTab,
            newTabSession: chatNewTabSession || forceNewChat,
            attachments: outgoingAttachments,
          },
          signal: controller.signal,
          onDelta: (patch) => {
            setWebSessionMessages((prev) =>
              prev.map((m) => {
                if (m.id !== assistantId) return m;
                const nextContent =
                  typeof patch.replaceContent === 'string'
                    ? patch.replaceContent
                    : patch.contentDelta
                      ? m.content + patch.contentDelta
                      : m.content;
                return {
                  ...m,
                  content: nextContent,
                  model: patch.model || m.model,
                };
              })
            );
          },
        });
        setWebSessionMessages((prev) =>
          prev.map((m) =>
            m.id === assistantId
              ? {
                  ...m,
                  content: finalMsg.content,
                  model: finalMsg.model || m.model,
                  latencyMs: finalMsg.latencyMs,
                  streaming: false,
                }
              : m
          )
        );
        void load(true);
        void extSessions.handleRefreshWebSessions(true, false);
      } catch (e: unknown) {
        const isAbort = e instanceof DOMException && e.name === 'AbortError';
        setWebSessionMessages((prev) =>
          prev
            .map((m) => (m.id === assistantId ? { ...m, streaming: false } : m))
            .filter((m) => !(m.id === assistantId && !m.content.trim()))
        );
        if (!isAbort) {
          const errText = e instanceof Error ? e.message : '流式调用失败';
          appendExtSystemNote(`调用失败：${errText}`);
          if (!promptReloadGeminiTab(errText)) message.error(errText);
        }
      } finally {
        if (extAbortRef.current === controller) extAbortRef.current = null;
        setExtChatBusy(false);
      }
    },
    [
      status?.reachable,
      autoMcpEnabled,
      autoMcpName,
      selectedExtTabKey,
      extTabs,
      activeExtTab,
      attachments,
      clearAttachments,
      activeWebSessionTitle,
      asyncQueueMode,
      activeWebSessionId,
      chatNewTabSession,
      autoPullAsync,
      appendExtSystemNote,
      load,
      extSessions,
      scheduleAutoPullAfterAsync,
      promptReloadGeminiTab,
    ]
  );

  const abortExtChat = useCallback(async () => {
    if (extAbortRef.current) {
      extAbortRef.current.abort();
      extAbortRef.current = null;
    }
    const targetTab = activeExtTab || extTabs.find((t) => t.busy) || extTabs[0];
    await geminiExtTransport.abort?.({ extTab: targetTab });
    setExtChatBusy(false);
    appendExtSystemNote('已手动中止本次生成');
  }, [activeExtTab, extTabs, appendExtSystemNote]);

  const unifiedExtMessages = useMemo<UnifiedTurnMessage[]>(
    () =>
      webSessionMessages.map((m) => ({
        id: m.id,
        role: m.role,
        content: m.content,
        reasoning: m.reasoning,
        model: m.model,
        finishReason: m.finishReason,
        latencyMs: m.latencyMs,
        targetLabel: m.targetLabel,
        streaming: m.streaming,
        createdAt: m.time || new Date().toISOString(),
      })),
    [webSessionMessages]
  );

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

  const openModal = useCallback(
    (name: BridgeModalName, modeOverride?: 'extension' | 'sidecar') => {
      setModalModeOverride(modeOverride ?? null);
      if (name === 'connection') setConnModalOpen(true);
      else if (name === 'settings') setSettingsModalOpen(true);
      else if (name === 'models') setModelsModalOpen(true);
      else if (name === 'profiles') setProfilesModalOpen(true);
      else if (name === 'guide') {
        setGuideDefaultTab(
          modeOverride === 'extension'
            ? 'extension'
            : modeOverride === 'sidecar'
              ? 'sidecar'
              : isExtMode
                ? 'compare'
                : 'sidecar'
        );
        setGuideModalOpen(true);
      }
    },
    [isExtMode]
  );

  return {
    // Status & mode
    status,
    catalog,
    accounts,
    gems,
    backendMode,
    isExtMode,
    extTabs,
    bridgeAlive,
    bridgePath,
    loading: config.loading,
    saving: config.saving,
    isDirty: config.isDirty,
    load,
    syncFromStatus: config.syncFromStatus,
    handleSwitchBackendMode: config.handleSwitchBackendMode,
    handleDoctor: config.handleDoctor,
    handleRotateExtensionToken: config.handleRotateExtensionToken,
    handleSaveConfig: config.handleSaveConfig,

    // Config inputs
    configInputs: {
      portInput: config.portInput,
      setPortInput: config.setPortInput,
      externalUrlInput: config.externalUrlInput,
      setExternalUrlInput: config.setExternalUrlInput,
      binPathInput: config.binPathInput,
      setBinPathInput: config.setBinPathInput,
      defaultModelInput: config.defaultModelInput,
      setDefaultModelInput: config.setDefaultModelInput,
      defaultThinkingInput: config.defaultThinkingInput,
      setDefaultThinkingInput: config.setDefaultThinkingInput,
      contextLimitInput: config.contextLimitInput,
      setContextLimitInput: config.setContextLimitInput,
      continueSessionInput: config.continueSessionInput,
      setContinueSessionInput: config.setContinueSessionInput,
      autoStartInput: config.autoStartInput,
      setAutoStartInput: config.setAutoStartInput,
      cdpAddressInput: config.cdpAddressInput,
      setCdpAddressInput: config.setCdpAddressInput,
      timeoutInput: config.timeoutInput,
      setTimeoutInput: config.setTimeoutInput,
      cookieInput: config.cookieInput,
      setCookieInput: config.setCookieInput,
    },

    // Busy states
    installing,
    actionBusy,
    accountBusy,
    extChatBusy,
    extModelBusy,

    // Targeting
    selectedExtTabKey,
    setSelectedExtTabKey,
    activeExtTab,
    activeExtTabKey,
    selectedAccountId,
    setSelectedAccountId,
    sidecarModel,
    setSidecarModel,
    sidecarThinking,
    setSidecarThinking,
    chatNewTabSession,
    setChatNewTabSession,

    // Ext web sessions (ephemeral DOM projection)
    webSessionsByTab,
    loadingTabKey,
    activeWebSessionId,
    activeWebSessionTitle,
    webSessionMessages,
    unifiedExtMessages,
    clearExtMessages: () => setWebSessionMessages([]),
    extWebModelOptions,
    activeExtModelSelectValue,
    extSessions,
    sendExtMessage,
    abortExtChat,

    // Ext composer prefs & attachments & async queue
    autoMcpEnabled,
    setAutoMcpEnabled,
    autoMcpName,
    setAutoMcpName,
    asyncQueueMode,
    setAsyncQueueMode,
    autoPullAsync,
    setAutoPullAsync,
    attachments,
    handleAddAttachments,
    handleRemoveAttachment,
    clearAttachments,
    pendingAsyncCount,
    asyncQueueItems,
    cancelAsyncQueueItem,
    clearAsyncQueueItems,

    // Sidecar lifecycle & account actions
    sidecarActions,

    // Modals state & openers
    modals: {
      connModalOpen,
      setConnModalOpen,
      settingsModalOpen,
      setSettingsModalOpen,
      modelsModalOpen,
      setModelsModalOpen,
      guideModalOpen,
      setGuideModalOpen,
      profilesModalOpen,
      setProfilesModalOpen,
      guideDefaultTab,
      setGuideDefaultTab,
      modalModeOverride,
      setModalModeOverride,
      modelSearch,
      setModelSearch,
      modelFilter,
      setModelFilter,
      filteredModels,
      openModal,
      anyModalOpen,
    },
  };
}

export type GeminiBridgeRuntime = ReturnType<typeof useGeminiBridgeRuntime>;
