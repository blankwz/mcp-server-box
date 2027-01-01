import { useCallback, useEffect, useRef } from 'react';
import type { Dispatch, MutableRefObject, SetStateAction } from 'react';
import { message } from 'antd';
import { apiFetch } from '../../api';
import {
  makeThread,
  mapDomMessagesToItems,
  MAX_THREADS,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWebUtils';
import {
  buildExtTabQuery,
  findExtTabByKey,
  getExtTabKey,
  type ExtTabInfo,
  type GeminiWebStatus,
} from './geminiWebTypes';
import type { WebSidebarSessionItem } from './GeminiWebSidebar';

interface UseGeminiWebExtSessionsParams {
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  extTabs: ExtTabInfo[];
  activeExtTab: ExtTabInfo | null;
  selectedExtTabKey: string | null;
  setSelectedExtTabKey: (key: string | null) => void;
  chatBusy: boolean;
  setChatBusy: (v: boolean) => void;
  setActionBusy: (v: boolean) => void;
  setExtModelBusy: (v: boolean) => void;
  setExtWebModels: (models: string[]) => void;
  webSessions: WebSidebarSessionItem[];
  webSessionsLoading: boolean;
  setWebSessionsByTab: Dispatch<SetStateAction<Record<string, WebSidebarSessionItem[]>>>;
  setLoadingTabKey: Dispatch<SetStateAction<string | null>>;
  activeWebSessionId: string;
  setActiveWebSessionId: (id: string) => void;
  setActiveWebSessionTitle: (title: string) => void;
  setWebSessionMessages: Dispatch<SetStateAction<ChatMessageItem[]>>;
  setThreads: Dispatch<SetStateAction<ChatThread[]>>;
  setActiveThreadId: (id: string) => void;
  appendSystemNote: (text: string) => void;
  promptReloadGeminiTab: (errText: string, retryFn?: () => Promise<void>) => boolean;
  load: (silent?: boolean) => Promise<void>;
  abortRef: MutableRefObject<AbortController | null>;
  sessionReqSeqRef: MutableRefObject<number>;
}

export function useGeminiWebExtSessions({
  isExtMode,
  status,
  extTabs,
  activeExtTab,
  selectedExtTabKey,
  setSelectedExtTabKey,
  chatBusy,
  setChatBusy,
  setActionBusy,
  setExtModelBusy,
  setExtWebModels,
  webSessions,
  webSessionsLoading,
  setWebSessionsByTab,
  setLoadingTabKey,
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
}: UseGeminiWebExtSessionsParams) {
  const lastSyncedTabRef = useRef<string | null>(null);
  const lastObservedTabUrlRef = useRef<string>('');
  const pendingNewChatByTabRef = useRef<
    Map<
      string,
      {
        seq: number;
        originUrl: string;
        startedAt: number;
        status: 'pending' | 'done' | 'failed';
        promise: Promise<boolean>;
      }
    >
  >(new Map());
  const forceNewChatOnNextSendRef = useRef<Set<string>>(new Set());

  const handleRefreshWebSessionsForTab = useCallback(
    async (tabKey: string, silent = false, loadCurrentMessagesIfEmpty = false) => {
      const target = findExtTabByKey(extTabs, tabKey) || activeExtTab;
      if (!target) {
        if (!silent) message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      const targetKey = getExtTabKey(target);
      const q = buildExtTabQuery(target);
      setLoadingTabKey(targetKey);
      try {
        const res = await apiFetch<{
          ok: boolean;
          data?: {
            sessions?: WebSidebarSessionItem[];
            current_cid?: string;
            current_url?: string;
          };
        }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/sessions${q}`);
        const list = res.data?.sessions || [];
        setWebSessionsByTab((prev) => ({ ...prev, [targetKey]: list }));
        const curCid = res.data?.current_cid || '';
        const isTargetActive = activeExtTab != null && getExtTabKey(activeExtTab) === targetKey;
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
            }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/messages${q}`).catch(() => null);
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
            handleRefreshWebSessionsForTab(targetKey, silent, loadCurrentMessagesIfEmpty)
          )
        ) {
          if (!silent) message.error(errText);
        }
      } finally {
        setLoadingTabKey((prev) => (prev === targetKey ? null : prev));
      }
    },
    [
      extTabs,
      activeExtTab,
      setLoadingTabKey,
      setWebSessionsByTab,
      setActiveWebSessionId,
      setActiveWebSessionTitle,
      sessionReqSeqRef,
      setWebSessionMessages,
      promptReloadGeminiTab,
    ]
  );

  const handleRefreshWebSessions = useCallback(
    async (silent = false, loadCurrentMessagesIfEmpty = false) => {
      if (!activeExtTab) {
        if (!silent) message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      await handleRefreshWebSessionsForTab(
        getExtTabKey(activeExtTab),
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
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/messages${buildExtTabQuery(target)}`);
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
  }, [
    activeExtTab,
    setActionBusy,
    sessionReqSeqRef,
    setWebSessionMessages,
    setActiveWebSessionId,
    promptReloadGeminiTab,
  ]);

  useEffect(() => {
    if (!isExtMode || !activeExtTab || !status?.reachable) {
      if (!isExtMode || !status?.reachable) {
        lastSyncedTabRef.current = null;
      }
      return;
    }
    const activeKey = getExtTabKey(activeExtTab);
    if (lastSyncedTabRef.current !== activeKey) {
      lastSyncedTabRef.current = activeKey;
      void handleRefreshWebSessions(true, true);
      void apiFetch<{ ok: boolean; data?: { models?: string[] } }>(
        `/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/models${buildExtTabQuery(activeExtTab)}`
      )
        .then((res) => {
          if (res.data?.models && res.data.models.length > 0) {
            setExtWebModels(res.data.models);
          }
        })
        .catch(() => {});
    }
  }, [isExtMode, activeExtTab, status?.reachable, handleRefreshWebSessions, setExtWebModels]);

  const activeExtTabUrl = activeExtTab?.url || '';
  useEffect(() => {
    if (!isExtMode || !activeExtTab || !status?.reachable) {
      lastObservedTabUrlRef.current = '';
      return;
    }
    if (!activeExtTabUrl || activeExtTabUrl === lastObservedTabUrlRef.current) {
      return;
    }
    const activeKey = getExtTabKey(activeExtTab);
    const pendingNew = pendingNewChatByTabRef.current.get(activeKey);
    if (pendingNew) {
      const withinGuardWindow =
        pendingNew.status === 'pending' ||
        (Date.now() - pendingNew.startedAt < 5000 &&
          activeWebSessionId === '' &&
          pendingNew.originUrl !== '' &&
          activeExtTabUrl === pendingNew.originUrl);
      if (withinGuardWindow) {
        return;
      }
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
    }>(`/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/messages${buildExtTabQuery(activeExtTab)}`)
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
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    sessionReqSeqRef,
    setWebSessionMessages,
  ]);

  const handleSelectWebSessionForTab = useCallback(
    async (tabKey: string, sess: WebSidebarSessionItem) => {
      const target = findExtTabByKey(extTabs, tabKey) || activeExtTab;
      if (!target) {
        message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      const targetKey = getExtTabKey(target);
      const q = buildExtTabQuery(target);
      if (extTabs.length > 1 && selectedExtTabKey !== targetKey) {
        setSelectedExtTabKey(targetKey);
        lastSyncedTabRef.current = targetKey;
      }
      if (abortRef.current) {
        abortRef.current.abort();
        abortRef.current = null;
        setChatBusy(false);
      }
      const seq = ++sessionReqSeqRef.current;
      pendingNewChatByTabRef.current.delete(targetKey);
      forceNewChatOnNextSendRef.current.delete(targetKey);
      setLoadingTabKey(targetKey);
      try {
        const res = await apiFetch<{
          ok: boolean;
          data?: {
            cid?: string;
            url?: string;
            title?: string;
            messages?: Array<{ role?: string; content?: string }>;
          };
        }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/open-session${q}`, {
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
          [targetKey]: (prev[targetKey] || []).map((item) => ({
            ...item,
            active: item.id === nextCid,
          })),
        }));
        void load(true);
      } catch (e: unknown) {
        if (seq === sessionReqSeqRef.current) {
          const errText = e instanceof Error ? e.message : '切换 Chrome 网页会话失败';
          if (
            !promptReloadGeminiTab(errText, () => handleSelectWebSessionForTab(targetKey, sess))
          ) {
            message.error(errText);
          }
        }
      } finally {
        if (seq === sessionReqSeqRef.current) {
          setLoadingTabKey((prev) => (prev === targetKey ? null : prev));
        }
      }
    },
    [
      extTabs,
      activeExtTab,
      selectedExtTabKey,
      setSelectedExtTabKey,
      abortRef,
      setChatBusy,
      sessionReqSeqRef,
      setLoadingTabKey,
      setActiveWebSessionId,
      setActiveWebSessionTitle,
      setWebSessionMessages,
      setWebSessionsByTab,
      load,
      promptReloadGeminiTab,
    ]
  );

  const waitPendingNewChat = useCallback(
    async (tabKey: string | null): Promise<{ forceNewChat: boolean }> => {
      if (!tabKey) return { forceNewChat: false };
      const pending = pendingNewChatByTabRef.current.get(tabKey);
      if (pending && pending.status === 'pending') {
        try {
          await pending.promise;
        } catch {
          // Handled via forceNewChatOnNextSendRef fallback
        }
      }
      const needsFallback = forceNewChatOnNextSendRef.current.has(tabKey);
      if (needsFallback) {
        forceNewChatOnNextSendRef.current.delete(tabKey);
      }
      pendingNewChatByTabRef.current.delete(tabKey);
      return { forceNewChat: needsFallback };
    },
    []
  );

  const handleCreateNewThread = useCallback(async () => {
    if (isExtMode) {
      if (abortRef.current) {
        abortRef.current.abort();
        abortRef.current = null;
        setChatBusy(false);
      }
      const seq = ++sessionReqSeqRef.current;
      // 0ms optimistic local reset: user can start typing immediately without waiting for Chrome DOM
      setActiveWebSessionId('');
      setActiveWebSessionTitle('新会话');
      setWebSessionMessages([]);

      // Focus the composer textarea immediately so typing starts with zero friction
      if (typeof document !== 'undefined') {
        window.requestAnimationFrame(() => {
          const input = document.querySelector<HTMLTextAreaElement>('textarea.ant-input:not([disabled])');
          input?.focus();
        });
      }

      if (!activeExtTab) {
        return;
      }

      const activeKey = getExtTabKey(activeExtTab);
      const originUrl = activeExtTab.url || '';
      lastObservedTabUrlRef.current = originUrl;
      setWebSessionsByTab((prev) => ({
        ...prev,
        [activeKey]: (prev[activeKey] || []).map((item) => ({
          ...item,
          active: false,
        })),
      }));

      // Fast-path: tab is already on a blank homepage with no conversation ID
      const hasRemoteConversation = /\/(?:u\/\d+\/)?app\/([a-zA-Z0-9_-]+)/.test(originUrl);
      if (!hasRemoteConversation && !activeWebSessionId) {
        pendingNewChatByTabRef.current.delete(activeKey);
        forceNewChatOnNextSendRef.current.delete(activeKey);
        return;
      }

      // Fire remote new-chat asynchronously in the background without blocking UI
      const startedAt = Date.now();
      const bgPromise = apiFetch(
        `/api/admin/gemini-web/extension/tabs/${activeExtTab.tab_id}/new-chat${buildExtTabQuery(activeExtTab)}`,
        { method: 'POST' }
      )
        .then(() => {
          const cur = pendingNewChatByTabRef.current.get(activeKey);
          if (cur && cur.seq === seq) {
            cur.status = 'done';
          }
          forceNewChatOnNextSendRef.current.delete(activeKey);
          void load(true);
          return true;
        })
        .catch((e: unknown) => {
          const cur = pendingNewChatByTabRef.current.get(activeKey);
          if (cur && cur.seq === seq) {
            cur.status = 'failed';
          }
          // Mark fallback so the user's first sent prompt automatically carries new_chat=true
          forceNewChatOnNextSendRef.current.add(activeKey);
          if (seq === sessionReqSeqRef.current) {
            const errText = e instanceof Error ? e.message : '同步网页端新对话失败';
            if (!promptReloadGeminiTab(errText, handleCreateNewThread)) {
              message.warning(`后台新建网页会话暂未响应（${errText}），发送首条消息时将自动重试新开`);
            }
          }
          return false;
        });

      pendingNewChatByTabRef.current.set(activeKey, {
        seq,
        originUrl,
        startedAt,
        status: 'pending',
        promise: bgPromise,
      });
      return;
    }
    const fresh = makeThread('sidecar', '新会话');
    setThreads((prev) => [fresh, ...prev].slice(0, MAX_THREADS));
    setActiveThreadId(fresh.id);
  }, [
    isExtMode,
    abortRef,
    setChatBusy,
    sessionReqSeqRef,
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    activeExtTab,
    activeWebSessionId,
    setWebSessionsByTab,
    setWebSessionMessages,
    load,
    promptReloadGeminiTab,
    setThreads,
    setActiveThreadId,
  ]);

  const handleRefreshExtModels = useCallback(async () => {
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
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/models${buildExtTabQuery(target)}`);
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
  }, [activeExtTab, setExtModelBusy, setExtWebModels, promptReloadGeminiTab]);

  const handleSwitchExtWebModel = useCallback(
    async (targetModelName: string) => {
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
        }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/model${buildExtTabQuery(target)}`, {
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
    },
    [activeExtTab, setExtModelBusy, setExtWebModels, appendSystemNote, load, promptReloadGeminiTab]
  );

  const handleExtTabAction = useCallback(
    async (tabKey: string, action: 'stop' | 'new-chat') => {
      const target = findExtTabByKey(extTabs, tabKey) || activeExtTab;
      if (!target) {
        message.warning('未找到目标 Chrome 标签页');
        return;
      }
      const resolvedKey = getExtTabKey(target);
      setActionBusy(true);
      try {
        await apiFetch(
          `/api/admin/gemini-web/extension/tabs/${target.tab_id}/${action}${buildExtTabQuery(target)}`,
          {
            method: 'POST',
          }
        );
        const tip =
          action === 'stop'
            ? `已中止标签页 #${target.tab_id} 生成`
            : `已让标签页 #${target.tab_id} 新开对话`;
        message.success(tip);
        if (action === 'new-chat' && activeExtTab && getExtTabKey(activeExtTab) === resolvedKey) {
          sessionReqSeqRef.current += 1;
          setActiveWebSessionId('');
          setActiveWebSessionTitle('新会话');
          setWebSessionsByTab((prev) => ({
            ...prev,
            [resolvedKey]: (prev[resolvedKey] || []).map((item) => ({ ...item, active: false })),
          }));
          setWebSessionMessages([]);
        }
        appendSystemNote(tip);
        await load(true);
      } catch (e: unknown) {
        const errText = e instanceof Error ? e.message : '执行标签页控制失败';
        if (!promptReloadGeminiTab(errText, () => handleExtTabAction(resolvedKey, action))) {
          message.error(errText);
        }
      } finally {
        setActionBusy(false);
      }
    },
    [
      extTabs,
      activeExtTab,
      setActionBusy,
      sessionReqSeqRef,
      setActiveWebSessionId,
      setActiveWebSessionTitle,
      setWebSessionsByTab,
      setWebSessionMessages,
      appendSystemNote,
      load,
      promptReloadGeminiTab,
    ]
  );

  return {
    handleRefreshWebSessionsForTab,
    handleRefreshWebSessions,
    handlePullWebMessages,
    handleSelectWebSessionForTab,
    handleCreateNewThread,
    waitPendingNewChat,
    handleRefreshExtModels,
    handleSwitchExtWebModel,
    handleExtTabAction,
  };
}
