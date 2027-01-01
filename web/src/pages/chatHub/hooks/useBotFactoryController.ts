import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { message } from 'antd';
import { OAuthClientItem, TokenItem, WorkspaceItem, apiFetch } from '../../../api';
import type {
  BotAccountHeartbeat,
  BotSyncState,
  RemoteScheduleItem,
  ScheduleDirectiveSummary,
} from '../../../components/BotControlDiagram';
import { useVisibilityPolling } from '../../../utils/useVisibilityPolling';
import {
  CADENCE_OPTIONS,
  SIMPLE_TEMPLATE_COPY,
  type AIAccountOption,
  type BotBlueprintItem,
  type BotTemplateItem,
  type CadenceKey,
  type CliWorkerItem,
  type PatrolCardItem,
} from '../../bots/botFactoryTypes';

export interface UseBotFactoryControllerParams {
  enabled: boolean;
  pollingActive: boolean;
  initialWs?: string;
}

export interface DryRunHeartbeatResult {
  bytes: number;
  est_tokens: number;
  payload: {
    needs_attention?: boolean;
    attention_reasons?: string[];
    preflight_snapshots?: Array<{
      bot_id: string;
      role: string;
      triggered: boolean;
      summary: string;
    }>;
    agent_instructions?: string;
  };
}

export function useBotFactoryController({
  enabled,
  pollingActive,
  initialWs,
}: UseBotFactoryControllerParams) {
  const [accounts, setAccounts] = useState<AIAccountOption[]>([]);
  const [selectedAccountKey, setSelectedAccountKey] = useState<string | null>(null);
  const didAutoSelectAccountRef = useRef(false);
  const [selectedWs, setSelectedWs] = useState<string>(initialWs || '__global__');
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<'bots' | 'schedule' | 'diagnostics' | 'cards'>(
    'bots'
  );
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [templates, setTemplates] = useState<BotTemplateItem[]>([]);
  const [bots, setBots] = useState<BotBlueprintItem[]>([]);
  const [syncState, setSyncState] = useState<BotSyncState | null>(null);
  const [cards, setCards] = useState<PatrolCardItem[]>([]);
  const [workers, setWorkers] = useState<CliWorkerItem[]>([]);
  const [needsYouCount, setNeedsYouCount] = useState<number>(0);

  const [loading, setLoading] = useState(false);
  const [togglingKey, setTogglingKey] = useState<string | null>(null);
  const [cadenceKey, setCadenceKey] = useState<CadenceKey>('1h');
  const [scheduleScopeMode, setScheduleScopeMode] = useState<'account' | 'per_bot'>('account');
  const [mcpMention, setMcpMention] = useState('@McpHome');
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [copiedBotId, setCopiedBotId] = useState<string | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [showPromptPreview, setShowPromptPreview] = useState(false);
  const [syncingAction, setSyncingAction] = useState<string | null>(null);
  const [dryRunLoading, setDryRunLoading] = useState(false);
  const [dryRunResult, setDryRunResult] = useState<DryRunHeartbeatResult | null>(null);
  const [testingWakeEmail, setTestingWakeEmail] = useState(false);

  // Edit drawer
  const [editingBot, setEditingBot] = useState<BotBlueprintItem | null>(null);
  const [savingEdit, setSavingEdit] = useState(false);

  // Custom bot modal
  const [customOpen, setCustomOpen] = useState(false);
  const [customKind, setCustomKind] = useState<'workflow' | 'patrol'>('workflow');
  const [customName, setCustomName] = useState('');
  const [customWorkspace, setCustomWorkspace] = useState('');
  const [customPrompt, setCustomPrompt] = useState('');
  const [savingCustom, setSavingCustom] = useState(false);

  // Patrol quick card
  const [quickCardTitle, setQuickCardTitle] = useState('');
  const [quickCardWorkspace, setQuickCardWorkspace] = useState('');
  const [addingCard, setAddingCard] = useState(false);

  useEffect(() => {
    if (initialWs) setSelectedWs(initialWs);
  }, [initialWs]);

  const loadNeedsYouBadge = useCallback(async () => {
    if (!enabled) return;
    try {
      const res = await apiFetch<{ items?: unknown[] } | unknown[]>(
        '/api/admin/questions?status=pending&limit=20'
      );
      const list = Array.isArray(res) ? res : Array.isArray(res?.items) ? res.items : [];
      setNeedsYouCount(list.length);
    } catch {
      // ignore transient badge poll error
    }
  }, [enabled]);

  const load = useCallback(
    async (silent = false) => {
      if (!enabled) return;
      if (!silent) setLoading(true);
      try {
        const [oauthRes, tokRes, wsRes, tplRes, botRes, syncRes, cardRes, workerRes] =
          await Promise.all([
            apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients').catch(() => []),
            apiFetch<TokenItem[]>('/api/admin/tokens').catch(() => []),
            apiFetch<WorkspaceItem[]>('/api/admin/workspaces').catch(() => []),
            apiFetch<{ templates: BotTemplateItem[] }>('/api/admin/bots/templates').catch(() => ({
              templates: [],
            })),
            apiFetch<{ items: BotBlueprintItem[] }>('/api/admin/bots').catch(() => ({ items: [] })),
            apiFetch<BotSyncState>('/api/admin/bots/sync-state').catch(() => null),
            apiFetch<{ items: PatrolCardItem[] }>('/api/admin/patrol/cards').catch(() => ({
              items: [],
            })),
            apiFetch<{ items: CliWorkerItem[] }>('/api/admin/workers').catch(() => ({ items: [] })),
          ]);

        const oauthList = Array.isArray(oauthRes) ? oauthRes : [];
        const tokenList = Array.isArray(tokRes) ? tokRes : [];
        const mergedAccounts: AIAccountOption[] = [];
        const oauthNames = new Set(oauthList.map((o) => `oauth:${o.name}`));

        for (const o of oauthList) {
          mergedAccounts.push({
            key: `oauth:${o.client_id}`,
            name: o.name,
            appName: o.app_name || 'AI 授权账号',
            accountNote: o.account || '',
            kind: 'oauth',
          });
        }
        for (const t of tokenList) {
          if (t.revoked || oauthNames.has(t.name)) continue;
          mergedAccounts.push({
            key: `token:${t.id}`,
            name: t.name,
            appName: t.app_name || '直连凭证账号',
            accountNote: t.account || '',
            kind: 'token',
          });
        }

        const loadedBots = botRes.items || [];
        const hasLegacyBots = loadedBots.some((b) => !(b.owner_account || '').trim());
        if (hasLegacyBots) {
          mergedAccounts.push({
            key: '__legacy__',
            name: '通用 Bot（未指定账号）',
            appName: '所有已授权 AI 均可执行',
            accountNote: '',
            kind: 'legacy',
          });
        }

        setAccounts(mergedAccounts);
        if (!didAutoSelectAccountRef.current && mergedAccounts.length > 0) {
          didAutoSelectAccountRef.current = true;
          const primary = mergedAccounts.find((a) => a.kind !== 'legacy') || mergedAccounts[0];
          setSelectedAccountKey((prev) => prev || primary.key);
        }
        setWorkspaces(Array.isArray(wsRes) ? wsRes : []);
        setTemplates(tplRes.templates || []);
        setBots(loadedBots);
        setSyncState(syncRes);
        setCards(cardRes.items || []);
        setWorkers(workerRes.items || []);
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [enabled]
  );

  // Full load when bot section becomes active; lightweight NeedsYou poll when in direct section
  useEffect(() => {
    if (!enabled) return;
    void loadNeedsYouBadge();
    if (pollingActive) {
      void load();
    }
  }, [enabled, pollingActive, load, loadNeedsYouBadge]);

  useVisibilityPolling(
    () => load(true),
    20_000,
    enabled && pollingActive && !editingBot && !customOpen
  );
  useVisibilityPolling(() => loadNeedsYouBadge(), 30_000, enabled && !pollingActive);

  const selectedAccount = useMemo(
    () => accounts.find((a) => a.key === selectedAccountKey) || null,
    [accounts, selectedAccountKey]
  );

  const isGeminiAccount = useMemo(() => {
    if (!selectedAccount) return false;
    const text = `${selectedAccount.name} ${selectedAccount.appName}`.toLowerCase();
    return text.includes('gemini');
  }, [selectedAccount]);

  const availableCadenceOptions = useMemo(
    () => (isGeminiAccount ? CADENCE_OPTIONS.filter((c) => c.mins >= 60) : CADENCE_OPTIONS),
    [isGeminiAccount]
  );

  useEffect(() => {
    if (isGeminiAccount && (cadenceKey === '10m' || cadenceKey === '30m')) {
      setCadenceKey('1h');
    }
  }, [isGeminiAccount, cadenceKey]);

  const botsForAccount = useCallback(
    (accKey?: string) => {
      if (!accKey) return [];
      if (accKey === '__legacy__') {
        return bots.filter((b) => !(b.owner_account || '').trim());
      }
      return bots.filter((b) => (b.owner_account || '').trim() === accKey);
    },
    [bots]
  );

  const currentAccountBots = useMemo(
    () => botsForAccount(selectedAccount?.key),
    [selectedAccount, botsForAccount]
  );

  const activeAccountBots = useMemo(
    () => currentAccountBots.filter((b) => b.status === 'active'),
    [currentAccountBots]
  );

  const activeRoomWs = selectedWs === '__global__' ? '' : selectedWs;
  const activeRoomLabel = selectedWs === '__global__' ? '全局主机值班室' : selectedWs;

  const currentRoomBots = useMemo(
    () => currentAccountBots.filter((b) => (b.workspace || '').trim() === activeRoomWs),
    [currentAccountBots, activeRoomWs]
  );

  const workflowTemplates = useMemo(
    () => templates.filter((t) => t.bot_kind === 'workflow'),
    [templates]
  );

  const patrolTemplates = useMemo(
    () => templates.filter((t) => t.bot_kind !== 'workflow'),
    [templates]
  );

  const primaryTemplateBots = useMemo(() => {
    const map = new Map<string, BotBlueprintItem>();
    for (const tpl of templates) {
      const pool = tpl.bot_kind === 'workflow' ? currentAccountBots : currentRoomBots;
      const found = pool.find((b) => b.role === tpl.role);
      if (found) map.set(tpl.id, found);
    }
    return map;
  }, [currentAccountBots, currentRoomBots, templates]);

  const extraAccountBots = useMemo(() => {
    const matchedIds = new Set(Array.from(primaryTemplateBots.values()).map((b) => b.id));
    return currentAccountBots.filter(
      (b) =>
        !matchedIds.has(b.id) &&
        (b.bot_kind === 'workflow' || (b.workspace || '').trim() === activeRoomWs)
    );
  }, [currentAccountBots, activeRoomWs, primaryTemplateBots]);

  const heartbeatForAccount = useCallback(
    (accKey?: string): BotAccountHeartbeat | null => {
      if (!accKey) return null;
      const list = syncState?.account_heartbeats || [];
      const targetKey = accKey === '__legacy__' ? '__global__' : accKey;
      return list.find((h) => h.owner_account === targetKey) || null;
    },
    [syncState]
  );

  const remoteSchedulesForAccount = useCallback(
    (acc: AIAccountOption | null): RemoteScheduleItem[] => {
      const all = syncState?.remote_schedules || [];
      if (!acc) return [];
      if (acc.key === '__legacy__') {
        return all.filter((rs) => !(rs.owner_account || '').trim());
      }
      return all.filter((rs) => {
        const rsOwner = (rs.owner_account || '').trim();
        if (rsOwner) return rsOwner === acc.key;
        return rs.peer_client === acc.name || rs.name.includes(acc.name);
      });
    },
    [syncState]
  );

  const directivesForAccount = useCallback(
    (acc: AIAccountOption | null): ScheduleDirectiveSummary[] => {
      const all = syncState?.pending_directives || [];
      if (!acc) return [];
      if (acc.key === '__legacy__') {
        return all.filter((d) => !(d.owner_account || '').trim());
      }
      return all.filter((d) => {
        const dOwner = (d.owner_account || '').trim();
        if (dOwner) return dOwner === acc.key;
        return !d.target_schedule || d.target_schedule.includes(acc.name);
      });
    },
    [syncState]
  );

  const isBotCoveredBySchedules = useCallback(
    (botId: string, schedules: RemoteScheduleItem[]): boolean => {
      const upper = botId.toUpperCase();
      return schedules.some((rs) => {
        if (rs.status !== 'active') return false;
        const raw = (rs.bot_ids || '').trim();
        if (!raw) return true;
        return raw
          .split(',')
          .map((s) => s.trim().toUpperCase())
          .includes(upper);
      });
    },
    []
  );

  const computeAccountHealth = useCallback(
    (acc: AIAccountOption) => {
      const hb = heartbeatForAccount(acc.key);
      const schedules = remoteSchedulesForAccount(acc);
      const activeRemoteCount = schedules.filter((rs) => rs.status === 'active').length;
      const hasPausedRemote =
        activeRemoteCount === 0 && schedules.some((rs) => rs.status === 'paused');

      if (hb?.last_verify_status === 'account_mismatch') {
        return {
          status: 'mismatch' as const,
          tone: 'danger' as const,
          label: '检测到串号调用',
          hb,
          schedules,
          activeRemoteCount,
        };
      }
      if (hasPausedRemote) {
        return {
          status: 'paused' as const,
          tone: 'warning' as const,
          label: '远端定时已暂停',
          hb,
          schedules,
          activeRemoteCount,
        };
      }
      if (hb?.last_heartbeat_at) {
        const ageMs = Date.now() - new Date(hb.last_heartbeat_at).getTime();
        const isStale = Number.isFinite(ageMs) && ageMs > 26 * 60 * 60 * 1000;
        if (isStale) {
          return {
            status: 'stale' as const,
            tone: 'warning' as const,
            label: '很久未收到巡检心跳',
            hb,
            schedules,
            activeRemoteCount,
          };
        }
        return {
          status: 'active' as const,
          tone: 'success' as const,
          label: hb.last_verify_status === 'verified' ? '已校验连通' : '远端定时已连通',
          hb,
          schedules,
          activeRemoteCount,
        };
      }
      if (activeRemoteCount > 0) {
        return {
          status: 'registered' as const,
          tone: 'accent' as const,
          label: '定时已登记 · 待首次心跳',
          hb,
          schedules,
          activeRemoteCount,
        };
      }
      return {
        status: 'unbound' as const,
        tone: 'neutral' as const,
        label: '等待远端首次启动',
        hb,
        schedules,
        activeRemoteCount,
      };
    },
    [heartbeatForAccount, remoteSchedulesForAccount]
  );

  const accountRemoteSchedules = useMemo(
    () => remoteSchedulesForAccount(selectedAccount),
    [remoteSchedulesForAccount, selectedAccount]
  );

  const accountPendingDirectives = useMemo(
    () => directivesForAccount(selectedAccount),
    [directivesForAccount, selectedAccount]
  );

  // Auto-sync cadence selector with the selected account's active Bots
  useEffect(() => {
    if (!selectedAccountKey) return;
    const active = botsForAccount(selectedAccountKey).filter((b) => b.status === 'active');
    if (active.length === 0) return;
    const minMins = Math.min(...active.map((b) => Math.max(1, b.cooldown_mins || 60)));
    const nextKey: CadenceKey =
      minMins <= 15
        ? '10m'
        : minMins <= 45
          ? '30m'
          : minMins <= 90
            ? '1h'
            : minMins <= 300
              ? '4h'
              : 'daily';
    setCadenceKey(nextKey);
  }, [selectedAccountKey, botsForAccount]);

  const cadenceInfo = useMemo(
    () => CADENCE_OPTIONS.find((c) => c.value === cadenceKey) || CADENCE_OPTIONS[0],
    [cadenceKey]
  );

  const handleChangeCadence = async (nextKey: CadenceKey) => {
    setCadenceKey(nextKey);
    const info = CADENCE_OPTIONS.find((c) => c.value === nextKey);
    if (!info || activeAccountBots.length === 0) return;
    try {
      await Promise.all(
        activeAccountBots.map((b) =>
          apiFetch('/api/admin/bots', {
            method: 'POST',
            body: JSON.stringify({
              bot_id: b.id,
              cooldown_mins: info.mins,
              cadence_hint: info.label,
            }),
          })
        )
      );
      await load();
    } catch {
      // ignore transient sync error
    }
  };

  const maybeAutoPauseRemoteIfNoneActive = async (remainingActive: number) => {
    if (!selectedAccount || remainingActive > 0) return;
    const hasActiveRemote = accountRemoteSchedules.some((rs) => rs.status === 'active');
    if (!hasActiveRemote) return;
    try {
      const ownerVal = selectedAccount.key === '__legacy__' ? '' : selectedAccount.key;
      const targetName =
        accountRemoteSchedules.find((rs) => rs.status === 'active')?.name ||
        `McpHome·${selectedAccount.name}`;
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action: 'pause_schedule',
          target_schedule: targetName,
          owner_account: ownerVal,
          cron: '',
          trigger_description: '',
          reason: '该账号下所有 Bot 均已关闭，自动通知远端暂停定时',
        }),
      });
      message.info('该账号已无开启的 Bot，已自动通知远端下次巡检时暂停定时');
    } catch {
      // ignore
    }
  };

  const handleToggleTemplate = async (tpl: BotTemplateItem, checked: boolean) => {
    if (!selectedAccount) return;
    setTogglingKey(tpl.id);
    try {
      const existing = (tpl.bot_kind === 'workflow' ? currentAccountBots : currentRoomBots).find(
        (b) => b.role === tpl.role
      );
      const ownerVal = selectedAccount.key === '__legacy__' ? '' : selectedAccount.key;
      const baseTitle = SIMPLE_TEMPLATE_COPY[tpl.id]?.title || tpl.name;
      const isWorkflowTpl = tpl.bot_kind === 'workflow';
      const scopedName = !isWorkflowTpl && activeRoomWs ? `${activeRoomWs} · ${baseTitle}` : baseTitle;
      const scopedWs = isWorkflowTpl ? '' : activeRoomWs;
      if (checked) {
        if (existing) {
          await apiFetch('/api/admin/bots', {
            method: 'POST',
            body: JSON.stringify({
              bot_id: existing.id,
              status: 'active',
              owner_account: ownerVal,
              bot_kind: isWorkflowTpl ? 'workflow' : 'patrol',
            }),
          });
        } else {
          await apiFetch('/api/admin/bots', {
            method: 'POST',
            body: JSON.stringify({
              template_id: tpl.id,
              name: scopedName,
              workspace: scopedWs,
              owner_account: ownerVal,
              bot_kind: isWorkflowTpl ? 'workflow' : 'patrol',
              cooldown_mins: isWorkflowTpl ? 0 : cadenceInfo.mins,
            }),
          });
        }
        message.success(`已开启「${baseTitle}」`);
      } else if (existing) {
        await apiFetch('/api/admin/bots', {
          method: 'POST',
          body: JSON.stringify({ bot_id: existing.id, status: 'paused' }),
        });
        message.success(`已关闭「${existing.name}」`);
        const remainingActive = activeAccountBots.filter((b) => b.id !== existing.id).length;
        await maybeAutoPauseRemoteIfNoneActive(remainingActive);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换失败');
    } finally {
      setTogglingKey(null);
    }
  };

  const handleToggleExistingBot = async (bot: BotBlueprintItem, checked: boolean) => {
    setTogglingKey(bot.id);
    try {
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({ bot_id: bot.id, status: checked ? 'active' : 'paused' }),
      });
      message.success(checked ? `已开启「${bot.name}」` : `已关闭「${bot.name}」`);
      if (!checked) {
        const remainingActive = activeAccountBots.filter((b) => b.id !== bot.id).length;
        await maybeAutoPauseRemoteIfNoneActive(remainingActive);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换失败');
    } finally {
      setTogglingKey(null);
    }
  };

  const handleDeleteBot = async (bot: BotBlueprintItem) => {
    try {
      await apiFetch(`/api/admin/bots/${encodeURIComponent(bot.id)}`, { method: 'DELETE' });
      message.success(`已删除「${bot.name}」`);
      if (editingBot?.id === bot.id) setEditingBot(null);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const handleCreateCustomBot = async () => {
    const targetAccount =
      selectedAccount || accounts.find((a) => a.kind !== 'legacy') || accounts[0] || null;
    if (!customName.trim() || !customPrompt.trim()) {
      message.warning('请填写名称和你想让 AI 定期检查的内容');
      return;
    }
    setSavingCustom(true);
    try {
      const isWf = customKind === 'workflow';
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          name: customName.trim(),
          bot_kind: customKind,
          workspace: isWf ? '' : customWorkspace,
          prompt: customPrompt.trim(),
          notify_condition: isWf
            ? '按需触发，任务完成后汇报结果'
            : '仅在发现异常或需要我确认时通知，正常时静默',
          cooldown_mins: isWf ? 0 : cadenceInfo.mins,
          owner_account:
            targetAccount && targetAccount.key !== '__legacy__' ? targetAccount.key : '',
        }),
      });
      message.success(`已添加自定义 Bot「${customName.trim()}」`);
      setCustomName('');
      setCustomWorkspace('');
      setCustomPrompt('');
      setCustomOpen(false);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '添加失败');
    } finally {
      setSavingCustom(false);
    }
  };

  const handleSaveEdit = async () => {
    if (!editingBot) return;
    setSavingEdit(true);
    try {
      const isWf = editingBot.bot_kind === 'workflow';
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          bot_id: editingBot.id,
          name: editingBot.name,
          bot_kind: isWf ? 'workflow' : 'patrol',
          workspace: isWf ? '__global__' : editingBot.workspace || '__global__',
          cooldown_mins: isWf ? 0 : editingBot.cooldown_mins,
          notify_condition: editingBot.notify_condition,
          prompt: editingBot.prompt,
          memory_notes: editingBot.memory_notes ?? '',
          owner_account: editingBot.owner_account ?? '',
        }),
      });
      message.success(`已保存「${editingBot.name}」设置`);
      setEditingBot(null);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSavingEdit(false);
    }
  };

  const buildStartPrompt = (singleBot?: BotBlueprintItem) => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const isScopedAccount = Boolean(selectedAccount && selectedAccount.key !== '__legacy__');
    const ownerArg = isScopedAccount ? `, owner_account="${selectedAccount!.key}"` : '';
    const targetBots = singleBot ? [singleBot] : activeAccountBots;
    const targetIds = targetBots.map((b) => b.id);
    const botScopeArg = singleBot
      ? `, bot_id="${singleBot.id}"`
      : targetIds.length > 0
        ? `, bot_ids=${JSON.stringify(targetIds)}`
        : '';
    const syncBotIdsArg = targetIds.length > 0 ? `, bot_ids=${JSON.stringify(targetIds)}` : '';
    const scheduleTitle = singleBot
      ? `McpHome·${peerName}·${singleBot.name}(${singleBot.id})`
      : targetIds.length > 0
        ? `McpHome·${peerName}·${targetIds.join('+')}`
        : `McpHome·${peerName}`;
    const botCadenceLabel = singleBot
      ? CADENCE_OPTIONS.find((c) => c.mins === singleBot.cooldown_mins)?.label ||
        singleBot.cadence_hint ||
        cadenceInfo.label
      : cadenceInfo.label;
    const botCadenceCron = singleBot
      ? CADENCE_OPTIONS.find((c) => c.mins === singleBot.cooldown_mins)?.cron || cadenceInfo.cron
      : cadenceInfo.cron;

    return [
      `${mention} 请为我创建（或更新）1 个专属后台条件定时任务「${scheduleTitle}」：`,
      `- 定时频率：${botCadenceLabel}（参考 cron：${botCadenceCron}）`,
      `- 前置条件：调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${botScopeArg})，仅当 needs_attention == true 时执行并通知，否则静默。`,
      `- 完成后登记：bot_schedule_sync(peer_client="${peerName}"${ownerArg}, name="${scheduleTitle}", cadence="${botCadenceCron}", status="active"${syncBotIdsArg}) 与 bot_heartbeat(peer_client="${peerName}"${ownerArg}${botScopeArg}, verify_only=true)。`,
    ].join('\n');
  };

  const handleCopyStartPrompt = async (singleBot?: BotBlueprintItem) => {
    const text = buildStartPrompt(singleBot);
    try {
      await navigator.clipboard.writeText(text);
      if (singleBot) {
        setCopiedBotId(singleBot.id);
        message.success(`已复制「${singleBot.name}」专属定时提示词`);
        window.setTimeout(() => setCopiedBotId((cur) => (cur === singleBot.id ? null : cur)), 2000);
      } else {
        setCopiedPrompt(true);
        message.success('已复制激活口令');
        window.setTimeout(() => setCopiedPrompt(false), 2000);
      }
    } catch {
      setShowPromptPreview(true);
      message.info('已展开提示词，请手动复制');
    }
  };

  const handleCopyVerifyProbe = async () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';
    const text = `${mention} 请检测账号（${peerName}）定时绑定状态：先调用 bot_schedule_sync(peer_client="${peerName}"${ownerArg}, schedules=[...])，再调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}, verify_only=true) 并回报结果。`;
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制自检探针');
    } catch {
      message.error('复制失败');
    }
  };

  const handleCopyPullPrompt = async () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';
    const text = `${mention} 请将当前账号下所有 McpHome 相关定时通过 bot_schedule_sync(peer_client="${peerName}"${ownerArg}, schedules=[...]) 同步回来。`;
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制核对定时提示词');
    } catch {
      message.error('复制失败');
    }
  };

  const handleVerifyNow = async () => {
    setVerifying(true);
    try {
      await load(true);
      message.success('已刷新最新连通与归属校验状态');
    } finally {
      setVerifying(false);
    }
  };

  const handleDryRunHeartbeat = async () => {
    setDryRunLoading(true);
    try {
      const res = await apiFetch<DryRunHeartbeatResult>('/api/admin/bots/dry-run-heartbeat', {
        method: 'POST',
        body: JSON.stringify({
          owner_account: selectedAccount?.key || '',
          peer_client: selectedAccount?.name || 'DryRun',
          verify_only: false,
        }),
      });
      setDryRunResult(res);
      message.success(
        `模拟心跳完成：${res.bytes} 字节（约 ${res.est_tokens} tokens），needs_attention=${String(
          Boolean(res.payload?.needs_attention)
        )}`
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '模拟心跳失败');
    } finally {
      setDryRunLoading(false);
    }
  };

  const handleTestWakeEmail = async () => {
    setTestingWakeEmail(true);
    try {
      const res = await apiFetch<{ sent?: boolean; detail?: string }>(
        '/api/admin/bots/test-wake-email',
        { method: 'POST' }
      );
      if (res.sent) message.success(res.detail || '已发送测试唤醒邮件');
      else message.warning(res.detail || 'SMTP 未配置或未启用');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '发送测试唤醒邮件失败');
    } finally {
      setTestingWakeEmail(false);
    }
  };

  const handleQuickDirective = async (
    action: 'update_schedule' | 'pause_schedule',
    reason: string
  ) => {
    if (!selectedAccount) return;
    setSyncingAction(action);
    try {
      const ownerVal = selectedAccount.key === '__legacy__' ? '' : selectedAccount.key;
      const targetName =
        accountRemoteSchedules.find((rs) => rs.status === 'active')?.name ||
        `McpHome·${selectedAccount.name}`;
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action,
          target_schedule: targetName,
          owner_account: ownerVal,
          cron: action === 'update_schedule' ? cadenceInfo.cron : '',
          trigger_description: action === 'update_schedule' ? cadenceInfo.label : '',
          reason,
        }),
      });
      message.success(
        action === 'pause_schedule'
          ? '已下发暂停指令，远端 AI 下次巡检时自动暂停定时'
          : `已下发改频指令（${cadenceInfo.label}）`
      );
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    } finally {
      setSyncingAction(null);
    }
  };

  const handleAddQuickCard = async () => {
    if (!quickCardTitle.trim()) {
      message.warning('请输入巡检事项');
      return;
    }
    setAddingCard(true);
    try {
      await apiFetch('/api/admin/patrol/cards', {
        method: 'POST',
        body: JSON.stringify({
          workspace: quickCardWorkspace,
          title: quickCardTitle.trim(),
          check_prompt: quickCardTitle.trim(),
          priority: 'normal',
          status: 'active',
        }),
      });
      message.success('已添加附加巡检项');
      setQuickCardTitle('');
      setQuickCardWorkspace('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '添加失败');
    } finally {
      setAddingCard(false);
    }
  };

  const handleToggleCard = async (card: PatrolCardItem, checked: boolean) => {
    try {
      await apiFetch('/api/admin/patrol/cards', {
        method: 'POST',
        body: JSON.stringify({ card_id: card.id, status: checked ? 'active' : 'paused' }),
      });
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换失败');
    }
  };

  const handleDeleteCard = async (id: string) => {
    try {
      await apiFetch(`/api/admin/patrol/cards/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已移除');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  const handleDeleteRemoteSchedule = async (id: string) => {
    try {
      await apiFetch(`/api/admin/bots/remote-schedules/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success('已移除远端定时记录');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  return {
    accounts,
    selectedAccountKey,
    setSelectedAccountKey,
    selectedAccount,
    selectedWs,
    setSelectedWs,
    settingsOpen,
    setSettingsOpen,
    settingsTab,
    setSettingsTab,
    workspaces,
    templates,
    bots,
    syncState,
    cards,
    workers,
    needsYouCount,
    setNeedsYouCount,
    loading,
    load,
    togglingKey,
    cadenceKey,
    availableCadenceOptions,
    cadenceInfo,
    isGeminiAccount,
    scheduleScopeMode,
    setScheduleScopeMode,
    mcpMention,
    setMcpMention,
    copiedPrompt,
    copiedBotId,
    verifying,
    showPromptPreview,
    setShowPromptPreview,
    syncingAction,
    dryRunLoading,
    dryRunResult,
    setDryRunResult,
    testingWakeEmail,
    editingBot,
    setEditingBot,
    savingEdit,
    customOpen,
    setCustomOpen,
    customKind,
    setCustomKind,
    customName,
    setCustomName,
    customWorkspace,
    setCustomWorkspace,
    customPrompt,
    setCustomPrompt,
    savingCustom,
    quickCardTitle,
    setQuickCardTitle,
    quickCardWorkspace,
    setQuickCardWorkspace,
    addingCard,
    currentAccountBots,
    activeAccountBots,
    activeRoomWs,
    activeRoomLabel,
    workflowTemplates,
    patrolTemplates,
    primaryTemplateBots,
    extraAccountBots,
    accountRemoteSchedules,
    accountPendingDirectives,
    computeAccountHealth,
    isBotCoveredBySchedules,
    buildStartPrompt,
    handleChangeCadence,
    handleToggleTemplate,
    handleToggleExistingBot,
    handleDeleteBot,
    handleCreateCustomBot,
    handleSaveEdit,
    handleCopyStartPrompt,
    handleCopyVerifyProbe,
    handleCopyPullPrompt,
    handleVerifyNow,
    handleDryRunHeartbeat,
    handleTestWakeEmail,
    handleQuickDirective,
    handleAddQuickCard,
    handleToggleCard,
    handleDeleteCard,
    handleDeleteRemoteSchedule,
  };
}

export type BotFactoryController = ReturnType<typeof useBotFactoryController>;
