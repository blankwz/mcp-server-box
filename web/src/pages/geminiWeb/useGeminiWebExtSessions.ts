import { useCallback, useEffect, useRef } from 'react';
import type { Dispatch, MutableRefObject, SetStateAction } from 'react';
import { message } from 'antd';
import { apiFetch } from '../../api';
import {
  formatClock,
  makeThread,
  mapDomMessagesToItems,
  MAX_THREADS,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWebUtils';
import type { ExtTabInfo, GeminiWebStatus } from './geminiWebTypes';
import type { WebSidebarSessionItem } from './GeminiWebSidebar';

interface UseGeminiWebExtSessionsParams {
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  extTabs: ExtTabInfo[];
  activeExtTab: ExtTabInfo | null;
  selectedExtTabId: number | null;
  setSelectedExtTabId: (id: number | null) => void;
  chatBusy: boolean;
  setChatBusy: (v: boolean) => void;
  setActionBusy: (v: boolean) => void;
  setExtModelBusy: (v: boolean) => void;
  setExtWebModels: (models: string[]) => void;
  webSessions: WebSidebarSessionItem[];
  webSessionsLoading: boolean;
  setWebSessionsByTab: Dispatch<SetStateAction<Record<number, WebSidebarSessionItem[]>>>;
  setLoadingTabId: Dispatch<SetStateAction<number | null>>;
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
}: UseGeminiWebExtSessionsParams) {
  const lastSyncedTabRef = useRef<number | null>(null);
  const lastObservedTabUrlRef = useRef<string>('');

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
    [
      extTabs,
      activeExtTab,
      setLoadingTabId,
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
    if (lastSyncedTabRef.current !== activeExtTab.tab_id) {
      lastSyncedTabRef.current = activeExtTab.tab_id;
      void handleRefreshWebSessions(true, true);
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
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    sessionReqSeqRef,
    setWebSessionMessages,
  ]);

  const handleSelectWebSessionForTab = useCallback(
    async (tabId: number, sess: WebSidebarSessionItem) => {
      const target = extTabs.find((t) => t.tab_id === tabId) || activeExtTab;
      if (!target) {
        message.warning('请先连接至少 1 个 Chrome 标签页');
        return;
      }
      if (extTabs.length > 1 && selectedExtTabId !== target.tab_id) {
        setSelectedExtTabId(target.tab_id);
        lastSyncedTabRef.current = target.tab_id;
      }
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
          if (
            !promptReloadGeminiTab(errText, () => handleSelectWebSessionForTab(target.tab_id, sess))
          ) {
            message.error(errText);
          }
        }
      } finally {
        if (seq === sessionReqSeqRef.current) {
          setLoadingTabId((prev) => (prev === target.tab_id ? null : prev));
        }
      }
    },
    [
      extTabs,
      activeExtTab,
      selectedExtTabId,
      setSelectedExtTabId,
      abortRef,
      setChatBusy,
      sessionReqSeqRef,
      setLoadingTabId,
      setActiveWebSessionId,
      setActiveWebSessionTitle,
      setWebSessionMessages,
      setWebSessionsByTab,
      load,
      promptReloadGeminiTab,
    ]
  );

  const handleCreateNewThread = useCallback(async () => {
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
  }, [
    isExtMode,
    abortRef,
    setChatBusy,
    sessionReqSeqRef,
    setActiveWebSessionId,
    setActiveWebSessionTitle,
    activeExtTab,
    setWebSessionsByTab,
    setWebSessionMessages,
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
    },
    [activeExtTab, setExtModelBusy, setExtWebModels, appendSystemNote, load, promptReloadGeminiTab]
  );

  const handleExtTabAction = useCallback(
    async (tabId: number, action: 'stop' | 'new-chat') => {
      setActionBusy(true);
      try {
        await apiFetch(`/api/admin/gemini-web/extension/tabs/${tabId}/${action}`, {
          method: 'POST',
        });
        const tip =
          action === 'stop' ? `已中止标签页 #${tabId} 生成` : `已让标签页 #${tabId} 新开对话`;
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
    },
    [
      setActionBusy,
      activeExtTab?.tab_id,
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
    handleRefreshExtModels,
    handleSwitchExtWebModel,
    handleExtTabAction,
  };
}
