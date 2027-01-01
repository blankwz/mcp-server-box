import { useCallback, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
import { WorkspaceItem, apiFetch } from '../../../api';
import { toggleMagpieGateway } from '../../../utils/magpiePlugins';
import type { ChatHubChannel } from '../../../utils/chatHubPluginsMeta';
import type { BotBlueprintItem } from '../../bots/botFactoryTypes';
import type { ProjectTaskSummary, ProjectTasksResp } from '../../workspaces/ProjectTasksTab';
import type { PendingPromptItem } from '../../chat/ChatComposer';
import { loadChatDraft } from '../../chat/lody/composerDrafts';
import {
  ASSISTANT_PRESETS,
  type ChatProvidersResp,
  type CliProviderItem,
  type MagpieModelItem,
  type PendingApproval,
} from '../../chat/chatTypes';
import {
  getTransportCapabilities,
  type DirectTransportKind,
  type PersistedDirectTransportKind,
  type UnifiedDirectSession,
  type UnifiedTurnMessage,
} from '../hubTypes';
import { magpieTransport } from '../transports/magpieTransport';
import { geminiSidecarTransport } from '../transports/geminiSidecarTransport';
import { useDirectCompare } from './useDirectCompare';
import { useDirectSessionStore } from './useDirectSessionStore';
import type { GeminiBridgeRuntime } from './useGeminiBridgeRuntime';

export interface UseDirectChatControllerParams {
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  activeChannel: ChatHubChannel;
  onChangeChannel: (ch: ChatHubChannel) => void;
  bridge: GeminiBridgeRuntime;
}

export function useDirectChatController({
  aiChatEnabled,
  geminiWebEnabled,
  activeChannel,
  onChangeChannel,
  bridge,
}: UseDirectChatControllerParams) {
  const defaultPersistedKind: PersistedDirectTransportKind = aiChatEnabled
    ? 'magpie'
    : 'gemini-sidecar';
  const store = useDirectSessionStore(defaultPersistedKind);

  const [mode, setMode] = useState<'ask' | 'agent'>(
    () => store.activeSession?.mode || 'agent'
  );
  const [presetId, setPresetId] = useState<string>(
    () => store.activeSession?.presetId || 'general'
  );
  const [temperature, setTemperature] = useState<number>(() =>
    typeof store.activeSession?.temperature === 'number' ? store.activeSession.temperature : 0.4
  );

  // Magpie providers & workspace data
  const [magpieEnabled, setMagpieEnabled] = useState<boolean>(true);
  const [magpieLoaded, setMagpieLoaded] = useState<boolean>(false);
  const [magpieOk, setMagpieOk] = useState<boolean>(true);
  const [magpieError, setMagpieError] = useState<string | null>(null);
  const [enablingMagpie, setEnablingMagpie] = useState<boolean>(false);
  const [models, setModels] = useState<MagpieModelItem[]>([]);
  const [cliProviders, setCliProviders] = useState<CliProviderItem[]>([]);
  const [selectedModel, setSelectedModel] = useState<string>(
    () => store.activeSession?.model || ''
  );
  const [refreshingModels, setRefreshingModels] = useState(false);

  const [customInstructions, setCustomInstructions] = useState('');
  const [instModalOpen, setInstModalOpen] = useState(false);
  const [instDraft, setInstDraft] = useState('');
  const [savingInst, setSavingInst] = useState(false);

  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [workspace, setWorkspace] = useState<string>(
    () => store.activeSession?.workspace || ''
  );
  const [bots, setBots] = useState<BotBlueprintItem[]>([]);
  const [selectedBotId, setSelectedBotId] = useState<string>(
    () => store.activeSession?.botId || ''
  );
  const [loadingBots, setLoadingBots] = useState(false);

  const [inputText, setInputText] = useState<string>(() =>
    loadChatDraft(store.activeSessionId)
  );
  // Isolate pending prompts per sessionId so switching sessions never dispatches into the wrong session
  const [pendingQueueBySession, setPendingQueueBySession] = useState<
    Record<string, PendingPromptItem[]>
  >({});
  const pendingQueue = useMemo(
    () => pendingQueueBySession[store.activeSessionId] || [],
    [pendingQueueBySession, store.activeSessionId]
  );
  const setPendingQueue = useCallback(
    (
      updater:
        | PendingPromptItem[]
        | ((prev: PendingPromptItem[]) => PendingPromptItem[])
    ) => {
      const sid = store.activeSessionId;
      setPendingQueueBySession((prevMap) => {
        const cur = prevMap[sid] || [];
        const next = typeof updater === 'function' ? updater(cur) : updater;
        if (next.length === 0) {
          if (!(sid in prevMap)) return prevMap;
          const copy = { ...prevMap };
          delete copy[sid];
          return copy;
        }
        return { ...prevMap, [sid]: next };
      });
    },
    [store.activeSessionId]
  );

  const [mentionFiles, setMentionFiles] = useState<string[]>([]);
  const [mentionTasks, setMentionTasks] = useState<string[]>([]);
  const [fileInput, setFileInput] = useState('');
  const [inlineAtQuery, setInlineAtQuery] = useState<string | null>(null);
  const [wsTasks, setWsTasks] = useState<ProjectTaskSummary[]>([]);
  const [wsFiles, setWsFiles] = useState<{ path: string; size: number }[]>([]);
  const [loadingFiles, setLoadingFiles] = useState(false);

  // Derived active transport kind & capabilities
  const activeTransportKind: DirectTransportKind = useMemo(() => {
    if (activeChannel === 'gemini-web' && geminiWebEnabled) {
      return bridge.isExtMode ? 'gemini-ext' : 'gemini-sidecar';
    }
    if (aiChatEnabled) {
      return 'magpie';
    }
    return bridge.isExtMode ? 'gemini-ext' : 'gemini-sidecar';
  }, [activeChannel, geminiWebEnabled, aiChatEnabled, bridge.isExtMode]);

  const capabilities = useMemo(
    () => getTransportCapabilities(activeTransportKind),
    [activeTransportKind]
  );

  const clearMentions = useCallback(() => {
    setMentionFiles([]);
    setMentionTasks([]);
  }, []);

  const activePreset = useMemo(
    () => ASSISTANT_PRESETS.find((p) => p.id === presetId) || ASSISTANT_PRESETS[0],
    [presetId]
  );

  const compare = useDirectCompare({
    aiChatEnabled,
    geminiWebEnabled,
    magpieEnabled,
    supportsCompareView: capabilities.supportsCompareView,
    models,
    workspace,
    systemPrompt: activePreset.systemPrompt || undefined,
    temperature,
    mentionFiles,
    mentionTasks,
    clearMentions,
    inputText,
    setInputText,
    setSelectedModel,
    onChangeChannel,
    createSession: store.createSession,
    bridge,
  });
  const {
    compareMode,
    setCompareMode,
    compareModels,
    setCompareModels,
    compareModelOptions,
    comparePrompt,
    compareRuns,
    compareSending,
    abortCompare,
    runCompareMessage,
    handleAdoptCompareRun,
  } = compare;

  // Read-only mismatch detection: viewing a historical Sidecar session while server backend_mode is Extension
  const viewingHistoricalSidecarWhileExt = Boolean(
    geminiWebEnabled &&
      bridge.isExtMode &&
      activeTransportKind !== 'gemini-ext' &&
      store.activeSession?.transportKind === 'gemini-sidecar'
  );

  // Persist Magpie session preference changes onto existing active session so switching away/back keeps them
  useEffect(() => {
    if (activeTransportKind !== 'magpie') return;
    if (!store.activeSession || store.activeSession.transportKind !== 'magpie') return;
    const s = store.activeSession;
    const botVal = selectedBotId || undefined;
    if (
      (s.mode || 'agent') === mode &&
      (s.model || '') === selectedModel &&
      (s.workspace || '') === workspace &&
      (s.presetId || 'general') === presetId &&
      (s.temperature ?? 0.4) === temperature &&
      (s.botId || undefined) === botVal
    ) {
      return;
    }
    store.updateSession(s.id, (prev) => ({
      ...prev,
      mode,
      model: selectedModel,
      workspace,
      presetId,
      temperature,
      botId: botVal,
    }));
  }, [
    activeTransportKind,
    store.activeSession,
    store.updateSession,
    mode,
    selectedModel,
    workspace,
    presetId,
    temperature,
    selectedBotId,
  ]);

  const activeBot = useMemo(
    () => bots.find((b) => b.id === selectedBotId) || null,
    [bots, selectedBotId]
  );

  const buildEffectiveSystemPrompt = useCallback(
    (bot: BotBlueprintItem | null): string | undefined => {
      const parts: string[] = [];
      if (activePreset.systemPrompt) parts.push(activePreset.systemPrompt);
      if (bot) {
        const botLines = [
          `你当前作为 MCP Server Box Bot 工厂中的智能体「${bot.name}」执行对话协作。`,
          `- 角色类型：${bot.role || 'custom'}`,
          `- 自治等级：${bot.autonomy_level || 'L1'}`,
          bot.workspace ? `- 默认负责工作区：${bot.workspace}` : '',
          bot.prompt ? `- 核心职责与指令：\n${bot.prompt}` : '',
          bot.memory_notes ? `- 历史记忆笔记：\n${bot.memory_notes}` : '',
          bot.last_summary ? `- 上次运行摘要：\n${bot.last_summary}` : '',
        ].filter(Boolean);
        parts.push(botLines.join('\n'));
      }
      return parts.join('\n\n') || undefined;
    },
    [activePreset.systemPrompt]
  );

  const effectiveSystemPrompt = useMemo(
    () => buildEffectiveSystemPrompt(activeBot),
    [buildEffectiveSystemPrompt, activeBot]
  );

  // Load Magpie providers & bots & workspaces
  const loadProviders = useCallback(async () => {
    if (!aiChatEnabled) return;
    setRefreshingModels(true);
    try {
      const res = await apiFetch<ChatProvidersResp>('/api/admin/chat/providers');
      setMagpieEnabled(res.magpie_enabled);
      setMagpieLoaded(true);
      setMagpieOk(res.magpie_ok);
      setMagpieError(res.magpie_error || null);
      setCliProviders(res.cli_providers || []);
      setCustomInstructions(res.custom_instructions || '');
      if (!res.magpie_enabled) {
        setModels([]);
      } else if (res.models && res.models.length > 0) {
        setModels(res.models);
      }
      setSelectedModel((prev) => {
        if (!res.magpie_enabled) return prev;
        if (prev) return prev;
        if (res.default_model) return res.default_model;
        return res.models?.[0]?.id || '';
      });
    } catch (e: unknown) {
      setMagpieOk(false);
      setMagpieError(e instanceof Error ? e.message : '加载模型列表失败');
    } finally {
      setRefreshingModels(false);
    }
  }, [aiChatEnabled]);

  const handleQuickEnableMagpie = useCallback(async () => {
    setEnablingMagpie(true);
    try {
      await toggleMagpieGateway(true);
      message.success('已统一启用 Magpie 网关并持久化同步至插件中心');
      await loadProviders();
    } catch (e: unknown) {
      message.error(`启用失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setEnablingMagpie(false);
    }
  }, [loadProviders]);

  const loadBots = useCallback(async () => {
    setLoadingBots(true);
    try {
      const res = await apiFetch<{ items: BotBlueprintItem[] }>('/api/admin/bots');
      setBots(res.items || []);
    } catch {
      setBots([]);
    } finally {
      setLoadingBots(false);
    }
  }, []);

  useEffect(() => {
    if (aiChatEnabled) {
      void loadProviders();
      void store.syncServerThreads(false);
    }
    void loadBots();
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => {
        setWorkspaces(list || []);
        if (list && list.length > 0) {
          setWorkspace((prev) => prev || list[0].name);
        }
      })
      .catch(() => {});
  }, [aiChatEnabled, loadProviders, loadBots, store.syncServerThreads]);

  useEffect(() => {
    if (!workspace || !capabilities.supportsWorkspaceMentions) {
      setWsTasks([]);
      setWsFiles([]);
      return;
    }
    apiFetch<ProjectTasksResp>(`/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks`)
      .then((r) => setWsTasks(r.tasks || []))
      .catch(() => setWsTasks([]));
  }, [workspace, capabilities.supportsWorkspaceMentions]);

  const activeFileQuery = inlineAtQuery !== null ? inlineAtQuery : fileInput;
  useEffect(() => {
    if (!workspace || !capabilities.supportsWorkspaceMentions) {
      setWsFiles([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      setLoadingFiles(true);
      try {
        const res = await apiFetch<{ files: { path: string; size: number }[] }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/files?q=${encodeURIComponent(
            activeFileQuery.trim()
          )}&limit=30`
        );
        if (!cancelled) setWsFiles(res.files || []);
      } catch {
        if (!cancelled) setWsFiles([]);
      } finally {
        if (!cancelled) setLoadingFiles(false);
      }
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [workspace, activeFileQuery, capabilities.supportsWorkspaceMentions]);

  // Visible messages for current transport
  const visibleMessages: UnifiedTurnMessage[] = useMemo(() => {
    if (activeTransportKind === 'gemini-ext') {
      return bridge.unifiedExtMessages;
    }
    return store.activeSession?.messages || [];
  }, [activeTransportKind, bridge.unifiedExtMessages, store.activeSession?.messages]);

  const isCurrentSending = useMemo(() => {
    if (compareMode) return compareSending;
    if (activeTransportKind === 'gemini-ext') return bridge.extChatBusy;
    return Boolean(store.streamingBySession[store.activeSessionId]);
  }, [
    compareMode,
    compareSending,
    activeTransportKind,
    bridge.extChatBusy,
    store.streamingBySession,
    store.activeSessionId,
  ]);

  const hasActiveDirectStream = useMemo(
    () =>
      compareSending ||
      bridge.extChatBusy ||
      Object.values(store.streamingBySession).some(Boolean),
    [compareSending, bridge.extChatBusy, store.streamingBySession]
  );

  const currentStreamingToolName = useMemo(() => {
    if (activeTransportKind !== 'magpie') return null;
    return store.streamingToolBySession[store.activeSessionId] || null;
  }, [activeTransportKind, store.streamingToolBySession, store.activeSessionId]);

  // Session actions (NEVER abort other background streams!)
  const startNewSession = useCallback(() => {
    if (activeTransportKind === 'gemini-ext') {
      void bridge.extSessions.handleCreateNewThread();
      setInputText('');
      return;
    }
    const kind: PersistedDirectTransportKind =
      activeTransportKind === 'gemini-sidecar' ? 'gemini-sidecar' : 'magpie';
    setCompareMode(false);
    setMode('agent');
    store.createSession(kind, {
      workspace: kind === 'magpie' ? workspace : undefined,
      mode: kind === 'magpie' ? 'agent' : undefined,
      model: kind === 'magpie' ? selectedModel : bridge.sidecarModel,
      presetId,
      temperature,
    });
    setInputText('');
    setMentionFiles([]);
    setMentionTasks([]);
    setPendingQueue([]);
  }, [
    activeTransportKind,
    bridge.extSessions,
    bridge.sidecarModel,
    setCompareMode,
    store,
    workspace,
    selectedModel,
    presetId,
    temperature,
  ]);

  const selectSession = useCallback(
    (s: UnifiedDirectSession) => {
      store.selectSession(s.id);
      setInputText(loadChatDraft(s.id));
      setMentionFiles([]);
      setMentionTasks([]);
      if (s.transportKind === 'magpie') {
        if (aiChatEnabled && activeChannel !== 'magpie') {
          onChangeChannel('magpie');
        }
        setWorkspace(s.workspace || '');
        setSelectedBotId(s.botId || '');
        if (s.mode) setMode(s.mode);
        if (s.model) setSelectedModel(s.model);
        setPresetId(s.presetId || 'general');
        setTemperature(typeof s.temperature === 'number' ? s.temperature : 0.4);
      } else if (s.transportKind === 'gemini-sidecar') {
        if (geminiWebEnabled && !bridge.isExtMode && activeChannel !== 'gemini-web') {
          onChangeChannel('gemini-web');
        }
        if (s.model) bridge.setSidecarModel(s.model);
        if (s.bridgeMeta?.accountId !== undefined) {
          bridge.setSelectedAccountId(s.bridgeMeta.accountId || '');
        }
        if (s.bridgeMeta?.thinking !== undefined) {
          bridge.setSidecarThinking(s.bridgeMeta.thinking || '');
        }
      }
    },
    [
      store,
      aiChatEnabled,
      geminiWebEnabled,
      activeChannel,
      onChangeChannel,
      bridge,
    ]
  );

  // Send message with strict sessionId-isolated streaming
  const sendMessage = useCallback(
    async (
      overridePrompt?: string,
      overrideMode?: 'ask' | 'agent',
      skipAppendUser?: boolean,
      resetThread?: boolean,
      overrides?: { workspace?: string; systemPrompt?: string; sessionId?: string }
    ) => {
      const prompt = (overridePrompt ?? inputText).trim();
      if (!prompt) return;

      // Chrome Extension path (browser DOM truth)
      if (activeTransportKind === 'gemini-ext') {
        if (!overridePrompt) setInputText('');
        await bridge.sendExtMessage(prompt);
        return;
      }

      if (viewingHistoricalSidecarWhileExt) {
        message.warning('当前正在只读浏览历史 Sidecar 会话，请先切回 Sidecar 后端或新建会话');
        return;
      }

      const targetSessionId = overrides?.sessionId || store.activeSessionId;
      if (store.streamingBySession[targetSessionId]) return;

      // Sidecar sync JSON path
      if (activeTransportKind === 'gemini-sidecar') {
        if (!bridge.status?.reachable) {
          message.warning('请先启动本地 Go 边车并导入至少 1 个账号');
          return;
        }
        const effectiveModel = bridge.sidecarModel.trim() || bridge.status?.default_model || '';
        const targetLabel = bridge.selectedAccountId
          ? `账号 ${bridge.selectedAccountId}`
          : '边车自动轮换';

        if (!skipAppendUser) {
          if (!overridePrompt) setInputText('');
          store.appendMessage(
            targetSessionId,
            {
              id: `u_${Date.now()}`,
              role: 'user',
              content: prompt,
              model: effectiveModel || undefined,
              targetLabel,
              createdAt: new Date().toISOString(),
            },
            'gemini-sidecar',
            {
              model: effectiveModel,
              bridgeMeta: {
                accountId: bridge.selectedAccountId,
                thinking: bridge.sidecarThinking,
              },
            }
          );
        }

        const controller = new AbortController();
        const assistantId = `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
        store.appendMessage(
          targetSessionId,
          {
            id: assistantId,
            role: 'assistant',
            content: '',
            model: effectiveModel || 'gemini-auto',
            createdAt: new Date().toISOString(),
            streaming: true,
          },
          'gemini-sidecar'
        );
        store.registerStream({
          sessionId: targetSessionId,
          controller,
          assistantMsgId: assistantId,
          streamingToolName: null,
        });

        try {
          const finalMsg = await geminiSidecarTransport.send({
            sessionId: targetSessionId,
            transportKind: 'gemini-sidecar',
            prompt,
            model: effectiveModel || undefined,
            bridgeOptions: {
              accountId: bridge.selectedAccountId,
              thinking: bridge.sidecarThinking,
            },
            signal: controller.signal,
            onDelta: () => {},
          });
          store.updateMessage(
            targetSessionId,
            assistantId,
            (prev) => ({
              ...prev,
              content: finalMsg.content,
              reasoning: finalMsg.reasoning,
              model: finalMsg.model || prev.model,
              finishReason: finalMsg.finishReason,
              latencyMs: finalMsg.latencyMs,
              usage: finalMsg.usage,
              streaming: false,
            }),
            true
          );
          void bridge.load(true);
        } catch (e: unknown) {
          const isAbort = e instanceof DOMException && e.name === 'AbortError';
          store.removeMessage(targetSessionId, assistantId);
          if (!isAbort) {
            const errText = e instanceof Error ? e.message : 'Sidecar 调用失败';
            store.appendMessage(
              targetSessionId,
              {
                id: `sys_${Date.now()}`,
                role: 'system',
                content: `调用失败：${errText}`,
                createdAt: new Date().toISOString(),
              },
              'gemini-sidecar'
            );
            message.error(errText);
          }
        } finally {
          store.clearStream(targetSessionId, controller);
        }
        return;
      }

      // Magpie SSE path
      if (!magpieEnabled) {
        message.warning('请先启用 Magpie 网关');
        return;
      }
      if (!selectedModel) {
        message.warning('请先选择一个 Magpie 模型');
        return;
      }

      const activeMode = overrideMode ?? mode;
      if (overrideMode && overrideMode !== mode) setMode(overrideMode);
      const filesCopy = [...mentionFiles];
      const tasksCopy = [...mentionTasks];
      const targetWs = overrides?.workspace ?? workspace;

      const existingSession = store.sessions.find((s) => s.id === targetSessionId);
      const effectiveSessionKey = resetThread ? '' : existingSession?.sessionKey || '';
      const effectiveThreadId = resetThread ? '' : existingSession?.threadId || '';
      if (resetThread && existingSession) {
        store.updateSession(targetSessionId, (s) => ({
          ...s,
          sessionKey: '',
          threadId: '',
        }));
      }

      if (!skipAppendUser) {
        if (!overridePrompt) setInputText('');
        setMentionFiles([]);
        setMentionTasks([]);
        store.appendMessage(
          targetSessionId,
          {
            id: `u_${Date.now()}`,
            role: 'user',
            content: prompt,
            mode: activeMode,
            createdAt: new Date().toISOString(),
            mentions: { files: filesCopy, task_ids: tasksCopy },
          },
          'magpie',
          {
            workspace: targetWs,
            mode: activeMode,
            model: selectedModel,
            botId: selectedBotId || undefined,
            presetId,
            temperature,
            sessionKey: effectiveSessionKey,
            threadId: effectiveThreadId,
          }
        );
      }

      const controller = new AbortController();
      const assistantId = `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
      store.appendMessage(
        targetSessionId,
        {
          id: assistantId,
          role: 'assistant',
          content: '',
          reasoning: '',
          mode: activeMode,
          model: selectedModel,
          createdAt: new Date().toISOString(),
          streaming: true,
          executed_tools: [],
        },
        'magpie'
      );
      store.registerStream({
        sessionId: targetSessionId,
        controller,
        assistantMsgId: assistantId,
        streamingToolName: null,
      });

      try {
        const finalMsg = await magpieTransport.send({
          sessionId: targetSessionId,
          transportKind: 'magpie',
          prompt,
          model: selectedModel,
          workspace: targetWs,
          mode: activeMode,
          systemPrompt: overrides?.systemPrompt ?? effectiveSystemPrompt,
          temperature,
          sessionKey: effectiveSessionKey,
          threadId: effectiveThreadId,
          mentions: { files: filesCopy, task_ids: tasksCopy },
          signal: controller.signal,
          onMeta: (meta) => {
            store.updateSession(targetSessionId, (s) => ({
              ...s,
              sessionKey: meta.sessionKey || s.sessionKey,
              threadId: meta.threadId || s.threadId,
              model: meta.model || s.model,
            }));
          },
          onDelta: (patch) => {
            if (patch.contentDelta) {
              store.setStreamToolName(targetSessionId, null);
            }
            store.updateMessage(targetSessionId, assistantId, (m) => ({
              ...m,
              content: patch.contentDelta ? (m.content || '') + patch.contentDelta : m.content,
              reasoning: patch.reasoningDelta
                ? (m.reasoning || '') + patch.reasoningDelta
                : m.reasoning,
            }));
          },
          onToolEvent: (evt) => {
            if (evt.type === 'start') {
              store.setStreamToolName(targetSessionId, evt.toolName);
            } else {
              store.setStreamToolName(targetSessionId, null);
              if (evt.payload) {
                store.updateMessage(targetSessionId, assistantId, (m) => ({
                  ...m,
                  executed_tools: [...(m.executed_tools || []), evt.payload!],
                }));
              }
            }
          },
        });

        store.updateMessage(
          targetSessionId,
          assistantId,
          (m) => ({
            ...m,
            content: finalMsg.content || m.content || '',
            reasoning: finalMsg.reasoning || m.reasoning || undefined,
            model: finalMsg.model || m.model || selectedModel,
            executed_tools:
              finalMsg.executed_tools && finalMsg.executed_tools.length > 0
                ? finalMsg.executed_tools
                : m.executed_tools || [],
            pending_mode_upgrade: finalMsg.pending_mode_upgrade,
            pending_approval: finalMsg.pending_approval,
            usage: finalMsg.usage,
            streaming: false,
          }),
          true
        );
      } catch (e: unknown) {
        const isAbort = e instanceof DOMException && e.name === 'AbortError';
        store.updateMessage(targetSessionId, assistantId, (m) => ({ ...m, streaming: false }));
        if (!isAbort) {
          message.error(`发送失败：${e instanceof Error ? e.message : '未知错误'}`);
          store.replaceMessages(targetSessionId, (prev) =>
            prev.filter((m) => !(m.id === assistantId && !m.content && !m.reasoning))
          );
        }
      } finally {
        store.clearStream(targetSessionId, controller);
      }
    },
    [
      inputText,
      activeTransportKind,
      bridge,
      viewingHistoricalSidecarWhileExt,
      store,
      magpieEnabled,
      selectedModel,
      mode,
      mentionFiles,
      mentionTasks,
      workspace,
      selectedBotId,
      presetId,
      temperature,
      effectiveSystemPrompt,
    ]
  );

  // Stop current session or compare generation
  const handleStopSending = useCallback(() => {
    if (compareMode) {
      abortCompare();
      return;
    }
    if (activeTransportKind === 'gemini-ext') {
      void bridge.abortExtChat();
      return;
    }
    store.abortSessionStream(store.activeSessionId);
    setPendingQueue([]);
    message.info('已中止当前会话生成');
  }, [compareMode, abortCompare, activeTransportKind, bridge, store, setPendingQueue]);

  // Edit / regenerate / delete / approve
  const handleEditAndResend = useCallback(
    (msgId: string, newContent: string) => {
      if (!capabilities.supportsEditAndRegenerate) return;
      const msgs = store.activeSession?.messages || [];
      const idx = msgs.findIndex((m) => m.id === msgId);
      if (idx === -1) return;
      const target = msgs[idx];
      store.replaceMessages(store.activeSessionId, (prev) => [
        ...prev.slice(0, idx),
        { ...target, content: newContent, createdAt: new Date().toISOString() },
      ]);
      void sendMessage(newContent, target.mode || mode, true, idx === 0);
    },
    [capabilities.supportsEditAndRegenerate, store, mode, sendMessage]
  );

  const handleRegenerateAssistant = useCallback(
    (assistantMsgId: string) => {
      if (!capabilities.supportsEditAndRegenerate) return;
      const msgs = store.activeSession?.messages || [];
      const idx = msgs.findIndex((m) => m.id === assistantMsgId);
      if (idx === -1) return;
      let prevUser: UnifiedTurnMessage | null = null;
      for (let i = idx - 1; i >= 0; i -= 1) {
        if (msgs[i].role === 'user') {
          prevUser = msgs[i];
          break;
        }
      }
      if (!prevUser) {
        message.warning('未找到对应的用户提问');
        return;
      }
      store.removeMessage(store.activeSessionId, assistantMsgId);
      void sendMessage(prevUser.content, prevUser.mode || mode, true);
    },
    [capabilities.supportsEditAndRegenerate, store, mode, sendMessage]
  );

  const handleDeleteMessage = useCallback(
    (msgId: string) => {
      if (!capabilities.supportsEditAndRegenerate) return;
      store.removeMessage(store.activeSessionId, msgId);
    },
    [capabilities.supportsEditAndRegenerate, store]
  );

  const handleApproveTool = useCallback(
    async (msgId: string, approval: PendingApproval, approved: boolean) => {
      const targetSessionId = store.activeSessionId;
      const threadId = store.activeSession?.threadId;
      if (!threadId || store.streamingBySession[targetSessionId]) return;

      const controller = new AbortController();
      store.updateMessage(targetSessionId, msgId, (m) => ({
        ...m,
        pending_approval: undefined,
      }));
      store.registerStream({
        sessionId: targetSessionId,
        controller,
        assistantMsgId: msgId,
        streamingToolName: approval.tool_name,
      });

      try {
        const resMsg = await magpieTransport.resumeApproval!({
          threadId,
          approval,
          approved,
          model: selectedModel,
          workspace,
          signal: controller.signal,
        });
        store.appendMessage(targetSessionId, resMsg, 'magpie');
      } catch (e: unknown) {
        const isAbort = e instanceof DOMException && e.name === 'AbortError';
        if (!isAbort) {
          message.error(`审批执行失败：${e instanceof Error ? e.message : '未知错误'}`);
        }
      } finally {
        store.clearStream(targetSessionId, controller);
      }
    },
    [store, selectedModel, workspace]
  );

  const handleSaveInstructions = useCallback(async () => {
    setSavingInst(true);
    try {
      const res = await apiFetch<{ saved: boolean; custom_instructions: string }>(
        '/api/admin/chat/instructions',
        {
          method: 'PUT',
          body: JSON.stringify({ custom_instructions: instDraft }),
        }
      );
      setCustomInstructions(res.custom_instructions || '');
      setInstModalOpen(false);
      message.success('自定义指令已保存到本机');
    } catch (e: unknown) {
      message.error(`保存失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setSavingInst(false);
    }
  }, [instDraft]);

  // Phase 3: Cross-mode "Sync Try Chat" from Bot Collaboration channel
  const startSyncChatWithBot = useCallback(
    (bot: BotBlueprintItem) => {
      if (aiChatEnabled) {
        onChangeChannel('magpie');
        setCompareMode(false);
        setSelectedBotId(bot.id);
        const nextWs = bot.workspace || workspace;
        if (bot.workspace) setWorkspace(bot.workspace);
        const targetMode: 'ask' | 'agent' =
          bot.autonomy_level === 'L2' || bot.autonomy_level === 'L3' ? 'agent' : 'ask';
        setMode(targetMode);
        store.createSession('magpie', {
          title: `试聊 · ${bot.name}`,
          workspace: nextWs,
          mode: targetMode,
          model: selectedModel,
          botId: bot.id,
          presetId,
          temperature,
        });
        setInputText('');
        message.success(`已新建绑定 Bot「${bot.name}」的同步试聊会话`);
        return;
      }

      // Fallback when ai-chat is disabled and only gemini-web is enabled: prefill context prompt
      if (geminiWebEnabled) {
        onChangeChannel('gemini-web');
        setCompareMode(false);
        const contextLines = [
          `请作为 Bot「${bot.name}」与我进行同步对话协作：`,
          bot.workspace ? `工作区：${bot.workspace}` : '',
          bot.prompt ? `核心职责：\n${bot.prompt}` : '',
          bot.memory_notes ? `历史记忆：\n${bot.memory_notes}` : '',
          '请先确认已理解上述职责，准备就绪后回复我。',
        ]
          .filter(Boolean)
          .join('\n\n');
        setInputText(contextLines);
        message.info(`已将 Bot「${bot.name}」的职责与记忆预填至逆向桥接输入框`);
      }
    },
    [
      aiChatEnabled,
      geminiWebEnabled,
      onChangeChannel,
      workspace,
      store,
      selectedModel,
      presetId,
      temperature,
    ]
  );

  // Auto-dispatch next pending queued prompt for the active session once idle
  useEffect(() => {
    if (!capabilities.supportsPendingPromptQueue) return;
    if (isCurrentSending || pendingQueue.length === 0) return;
    const targetSid = store.activeSessionId;
    const [nextItem, ...rest] = pendingQueue;
    setPendingQueue(rest);
    if (nextItem?.text) {
      if (compareMode) {
        void runCompareMessage(nextItem.text);
      } else {
        void sendMessage(nextItem.text, undefined, false, false, { sessionId: targetSid });
      }
    }
  }, [
    capabilities.supportsPendingPromptQueue,
    isCurrentSending,
    pendingQueue,
    store.activeSessionId,
    setPendingQueue,
    compareMode,
    runCompareMessage,
    sendMessage,
  ]);

  const sessionStats = useMemo(() => {
    let totalTokens = 0;
    let totalCost = 0;
    const hitRates: number[] = [];
    for (const m of visibleMessages) {
      if (m.usage?.all_tokens) totalTokens += m.usage.all_tokens;
      if (m.usage?.cost_usd) totalCost += m.usage.cost_usd;
      if (m.usage?.hit_rate !== null && m.usage?.hit_rate !== undefined) {
        hitRates.push(m.usage.hit_rate);
      }
    }
    const avgHitRate =
      hitRates.length > 0 ? hitRates.reduce((a, b) => a + b, 0) / hitRates.length : null;
    return { totalTokens, totalCost, avgHitRate };
  }, [visibleMessages]);

  const toolCallCounts = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const m of visibleMessages) {
      for (const et of m.executed_tools || []) {
        const baseName = et.tool_name.split(' ')[0];
        counts[baseName] = (counts[baseName] || 0) + 1;
      }
    }
    return counts;
  }, [visibleMessages]);

  const currentWorkspaceObj = useMemo(
    () => workspaces.find((w) => w.name === workspace),
    [workspaces, workspace]
  );

  const toggleWorkspaceFile = useCallback((relPath: string) => {
    setMentionFiles((prev) =>
      prev.includes(relPath) ? prev.filter((x) => x !== relPath) : [...prev, relPath]
    );
  }, []);

  const toggleWorkspaceTask = useCallback((taskId: string) => {
    setMentionTasks((prev) =>
      prev.includes(taskId) ? prev.filter((x) => x !== taskId) : [...prev, taskId]
    );
  }, []);

  const handleWorkspaceChange = useCallback((nextWs: string) => {
    setWorkspace(nextWs);
    setMentionFiles([]);
    setMentionTasks([]);
  }, []);

  const handleBotChange = useCallback(
    (nextBotId: string) => {
      setSelectedBotId(nextBotId);
      if (!nextBotId) {
        message.info('已退出 Bot 角色，切回普通助手');
        return;
      }
      const found = bots.find((b) => b.id === nextBotId);
      if (!found) return;
      if (found.workspace && found.workspace !== workspace) {
        setWorkspace(found.workspace);
        setMentionFiles([]);
        setMentionTasks([]);
      }
      if ((found.autonomy_level === 'L2' || found.autonomy_level === 'L3') && mode !== 'agent') {
        setMode('agent');
      }
      message.success(`已启用 Bot「${found.name}」`);
    },
    [bots, workspace, mode]
  );

  const handleRunBotPrompt = useCallback(
    (bot: BotBlueprintItem) => {
      if (!magpieEnabled) {
        message.warning('请先启用 Magpie 网关');
        return;
      }
      if (!bot.prompt?.trim()) {
        message.warning(`Bot「${bot.name}」未配置默认任务指令`);
        return;
      }
      const targetWs = bot.workspace || workspace;
      setSelectedBotId(bot.id);
      if (bot.workspace && bot.workspace !== workspace) {
        setWorkspace(bot.workspace);
        setMentionFiles([]);
        setMentionTasks([]);
      }
      const targetMode: 'ask' | 'agent' =
        bot.autonomy_level === 'L2' || bot.autonomy_level === 'L3' ? 'agent' : mode;
      void sendMessage(bot.prompt.trim(), targetMode, false, false, {
        workspace: targetWs,
        systemPrompt: buildEffectiveSystemPrompt(bot),
      });
    },
    [magpieEnabled, workspace, mode, sendMessage, buildEffectiveSystemPrompt]
  );

  return {
    store,
    activeTransportKind,
    capabilities,
    viewingHistoricalSidecarWhileExt,
    mode,
    setMode,
    compareMode,
    setCompareMode,
    compareModels,
    setCompareModels,
    compareModelOptions,
    comparePrompt,
    compareRuns,
    presetId,
    setPresetId,
    activePreset,
    temperature,
    setTemperature,
    magpieEnabled,
    magpieLoaded,
    magpieOk,
    magpieError,
    enablingMagpie,
    handleQuickEnableMagpie,
    models,
    cliProviders,
    selectedModel,
    setSelectedModel,
    refreshingModels,
    loadProviders,
    customInstructions,
    instModalOpen,
    setInstModalOpen,
    instDraft,
    setInstDraft,
    savingInst,
    handleSaveInstructions,
    workspaces,
    workspace,
    currentWorkspaceObj,
    handleWorkspaceChange,
    bots,
    selectedBotId,
    loadingBots,
    loadBots,
    handleBotChange,
    handleRunBotPrompt,
    inputText,
    setInputText,
    pendingQueue,
    setPendingQueue,
    mentionFiles,
    mentionTasks,
    setMentionFiles,
    setMentionTasks,
    toggleWorkspaceFile,
    toggleWorkspaceTask,
    fileInput,
    setFileInput,
    setInlineAtQuery,
    wsTasks,
    wsFiles,
    loadingFiles,
    visibleMessages,
    isCurrentSending,
    hasActiveDirectStream,
    currentStreamingToolName,
    sessionStats,
    toolCallCounts,
    startNewSession,
    selectSession,
    sendMessage,
    handleStopSending,
    runCompareMessage,
    handleAdoptCompareRun,
    handleEditAndResend,
    handleRegenerateAssistant,
    handleDeleteMessage,
    handleApproveTool,
    startSyncChatWithBot,
  };
}

export type DirectChatController = ReturnType<typeof useDirectChatController>;
