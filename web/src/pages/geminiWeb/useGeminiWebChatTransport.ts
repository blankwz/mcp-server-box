import { useCallback, useEffect, useRef, useState } from 'react';
import type { Dispatch, MutableRefObject, SetStateAction } from 'react';
import { message } from 'antd';
import { ADMIN_UNAUTHORIZED_EVENT, apiFetch, getAdminToken, setAdminToken } from '../../api';
import {
  applyAutoMcpPrefix,
  formatClock,
  makeThread,
  MAX_MSGS_PER_THREAD,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWebUtils';
import {
  buildExtTabModelId,
  buildExtTabQuery,
  findExtTabByKey,
  getExtTabKey,
  type ExtTabInfo,
  type GeminiWebStatus,
} from './geminiWebTypes';

export interface ExtChatAttachment {
  name: string;
  mime_type: string;
  data_base64: string;
}

export interface AsyncQueueTaskItem {
  id: string;
  promptPreview: string;
  targetLabel: string;
  tabId: number | null;
  status: 'queued' | 'sending' | 'sent' | 'error' | 'cancelled';
  createdAt: string;
  error?: string;
}

interface UseGeminiWebChatTransportParams {
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  activeExtTab: ExtTabInfo | null;
  extTabs: ExtTabInfo[];
  selectedExtTabKey: string | null;
  selectedAccountId: string;
  chatModel: string;
  chatThinking: string;
  chatNewTabSession: boolean;
  asyncQueueMode: boolean;
  autoPullAsync: boolean;
  autoMcpEnabled: boolean;
  autoMcpName: string;
  draft: string;
  setDraft: (v: string) => void;
  attachments: ExtChatAttachment[];
  onClearAttachments: () => void;
  onPullWebMessages: () => Promise<void>;
  setChatBusy: (v: boolean) => void;
  activeThread: ChatThread | null;
  setThreads: Dispatch<SetStateAction<ChatThread[]>>;
  setActiveThreadId: (id: string) => void;
  activeWebSessionId: string;
  activeWebSessionTitle: string;
  setActiveWebSessionTitle: (title: string) => void;
  setWebSessionMessages: Dispatch<SetStateAction<ChatMessageItem[]>>;
  updateThreadMessages: (
    threadId: string,
    updater: (prev: ChatMessageItem[]) => ChatMessageItem[],
    nextTitle?: string
  ) => void;
  appendSystemNote: (text: string, threadId?: string) => void;
  promptReloadGeminiTab: (errText: string, retryFn?: () => Promise<void>) => boolean;
  load: (silent?: boolean) => Promise<void>;
  handleRefreshWebSessions: (silent?: boolean, loadCurrentMessagesIfEmpty?: boolean) => Promise<void>;
  handleRefreshWebSessionsForTab: (
    tabKey: string,
    silent?: boolean,
    loadCurrentMessagesIfEmpty?: boolean
  ) => Promise<void>;
  abortRef: MutableRefObject<AbortController | null>;
  activeExtTabKeyRef: MutableRefObject<string | null>;
  activeWebSessionIdRef: MutableRefObject<string>;
}

export function useGeminiWebChatTransport({
  isExtMode,
  status,
  activeExtTab,
  extTabs,
  selectedExtTabKey,
  selectedAccountId,
  chatModel,
  chatThinking,
  chatNewTabSession,
  asyncQueueMode,
  autoPullAsync,
  autoMcpEnabled,
  autoMcpName,
  draft,
  setDraft,
  attachments,
  onClearAttachments,
  onPullWebMessages,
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
  activeExtTabKeyRef,
  activeWebSessionIdRef,
}: UseGeminiWebChatTransportParams) {
  const [pendingAsyncCount, setPendingAsyncCount] = useState<number>(0);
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
    setAsyncQueueItems((prev) => prev.filter((item) => item.status === 'queued' || item.status === 'sending'));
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
            await onPullWebMessages();
            return;
          }
        } catch {
          // Ignore transient poll error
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
    [activeExtTabKeyRef, activeWebSessionIdRef, onPullWebMessages]
  );

  const handleAbortChat = useCallback(async () => {
    if (abortRef.current) {
      abortRef.current.abort();
      abortRef.current = null;
    }
    if (isExtMode) {
      const targetTab = activeExtTab || extTabs.find((t) => t.busy) || extTabs[0];
      if (targetTab) {
        try {
          await apiFetch(
            `/api/admin/gemini-web/extension/tabs/${targetTab.tab_id}/stop${buildExtTabQuery(targetTab)}`,
            {
              method: 'POST',
            }
          );
        } catch {
          // Best-effort remote stop
        }
      }
    }
    setChatBusy(false);
    appendSystemNote('已手动中止本次生成');
  }, [abortRef, isExtMode, activeExtTab, extTabs, setChatBusy, appendSystemNote]);

  const handleSendChat = useCallback(
    async (overridePrompt?: string) => {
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

      const pinnedTab = selectedExtTabKey ? findExtTabByKey(extTabs, selectedExtTabKey) : null;
      const effectiveModel = isExtMode
        ? pinnedTab
          ? buildExtTabModelId(pinnedTab)
          : 'gemini-web-ext'
        : chatModel.trim() || undefined;

      const targetLabel = isExtMode
        ? activeExtTab
          ? `#${activeExtTab.tab_id} ${activeExtTab.model || 'Gemini'}`
          : 'Chrome 自动调度'
        : selectedAccountId
          ? `账号 ${selectedAccountId}`
          : '边车自动轮换';

      const userMessageObj: ChatMessageItem = {
        id: `u_${Date.now()}`,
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
      const outgoingAttachments = isExtMode ? [...attachments] : [];
      if (!overridePrompt) setDraft('');
      if (outgoingAttachments.length > 0) onClearAttachments();

      // Async queue mode (Chrome extension): enqueue trigger click & return immediately
      if (isExtMode && asyncQueueMode) {
        const sentTabKey = activeExtTab ? getExtTabKey(activeExtTab) : null;
        const sentTabId = activeExtTab?.tab_id ?? null;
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
        const runQueuedSend = async () => {
          if (cancelledAsyncIdsRef.current.has(taskId)) {
            cancelledAsyncIdsRef.current.delete(taskId);
            setPendingAsyncCount((c) => Math.max(0, c - 1));
            return;
          }
          setAsyncQueueItems((prev) =>
            prev.map((item) => (item.id === taskId ? { ...item, status: 'sending' } : item))
          );
          try {
            await apiFetch<{ ok: boolean; queued_async?: boolean; model?: string }>(
              '/api/admin/gemini-web/chat',
              {
                method: 'POST',
                body: JSON.stringify({
                  prompt: promptToSend,
                  model: effectiveModel,
                  new_chat: chatNewTabSession,
                  stream: false,
                  async_mode: true,
                  attachments: outgoingAttachments,
                }),
              }
            );
            setAsyncQueueItems((prev) =>
              prev.map((item) => (item.id === taskId ? { ...item, status: 'sent' } : item))
            );
            const sameContext =
              activeExtTabKeyRef.current === sentTabKey &&
              activeWebSessionIdRef.current === sentSessionId;
            const noteText = autoPullAsync
              ? `已按队列触发网页发送（异步，${targetLabel}）。网页端生成完成后将自动静默回填回复，也可随时点右上角「同步消息」`
              : `已按队列触发网页发送（异步，${targetLabel}）。网页端正在后台生成，随时可点右上角「同步消息」拉取回复`;
            if (sameContext) {
              appendSystemNote(noteText);
            } else {
              message.info(`异步队列已触发发送（${targetLabel}）`);
            }
            void load(true);
            if (sentTabKey != null) {
              window.setTimeout(() => {
                void handleRefreshWebSessionsForTab(sentTabKey, true, false);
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
              attachments: outgoingAttachments,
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
                      m.id === assistantId
                        ? { ...m, content: m.content + delta, model: finalModel }
                        : m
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
        if (threadId) {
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
        }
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
    },
    [
      draft,
      autoMcpEnabled,
      autoMcpName,
      status?.reachable,
      isExtMode,
      activeThread?.id,
      setThreads,
      setActiveThreadId,
      selectedExtTabKey,
      extTabs,
      chatModel,
      activeExtTab,
      selectedAccountId,
      setWebSessionMessages,
      activeWebSessionTitle,
      setActiveWebSessionTitle,
      updateThreadMessages,
      setDraft,
      attachments,
      onClearAttachments,
      asyncQueueMode,
      autoPullAsync,
      scheduleAutoPullAfterAsync,
      activeWebSessionId,
      chatNewTabSession,
      activeExtTabKeyRef,
      activeWebSessionIdRef,
      appendSystemNote,
      load,
      handleRefreshWebSessionsForTab,
      promptReloadGeminiTab,
      setChatBusy,
      abortRef,
      handleRefreshWebSessions,
      chatThinking,
    ]
  );

  return {
    pendingAsyncCount,
    asyncQueueItems,
    cancelAsyncQueueItem,
    clearAsyncQueueItems,
    handleSendChat,
    handleAbortChat,
  };
}
