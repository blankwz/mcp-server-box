import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { message } from 'antd';
import type { ChatHubChannel } from '../../../utils/chatHubPluginsMeta';
import type { CompareModelRun } from '../../chat/ChatCompareView';
import type { MagpieModelItem } from '../../chat/chatTypes';
import type { PersistedDirectTransportKind } from '../hubTypes';
import { magpieTransport } from '../transports/magpieTransport';
import { geminiSidecarTransport } from '../transports/geminiSidecarTransport';
import type { CreateDirectSessionOptions } from './useDirectSessionStore';
import type { GeminiBridgeRuntime } from './useGeminiBridgeRuntime';

const SIDECAR_COMPARE_PREFIX = 'sidecar::';

export function buildSidecarCompareId(modelId: string): string {
  return `${SIDECAR_COMPARE_PREFIX}${modelId}`;
}

export function parseCompareModelTarget(raw: string): {
  transportKind: 'magpie' | 'gemini-sidecar';
  model: string;
} {
  if (raw.startsWith(SIDECAR_COMPARE_PREFIX)) {
    return { transportKind: 'gemini-sidecar', model: raw.slice(SIDECAR_COMPARE_PREFIX.length) };
  }
  return { transportKind: 'magpie', model: raw };
}

export interface UseDirectCompareParams {
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  magpieEnabled: boolean;
  supportsCompareView: boolean;
  models: MagpieModelItem[];
  workspace: string;
  systemPrompt?: string;
  temperature: number;
  mentionFiles: string[];
  mentionTasks: string[];
  clearMentions: () => void;
  inputText: string;
  setInputText: (val: string) => void;
  setSelectedModel: (model: string) => void;
  onChangeChannel: (ch: ChatHubChannel) => void;
  createSession: (
    kind: PersistedDirectTransportKind,
    opts?: CreateDirectSessionOptions
  ) => string;
  bridge: GeminiBridgeRuntime;
}

export function useDirectCompare({
  aiChatEnabled,
  geminiWebEnabled,
  magpieEnabled,
  supportsCompareView,
  models,
  workspace,
  systemPrompt,
  temperature,
  mentionFiles,
  mentionTasks,
  clearMentions,
  inputText,
  setInputText,
  setSelectedModel,
  onChangeChannel,
  createSession,
  bridge,
}: UseDirectCompareParams) {
  const [compareMode, setCompareMode] = useState(false);
  const [compareModels, setCompareModels] = useState<string[]>([]);
  const [comparePrompt, setComparePrompt] = useState('');
  const [compareRuns, setCompareRuns] = useState<CompareModelRun[]>([]);
  const [compareSending, setCompareSending] = useState(false);
  const compareAbortRefs = useRef<AbortController[]>([]);

  useEffect(() => {
    if (!supportsCompareView && compareMode) {
      setCompareMode(false);
    }
  }, [supportsCompareView, compareMode]);

  useEffect(() => {
    return () => {
      compareAbortRefs.current.forEach((c) => c.abort());
      compareAbortRefs.current = [];
    };
  }, []);

  const compareModelOptions = useMemo(() => {
    const list: MagpieModelItem[] = [];
    if (aiChatEnabled && magpieEnabled) {
      for (const m of models) {
        list.push(m);
      }
    }
    if (geminiWebEnabled && !bridge.isExtMode && bridge.status?.reachable) {
      const sidecarList = bridge.catalog?.models || [];
      if (sidecarList.length === 0) {
        const def = bridge.status.default_model || 'gemini-auto';
        list.push({
          id: buildSidecarCompareId(def),
          display_name: `[Sidecar] ${def}`,
        });
      } else {
        for (const sm of sidecarList) {
          list.push({
            id: buildSidecarCompareId(sm.id),
            display_name: `[Sidecar] ${sm.display_name || sm.id}`,
          });
        }
      }
    }
    return list;
  }, [
    aiChatEnabled,
    magpieEnabled,
    models,
    geminiWebEnabled,
    bridge.isExtMode,
    bridge.status?.reachable,
    bridge.status?.default_model,
    bridge.catalog?.models,
  ]);

  const abortCompare = useCallback(() => {
    compareAbortRefs.current.forEach((c) => c.abort());
    compareAbortRefs.current = [];
    setCompareSending(false);
    setCompareRuns((prev) =>
      prev.map((r) => (r.status === 'streaming' ? { ...r, status: 'done' } : r))
    );
    message.info('已中止多模型对比生成');
  }, []);

  const runCompareMessage = useCallback(
    async (overridePrompt?: string) => {
      const prompt = (overridePrompt ?? inputText).trim();
      if (!prompt || compareSending) return;

      const validIds = new Set(compareModelOptions.map((m) => m.id));
      const validSelected = compareModels.filter((id) => validIds.has(id));
      const targets =
        validSelected.length >= 2
          ? validSelected.slice(0, 4)
          : compareModelOptions.slice(0, 2).map((m) => m.id);
      if (targets.length < 2) {
        message.warning('请至少选择 2 个可用模型进行同屏对比');
        return;
      }
      if (validSelected.length !== compareModels.length || validSelected.length < 2) {
        setCompareModels(targets);
      }
      if (!overridePrompt) setInputText('');

      const filesCopy = [...mentionFiles];
      const tasksCopy = [...mentionTasks];
      clearMentions();
      setComparePrompt(prompt);
      setCompareSending(true);

      const parsedTargets = targets.map(parseCompareModelTarget);
      const startNow = Date.now();
      setCompareRuns(
        parsedTargets.map((t) => ({
          model: t.model,
          transportKind: t.transportKind,
          startedAtMs: startNow,
          status: 'streaming',
          content: '',
          reasoning: '',
        }))
      );

      const controllers = parsedTargets.map(() => new AbortController());
      compareAbortRefs.current = controllers;

      await Promise.all(
        parsedTargets.map(async (target, idx) => {
          const matchRun = (r: CompareModelRun) =>
            r.model === target.model && (r.transportKind || 'magpie') === target.transportKind;
          try {
            if (target.transportKind === 'gemini-sidecar') {
              const res = await geminiSidecarTransport.send({
                sessionId: `cmp_${idx}`,
                transportKind: 'gemini-sidecar',
                prompt,
                model: target.model,
                bridgeOptions: {
                  accountId: bridge.selectedAccountId,
                  thinking: bridge.sidecarThinking,
                },
                signal: controllers[idx].signal,
                onDelta: () => {},
              });
              setCompareRuns((prev) =>
                prev.map((r) =>
                  matchRun(r)
                    ? {
                        ...r,
                        status: 'done',
                        content: res.content,
                        reasoning: res.reasoning || '',
                        usage: res.usage,
                      }
                    : r
                )
              );
              return;
            }

            const finalMsg = await magpieTransport.send({
              sessionId: `cmp_${idx}`,
              transportKind: 'magpie',
              prompt,
              model: target.model,
              workspace,
              mode: 'ask',
              mentions: { files: filesCopy, task_ids: tasksCopy },
              systemPrompt,
              temperature,
              signal: controllers[idx].signal,
              onMeta: (meta) => {
                setCompareRuns((prev) =>
                  prev.map((r) =>
                    matchRun(r)
                      ? {
                          ...r,
                          sessionKey: meta.sessionKey || r.sessionKey,
                          threadId: meta.threadId || r.threadId,
                        }
                      : r
                  )
                );
              },
              onDelta: (patch) => {
                setCompareRuns((prev) =>
                  prev.map((r) =>
                    matchRun(r)
                      ? {
                          ...r,
                          content: patch.contentDelta ? r.content + patch.contentDelta : r.content,
                          reasoning: patch.reasoningDelta
                            ? r.reasoning + patch.reasoningDelta
                            : r.reasoning,
                        }
                      : r
                  )
                );
              },
            });
            setCompareRuns((prev) =>
              prev.map((r) =>
                matchRun(r)
                  ? {
                      ...r,
                      status: 'done',
                      content: finalMsg.content || r.content,
                      reasoning: finalMsg.reasoning || r.reasoning,
                      usage: finalMsg.usage,
                    }
                  : r
              )
            );
          } catch (e: unknown) {
            const isAbort = e instanceof DOMException && e.name === 'AbortError';
            if (!isAbort) {
              setCompareRuns((prev) =>
                prev.map((r) =>
                  matchRun(r)
                    ? {
                        ...r,
                        status: 'error',
                        error: e instanceof Error ? e.message : '请求失败',
                      }
                    : r
                )
              );
            }
          }
        })
      );

      compareAbortRefs.current = [];
      setCompareSending(false);
    },
    [
      inputText,
      compareSending,
      compareModels,
      compareModelOptions,
      setInputText,
      mentionFiles,
      mentionTasks,
      clearMentions,
      bridge.selectedAccountId,
      bridge.sidecarThinking,
      workspace,
      systemPrompt,
      temperature,
    ]
  );

  const handleAdoptCompareRun = useCallback(
    (run: CompareModelRun) => {
      const targetKind: PersistedDirectTransportKind =
        run.transportKind === 'gemini-sidecar' ? 'gemini-sidecar' : 'magpie';
      setCompareMode(false);
      if (targetKind === 'gemini-sidecar') {
        bridge.setSidecarModel(run.model);
        onChangeChannel('gemini-web');
      } else {
        setSelectedModel(run.model);
        onChangeChannel('magpie');
      }
      createSession(targetKind, {
        title: comparePrompt.slice(0, 28) || '对比采纳会话',
        workspace: targetKind === 'magpie' ? workspace : undefined,
        mode: targetKind === 'magpie' ? 'ask' : undefined,
        model: run.model,
        sessionKey: run.sessionKey || '',
        threadId: run.threadId || '',
        messages: [
          {
            id: `u_${Date.now()}`,
            role: 'user',
            content: comparePrompt,
            mode: targetKind === 'magpie' ? 'ask' : undefined,
            createdAt: new Date().toISOString(),
          },
          {
            id: `a_${Date.now() + 1}`,
            role: 'assistant',
            content: run.content,
            reasoning: run.reasoning || undefined,
            mode: targetKind === 'magpie' ? 'ask' : undefined,
            model: run.model,
            createdAt: new Date().toISOString(),
            usage: run.usage,
          },
        ],
      });
      message.success(`已采纳 ${run.model} 的回答并切回单模型对话`);
    },
    [bridge, onChangeChannel, setSelectedModel, createSession, comparePrompt, workspace]
  );

  return {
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
  };
}
