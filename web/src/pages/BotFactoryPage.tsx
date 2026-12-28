import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Drawer,
  Input,
  Popconfirm,
  Segmented,
  Switch,
  Tabs,
  Tag,
  message,
} from 'antd';
import {
  ArrowLeftOutlined,
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  PauseCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RightOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SettingOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { OAuthClientItem, TokenItem, WorkspaceItem, apiFetch } from '../api';
import type {
  BotAccountHeartbeat,
  BotSyncState,
  RemoteScheduleItem,
  ScheduleDirectiveSummary,
} from '../components/BotControlDiagram';
import { Banner, CodeBlock, MetricInline, MetricRow, RelativeTime, StatusChip } from '../components/ui';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { useNavigation } from '../utils/navigation';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import styles from './BotFactoryPage.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';
import { BotEditorDrawerAndModal } from './bots/BotEditorDrawerAndModal';
import { BotPatrolAndWorkersSection } from './bots/BotPatrolAndWorkersSection';
import { BotChatroomWorkspace } from './bots/BotChatroomWorkspace';
import {
  CADENCE_OPTIONS,
  SIMPLE_TEMPLATE_COPY,
  type AIAccountOption,
  type BotBlueprintItem,
  type BotTemplateItem,
  type CadenceKey,
  type CliWorkerItem,
  type PatrolCardItem,
} from './bots/botFactoryTypes';

export function BotFactoryPage() {
  const { navigate } = useNavigation();

  const [accounts, setAccounts] = useState<AIAccountOption[]>([]);
  const [selectedAccountKey, setSelectedAccountKey] = useState<string | null>(null);
  const [selectedWs, setSelectedWs] = useState<string>('__global__');
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<'bots' | 'schedule' | 'diagnostics' | 'cards'>('bots');
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [templates, setTemplates] = useState<BotTemplateItem[]>([]);
  const [bots, setBots] = useState<BotBlueprintItem[]>([]);
  const [syncState, setSyncState] = useState<BotSyncState | null>(null);
  const [cards, setCards] = useState<PatrolCardItem[]>([]);
  const [workers, setWorkers] = useState<CliWorkerItem[]>([]);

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
  const [dryRunResult, setDryRunResult] = useState<{
    bytes: number;
    est_tokens: number;
    payload: {
      needs_attention?: boolean;
      attention_reasons?: string[];
      preflight_snapshots?: Array<{ bot_id: string; role: string; triggered: boolean; summary: string }>;
      agent_instructions?: string;
    };
  } | null>(null);
  const [testingWakeEmail, setTestingWakeEmail] = useState(false);

  // Edit drawer for fine-tuning a bot
  const [editingBot, setEditingBot] = useState<BotBlueprintItem | null>(null);
  const [savingEdit, setSavingEdit] = useState(false);

  // Simple modal to add a custom bot
  const [customOpen, setCustomOpen] = useState(false);
  const [customName, setCustomName] = useState('');
  const [customWorkspace, setCustomWorkspace] = useState('');
  const [customPrompt, setCustomPrompt] = useState('');
  const [savingCustom, setSavingCustom] = useState(false);

  // Quick patrol note inside "More controls"
  const [quickCardTitle, setQuickCardTitle] = useState('');
  const [quickCardWorkspace, setQuickCardWorkspace] = useState('');
  const [addingCard, setAddingCard] = useState(false);

  const load = useCallback(async (silent = false) => {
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
      setWorkspaces(Array.isArray(wsRes) ? wsRes : []);
      setTemplates(tplRes.templates || []);
      setBots(loadedBots);
      setSyncState(syncRes);
      setCards(cardRes.items || []);
      setWorkers(workerRes.items || []);
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useVisibilityPolling(() => load(true), 20_000, !editingBot && !customOpen);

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
    () =>
      isGeminiAccount
        ? CADENCE_OPTIONS.filter((c) => c.mins >= 60)
        : CADENCE_OPTIONS,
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

  const primaryTemplateBots = useMemo(() => {
    const map = new Map<string, BotBlueprintItem>();
    for (const tpl of templates) {
      const found = currentRoomBots.find((b) => b.role === tpl.role);
      if (found) map.set(tpl.id, found);
    }
    return map;
  }, [currentRoomBots, templates]);

  const extraAccountBots = useMemo(() => {
    const matchedIds = new Set(Array.from(primaryTemplateBots.values()).map((b) => b.id));
    return currentRoomBots.filter((b) => !matchedIds.has(b.id));
  }, [currentRoomBots, primaryTemplateBots]);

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
      // ignore transient sync errors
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
      const existing = currentRoomBots.find((b) => b.role === tpl.role);
      const ownerVal = selectedAccount.key === '__legacy__' ? '' : selectedAccount.key;
      const baseTitle = SIMPLE_TEMPLATE_COPY[tpl.id]?.title || tpl.name;
      const scopedName = activeRoomWs ? `${activeRoomWs} · ${baseTitle}` : baseTitle;
      if (checked) {
        if (existing) {
          await apiFetch('/api/admin/bots', {
            method: 'POST',
            body: JSON.stringify({
              bot_id: existing.id,
              status: 'active',
              owner_account: ownerVal,
            }),
          });
        } else {
          await apiFetch('/api/admin/bots', {
            method: 'POST',
            body: JSON.stringify({
              template_id: tpl.id,
              name: scopedName,
              workspace: activeRoomWs,
              owner_account: ownerVal,
              cooldown_mins: cadenceInfo.mins,
            }),
          });
        }
        message.success(`已为「${activeRoomLabel}」开启「${baseTitle}」`);
      } else if (existing) {
        await apiFetch('/api/admin/bots', {
          method: 'POST',
          body: JSON.stringify({
            bot_id: existing.id,
            status: 'paused',
          }),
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
        body: JSON.stringify({
          bot_id: bot.id,
          status: checked ? 'active' : 'paused',
        }),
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
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          name: customName.trim(),
          workspace: customWorkspace,
          prompt: customPrompt.trim(),
          notify_condition: '仅在发现异常或需要我确认时通知，正常时静默',
          cooldown_mins: cadenceInfo.mins,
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
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          bot_id: editingBot.id,
          name: editingBot.name,
          workspace: editingBot.workspace || '__global__',
          cooldown_mins: editingBot.cooldown_mins,
          notify_condition: editingBot.notify_condition,
          prompt: editingBot.prompt,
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
    const botScopeArg =
      singleBot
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

    const activeNames =
      targetBots.length > 0
        ? targetBots.map((b) => `「${b.name}」(${b.id})`).join('、')
        : '当前已开启的 Bot';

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
      `- 定时频率：${botCadenceLabel}（参考 cron：${botCadenceCron}；Gemini 最高支持每小时一次，若平台不支持更短间隔请取 1 小时）`,
      `- 零打扰前置条件（condition）：调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${botScopeArg}) 后，仅当返回的 needs_attention == true（有待处理指令、暂存发布或预检触发异常）时才执行并通知我；若 needs_attention == false 则彻底静默不发消息。`,
      `- 精确绑定范围：仅限本 AI 账号（${peerName}）下的 ${activeNames}，不要跑其他账号或其他 Bot`,
      `- 触发后执行动作：优先直接复用心跳返回的 preflight_snapshots 预检快照（减少重复工具调用）；若有待同步指令先执行并回执；执行完毕后调用 bot_record_run(..., memory_mode="append") 滚动记录状态时间线。`,
      `- 【开启自检两步走】建好定时后，请立即连续执行以下 2 步完成连通校验：`,
      `  1) 调用 bot_schedule_sync(peer_client="${peerName}"${ownerArg}, name="${scheduleTitle}", cadence="${botCadenceCron}", status="active"${syncBotIdsArg}) 登记本账号定时状态；`,
      `  2) 调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${botScopeArg}, verify_only=true) 做一次归属握手自检（若返回 ACCOUNT_MISMATCH 或 VERIFY_EMPTY_WARNING 请立刻明确提醒我）；`,
      `- 完成后只需用 1 句话告诉我「已开启并校验通过（命中 Bot ID）」即可。`,
    ].join('\n');
  };

  const buildVerifyProbePrompt = () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const isScopedAccount = Boolean(selectedAccount && selectedAccount.key !== '__legacy__');
    const ownerArg = isScopedAccount ? `, owner_account="${selectedAccount!.key}"` : '';
    const targetIds = activeAccountBots.map((b) => b.id);
    const botScopeArg = targetIds.length > 0 ? `, bot_ids=${JSON.stringify(targetIds)}` : '';
    return [
      `${mention} 请帮我立刻检测当前 AI 账号（${peerName}）的 Bot 定时是否已成功开启并准确绑定：`,
      `1) 查看你当前账号下所有 McpHome 相关定时任务，调用 bot_schedule_sync(peer_client="${peerName}"${ownerArg}, schedules=[...]) 同步回来；`,
      `2) 调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${botScopeArg}, verify_only=true) 验证账号归属与命中的 Bot ID（不跑耗时巡检）；`,
      `3) 用 1-2 句话告诉我：定时任务是否存在且运行中、归属校验是否通过（如提示 ACCOUNT_MISMATCH 请明确指出）。`,
    ].join('\n');
  };

  const handleCopyStartPrompt = async (singleBot?: BotBlueprintItem) => {
    const text = buildStartPrompt(singleBot);
    try {
      await navigator.clipboard.writeText(text);
      if (singleBot) {
        setCopiedBotId(singleBot.id);
        message.success(`已复制「${singleBot.name}」(${singleBot.id}) 专属定时提示词`);
        window.setTimeout(() => setCopiedBotId((cur) => (cur === singleBot.id ? null : cur)), 2000);
      } else {
        setCopiedPrompt(true);
        message.success('已复制启动提示词（含开启自检握手），去远端 AI 新建会话粘贴发送即可');
        window.setTimeout(() => setCopiedPrompt(false), 2000);
      }
    } catch {
      setShowPromptPreview(true);
      message.info('已展开提示词，请手动复制');
    }
  };

  const handleCopyVerifyProbe = async () => {
    const text = buildVerifyProbePrompt();
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制自检探针，发给远端 AI 几秒内即可回传连通与归属结果');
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
      const res = await apiFetch<{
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
      }>('/api/admin/bots/dry-run-heartbeat', {
        method: 'POST',
        body: JSON.stringify({
          owner_account: selectedAccount?.key || '',
          peer_client: selectedAccount?.name || 'DryRun',
          verify_only: false,
        }),
      });
      setDryRunResult(res);
      message.success(
        `模拟心跳完成：${res.bytes} 字节（约 ${res.est_tokens} tokens），needs_attention=${String(Boolean(res.payload?.needs_attention))}`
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
      if (res.sent) {
        message.success(res.detail || '已发送测试唤醒邮件');
      } else {
        message.warning(res.detail || 'SMTP 未配置或未启用');
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '发送测试唤醒邮件失败');
    } finally {
      setTestingWakeEmail(false);
    }
  };

  const handleCopyPullPrompt = async () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';
    const text = `${mention} 请查看你当前账号下所有与 McpHome 相关的定时任务，调用 bot_schedule_sync(peer_client="${peerName}"${ownerArg}, schedules=[...]) 同步回来，最后用 1 句话告诉我已同步几条即可。`;
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制拉取提示词，发给远端 AI 即可同步状态');
    } catch {
      message.error('复制失败');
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
          ? '已下发本账号专属暂停指令，远端 AI 下次巡检时会自动暂停定时'
          : `已下发本账号专属改频指令（${cadenceInfo.label}），远端 AI 下次巡检时自动生效`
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
      message.warning('请输入你想让 AI 顺便盯一下的事项');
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
      message.success('已移除该条远端定时记录');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  const accountNav = useListKeyboardNav({
    items: accounts,
    enabled: !selectedAccount && !customOpen,
    onOpen: (acc) => setSelectedAccountKey(acc.key),
  });

  const activeBotCount = useMemo(
    () => bots.filter((b) => b.status === 'active').length,
    [bots]
  );

  useEffect(() => {
    if (!selectedAccount || customOpen || settingsOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (document.querySelector('.ant-drawer-open, .ant-modal-root .ant-modal-wrap:not([style*="display: none"])')) {
        return;
      }
      setSelectedAccountKey(null);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [selectedAccount, customOpen, settingsOpen]);

  // ==================== Level 1: Authorized AI Accounts (Default) ====================
  if (!selectedAccount) {
    return (
      <div className={styles.page}>
        <div className={styles.topBar}>
          <div>
            <h3 className={styles.accountTitle}>选择一个已授权的 AI 账号</h3>
            <div className={styles.accountSub}>
              先点击进入对应 AI 账号的专属「聊天室」，即可在同一个页面里下发任务、查看后台自动编码记录，并通过「聊天室设置」管理预设/自定义 Bot 与定时任务。
            </div>
          </div>
          <div className={styles.actionRow}>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
              刷新
            </Button>
          </div>
        </div>

        <div className={wbStyles.telemetryStrip}>
          <MetricRow>
            <MetricInline label="已授权账号" value={accounts.length} />
            <MetricInline label="运行中 Bot" value={`${activeBotCount}/${bots.length}`} />
            <MetricInline label="巡检卡" value={cards.length} />
            <MetricInline label="CLI Worker" value={workers.length} />
          </MetricRow>
          <span className="mb-text-xs mb-muted mb-mono">j / k 选择账号 · Enter 进入</span>
        </div>

        {accounts.length === 0 ? (
          <div className={styles.emptyCard}>
            <RobotOutlined className="mb-accent" />
            <div className={styles.iosTitle}>还没有已授权的 AI 账号</div>
            <div className={styles.iosDesc}>
              先去「AI 授权」连接一个 AI（例如 Gemini 网页版或 Claude），再回来给它开启自动巡检 Bot。
            </div>
            <Button type="primary" onClick={() => navigate('connections')}>
              前往「AI 授权」添加账号
            </Button>
          </div>
        ) : (
          <div className={styles.iosGroup}>
            {accounts.map((acc, idx) => {
              const accBots = botsForAccount(acc.key);
              const activeCount = accBots.filter((b) => b.status === 'active').length;
              const accHealth = computeAccountHealth(acc);
              return (
                <div
                  key={acc.key}
                  className={`${styles.iosRow} ${styles.iosRowClickable} ${idx === accountNav.activeIndex ? 'mb-kbd-active' : ''}`}
                  role="button"
                  tabIndex={0}
                  onClick={() => setSelectedAccountKey(acc.key)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      setSelectedAccountKey(acc.key);
                    }
                  }}
                >
                  <div className={styles.iosRowLeft}>
                    <div
                      className={`${styles.iosIcon} ${activeCount === 0 ? styles.iosIconMuted : ''}`}
                    >
                      <RobotOutlined />
                    </div>
                    <div className={styles.iosMain}>
                      <div className={styles.iosTitleLine}>
                        <span className={styles.iosTitle}>{acc.name}</span>
                        {acc.accountNote && <Tag>{acc.accountNote}</Tag>}
                      </div>
                      <div className={styles.iosDesc}>
                        {acc.appName}
                        {accHealth.hb?.last_heartbeat_at && (
                          <>
                            {' · 最近心跳 '}
                            <RelativeTime value={accHealth.hb.last_heartbeat_at} />
                          </>
                        )}
                      </div>
                    </div>
                  </div>
                  <div className={styles.iosRight}>
                    {accHealth.status === 'mismatch' ? (
                      <StatusChip tone="danger" dot>
                        检测到串号
                      </StatusChip>
                    ) : activeCount > 0 ? (
                      <StatusChip
                        tone={accHealth.status === 'active' ? 'success' : 'warning'}
                        dot
                      >
                        {accHealth.status === 'active'
                          ? `已连通 · ${activeCount} 个 Bot`
                          : `已开 ${activeCount} 个 · 待验证`}
                      </StatusChip>
                    ) : (
                      <span className="mb-text-xs mb-muted">未开启 Bot</span>
                    )}
                    <RightOutlined className="mb-muted" />
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    );
  }

  // ==================== Level 2: Inside Selected AI Account ====================
  const accountHealth = computeAccountHealth(selectedAccount);
  const accountHb = accountHealth.hb;
  const accountLastHeartbeat = accountHb?.last_heartbeat_at || null;
  const healthTone = accountHealth.tone;
  const healthLabel = accountHealth.label;
  const activeBotIds = activeAccountBots.map((b) => b.id);
  const coveredBotCount = activeAccountBots.filter((b) =>
    isBotCoveredBySchedules(b.id, accountRemoteSchedules)
  ).length;
  const allActiveCovered =
    activeAccountBots.length > 0 && coveredBotCount === activeAccountBots.length;

  return (
    <div className={styles.page}>
      {/* Top navigation back to account list */}
      <div className={styles.topBar}>
        <div className={styles.backRow}>
          <Button
            size="small"
            icon={<ArrowLeftOutlined />}
            onClick={() => {
              setSettingsOpen(false);
              setSelectedAccountKey(null);
            }}
          >
            切换 AI 账号
          </Button>
          <div>
            <div className={styles.iosTitleLine}>
              <span className={styles.accountTitle}>{selectedAccount.name} · 聊天室</span>
              <StatusChip tone={healthTone} dot>
                {healthLabel}
              </StatusChip>
            </div>
            <div className={styles.accountSub}>
              {accountLastHeartbeat ? (
                <>
                  最近心跳：<RelativeTime value={accountLastHeartbeat} />
                  {accountHb && accountHb.total_heartbeats > 0
                    ? `（累计 ${accountHb.total_heartbeats} 次）`
                    : ''}
                </>
              ) : (
                '点击右上角「聊天室设置」启用预设 Bot、添加自定义 Bot 或配置定时任务'
              )}
            </div>
          </div>
        </div>
        <div className={styles.actionRow}>
          <Button
            size="small"
            icon={<SafetyCertificateOutlined />}
            loading={verifying}
            onClick={() => void handleVerifyNow()}
          >
            立即检测
          </Button>
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
            刷新
          </Button>
          <Button
            type="primary"
            size="small"
            icon={<SettingOutlined />}
            onClick={() => {
              setSettingsTab('bots');
              setSettingsOpen(true);
            }}
          >
            聊天室设置 ({activeAccountBots.length})
          </Button>
        </div>
      </div>

      <div className={wbStyles.telemetryStrip}>
        <MetricRow>
          <MetricInline
            label="本账号 Bot"
            value={`${activeAccountBots.length}/${currentAccountBots.length}`}
          />
          <MetricInline label="远端定时" value={accountHealth.activeRemoteCount} />
          <MetricInline label="心跳次数" value={accountHb?.total_heartbeats || 0} />
          <MetricInline label="编码记录" value={workers.length} />
        </MetricRow>
        <span className="mb-text-xs mb-muted mb-mono">Esc 返回账号列表</span>
      </div>

      {accountHealth.status === 'mismatch' && (
        <Banner tone="danger">
          {accountHb?.last_verify_note ||
            '检测到其他 AI 账号误用了本账号的启动提示词，后端已自动拦截防串跑。请切回当前 AI 账号重新粘贴发送。'}
        </Banner>
      )}

      <BotChatroomWorkspace
        workspaces={workspaces}
        selectedWs={selectedWs}
        onSelectWs={setSelectedWs}
        bots={currentAccountBots}
        workers={workers}
        selectedAccount={selectedAccount}
        mcpMention={mcpMention}
        onOpenNewBot={(wsName) => {
          setCustomWorkspace(wsName);
          setCustomOpen(true);
        }}
        onEditBot={(bot) => setEditingBot({ ...bot })}
        onOpenSettings={(tab) => {
          setSettingsTab(tab || 'bots');
          setSettingsOpen(true);
        }}
        onRefreshBots={() => void load(true)}
      />

      <Drawer
        title={`聊天室设置 · ${selectedAccount.name} · ${activeRoomLabel}`}
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        width={760}
      >
        <Tabs
          activeKey={settingsTab}
          onChange={(k) => setSettingsTab(k as 'bots' | 'schedule' | 'diagnostics' | 'cards')}
          items={[
            {
              key: 'bots',
              label: `本室子 Bot (${currentRoomBots.filter((b) => b.status === 'active').length})`,
              children: (
                <div className="mb-stack-12">
                  <div className={styles.stepHeader}>
                    <div className={styles.iosDesc}>
                      当前作用域：<strong>{activeRoomLabel}</strong>。每个项目开启的预设 Bot 都是独立子 Bot（独立记忆、独立冷却与独立巡检记录），互不干扰。
                    </div>
                    <Button
                      size="small"
                      type="primary"
                      icon={<PlusOutlined />}
                      onClick={() => {
                        setCustomWorkspace(activeRoomWs);
                        setCustomOpen(true);
                      }}
                    >
                      新建自定义 Bot
                    </Button>
                  </div>

                  <div className={styles.iosGroup}>
                    {templates.map((tpl) => {
                      const copy = SIMPLE_TEMPLATE_COPY[tpl.id] || { title: tpl.name, desc: tpl.summary };
                      const existing = primaryTemplateBots.get(tpl.id);
                      const isOn = existing?.status === 'active';
                      const isTripped = existing?.status === 'tripped';
                      const isCovered = existing ? isBotCoveredBySchedules(existing.id, accountRemoteSchedules) : false;
                      return (
                        <div key={tpl.id} className={styles.iosRow}>
                          <div className={styles.iosMain}>
                            <div className={styles.iosTitleLine}>
                              <span className={styles.iosTitle}>{copy.title}</span>
                              {existing && <Tag className="mb-mono">{existing.id}</Tag>}
                              {existing?.workspace && <Tag>{existing.workspace}</Tag>}
                              {isOn && isCovered && (
                                <StatusChip tone="success" dot>
                                  已绑定定时
                                </StatusChip>
                              )}
                              {isTripped && <StatusChip tone="danger">连续失败已暂停，重新打开可恢复</StatusChip>}
                            </div>
                            <div className={styles.iosDesc}>{copy.desc}</div>
                            {existing && (existing.last_run_at || existing.last_summary) && (
                              <div className={styles.botMetaRow}>
                                {existing.last_run_at && (
                                  <span className="mb-text-xs mb-muted">
                                    最近运行：<RelativeTime value={existing.last_run_at} />
                                  </span>
                                )}
                                {existing.last_summary && (
                                  <span className="mb-text-xs mb-muted">结果：{existing.last_summary}</span>
                                )}
                              </div>
                            )}
                          </div>
                          <div className={styles.iosRight}>
                            {existing && isOn && scheduleScopeMode === 'per_bot' && (
                              <Button
                                size="small"
                                icon={copiedBotId === existing.id ? <CheckOutlined /> : <CopyOutlined />}
                                onClick={() => void handleCopyStartPrompt(existing)}
                              >
                                {copiedBotId === existing.id ? '已复制' : '单独定时'}
                              </Button>
                            )}
                            {existing && (
                              <Button
                                size="small"
                                type="text"
                                icon={<SettingOutlined />}
                                onClick={() => setEditingBot({ ...existing })}
                              >
                                微调
                              </Button>
                            )}
                            <Switch
                              checked={isOn}
                              loading={togglingKey === tpl.id}
                              onChange={(checked) => void handleToggleTemplate(tpl, checked)}
                            />
                          </div>
                        </div>
                      );
                    })}

                    {extraAccountBots.map((bot) => {
                      const isOn = bot.status === 'active';
                      const isCovered = isBotCoveredBySchedules(bot.id, accountRemoteSchedules);
                      return (
                        <div key={bot.id} className={styles.iosRow}>
                          <div className={styles.iosMain}>
                            <div className={styles.iosTitleLine}>
                              <span className={styles.iosTitle}>{bot.name}</span>
                              <Tag className="mb-mono">{bot.id}</Tag>
                              <Tag>自定义</Tag>
                              {bot.workspace && <Tag>{bot.workspace}</Tag>}
                              {isOn && isCovered && (
                                <StatusChip tone="success" dot>
                                  已绑定定时
                                </StatusChip>
                              )}
                            </div>
                            <div className={styles.iosDesc}>{bot.prompt}</div>
                            {(bot.last_run_at || bot.last_summary) && (
                              <div className={styles.botMetaRow}>
                                {bot.last_run_at && (
                                  <span className="mb-text-xs mb-muted">
                                    最近运行：<RelativeTime value={bot.last_run_at} />
                                  </span>
                                )}
                                {bot.last_summary && (
                                  <span className="mb-text-xs mb-muted">结果：{bot.last_summary}</span>
                                )}
                              </div>
                            )}
                          </div>
                          <div className={styles.iosRight}>
                            {isOn && scheduleScopeMode === 'per_bot' && (
                              <Button
                                size="small"
                                icon={copiedBotId === bot.id ? <CheckOutlined /> : <CopyOutlined />}
                                onClick={() => void handleCopyStartPrompt(bot)}
                              >
                                {copiedBotId === bot.id ? '已复制' : '单独定时'}
                              </Button>
                            )}
                            <Button
                              size="small"
                              type="text"
                              icon={<SettingOutlined />}
                              onClick={() => setEditingBot({ ...bot })}
                            >
                              微调
                            </Button>
                            <Switch
                              checked={isOn}
                              loading={togglingKey === bot.id}
                              onChange={(checked) => void handleToggleExistingBot(bot, checked)}
                            />
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              ),
            },
            {
              key: 'schedule',
              label: `定时与激活 (${accountHealth.activeRemoteCount})`,
              children: (
                <div className="mb-stack-16">
                  <div className={styles.verifyGrid}>
                    <div className={styles.verifyStep}>
                      <div className={styles.verifyStepHeader}>
                        <span className={styles.verifyStepTitle}>1. 本地 Bot 开关</span>
                        <StatusChip tone={activeAccountBots.length > 0 ? 'success' : 'neutral'} dot>
                          {activeAccountBots.length > 0 ? `已开 ${activeAccountBots.length} 个` : '未开启'}
                        </StatusChip>
                      </div>
                      <div className={styles.iosDesc}>
                        {activeBotIds.length > 0 ? `锁定 ID：${activeBotIds.join('、')}` : '请先在「Bot 开关」打开至少 1 个 Bot'}
                      </div>
                    </div>

                    <div className={styles.verifyStep}>
                      <div className={styles.verifyStepHeader}>
                        <span className={styles.verifyStepTitle}>2. 远端定时回执</span>
                        <StatusChip
                          tone={
                            allActiveCovered
                              ? 'success'
                              : accountHealth.activeRemoteCount > 0
                                ? 'warning'
                                : 'neutral'
                          }
                          dot
                        >
                          {allActiveCovered
                            ? '已登记并覆盖'
                            : accountHealth.activeRemoteCount > 0
                              ? `已覆盖 ${coveredBotCount}/${activeAccountBots.length}`
                              : '未收到回执'}
                        </StatusChip>
                      </div>
                      <div className={styles.iosDesc}>
                        {accountHealth.activeRemoteCount > 0
                          ? `已绑定 ${accountHealth.activeRemoteCount} 条本账号专属定时`
                          : '发完启动提示词后，AI 会自动回传定时状态'}
                      </div>
                    </div>

                    <div className={styles.verifyStep}>
                      <div className={styles.verifyStepHeader}>
                        <span className={styles.verifyStepTitle}>3. 心跳归属校验</span>
                        <StatusChip tone={healthTone} dot>
                          {accountHealth.status === 'mismatch'
                            ? '串号已拦截'
                            : accountHealth.status === 'active'
                              ? '归属一致'
                              : '等待握手'}
                        </StatusChip>
                      </div>
                      <div className={styles.iosDesc}>
                        {accountHealth.status === 'mismatch'
                          ? `误用账号：${accountHb?.last_caller_account || '未知'}`
                          : accountLastHeartbeat
                            ? `命中：${accountHb?.last_bot_ids || '本账号全部活跃 Bot'}`
                            : '复制「自检探针」发给远端 AI 可立刻验证连通'}
                      </div>
                    </div>
                  </div>

                  {activeAccountBots.length === 0 ? (
                    <Banner tone="info">
                      请先在「Bot 开关」中至少打开 1 个 Bot，再添加远端定时。
                    </Banner>
                  ) : (
                    <>
                      <div>
                        <div className={styles.fieldLabel}>定时拆分粒度（防错乱）</div>
                        <Segmented
                          block
                          value={scheduleScopeMode}
                          onChange={(v) => setScheduleScopeMode(v as 'account' | 'per_bot')}
                          options={[
                            { label: '合并 1 个定时（锁定本账号全部已开 Bot）', value: 'account' },
                            { label: '单 Bot 独立定时（1 对 1 细分）', value: 'per_bot' },
                          ]}
                        />
                      </div>

                      {scheduleScopeMode === 'account' ? (
                        <>
                          <div>
                            <div className={styles.fieldLabel}>
                              希望远端 AI 多久巡检一次？
                              {isGeminiAccount ? '（Gemini 定时原生最低间隔为 1 小时）' : ''}
                            </div>
                            <Segmented
                              block
                              value={cadenceKey}
                              onChange={(v) => void handleChangeCadence(v as CadenceKey)}
                              options={availableCadenceOptions.map((c) => ({ label: c.label, value: c.value }))}
                            />
                          </div>

                          <div className={styles.actionRow}>
                            <Button
                              type="primary"
                              icon={copiedPrompt ? <CheckOutlined /> : <CopyOutlined />}
                              onClick={() => void handleCopyStartPrompt()}
                            >
                              {copiedPrompt ? '已复制启动提示词' : '一键复制启动提示词'}
                            </Button>
                            <Button size="small" icon={<CopyOutlined />} onClick={() => void handleCopyVerifyProbe()}>
                              复制自检探针
                            </Button>
                            <Button size="small" icon={<CopyOutlined />} onClick={() => void handleCopyPullPrompt()}>
                              核对远端已有定时
                            </Button>
                            <Button size="small" onClick={() => setShowPromptPreview((v) => !v)}>
                              {showPromptPreview ? '收起预览' : '查看提示词'}
                            </Button>
                          </div>

                          {showPromptPreview && (
                            <div className="mb-stack-8">
                              <div>
                                <div className={styles.fieldLabel}>远端 AI 中的 MCP 呼出名（默认 @McpHome）</div>
                                <Input
                                  className="mb-w-full"
                                  size="small"
                                  value={mcpMention}
                                  onChange={(e) => setMcpMention(e.target.value)}
                                  placeholder="@McpHome"
                                />
                              </div>
                              <CodeBlock code={buildStartPrompt()} language="text" />
                            </div>
                          )}
                        </>
                      ) : (
                        <div className={styles.iosGroup}>
                          {activeAccountBots.map((bot) => {
                            const covered = isBotCoveredBySchedules(bot.id, accountRemoteSchedules);
                            return (
                              <div key={bot.id} className={styles.iosRow}>
                                <div className={styles.iosMain}>
                                  <div className={styles.iosTitleLine}>
                                    <span className={styles.iosTitle}>{bot.name}</span>
                                    <Tag className="mb-mono">{bot.id}</Tag>
                                    <StatusChip tone={covered ? 'success' : 'neutral'} dot>
                                      {covered ? '已登记定时' : '待启动'}
                                    </StatusChip>
                                  </div>
                                  <div className={styles.iosDesc}>
                                    专属任务名：McpHome·{selectedAccount.name}·{bot.name}({bot.id})
                                  </div>
                                </div>
                                <Button
                                  type="primary"
                                  size="small"
                                  icon={copiedBotId === bot.id ? <CheckOutlined /> : <CopyOutlined />}
                                  onClick={() => void handleCopyStartPrompt(bot)}
                                >
                                  {copiedBotId === bot.id ? '已复制' : '复制本 Bot 提示词'}
                                </Button>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </>
                  )}

                  {accountRemoteSchedules.length > 0 && (
                    <div className="mb-stack-8">
                      <div className={styles.iosTitle}>已登记的远端定时任务</div>
                      <div className={styles.iosGroup}>
                        {accountRemoteSchedules.map((rs) => (
                          <div key={rs.id} className={styles.iosRow}>
                            <div className={styles.iosMain}>
                              <div className={styles.iosTitleLine}>
                                <span className="mb-text-sm">
                                  <strong>{rs.name}</strong>
                                </span>
                                <Tag>{rs.peer_client}</Tag>
                                {rs.cadence && <Tag>{rs.cadence}</Tag>}
                                {rs.bot_ids && <Tag className="mb-mono">{rs.bot_ids}</Tag>}
                                <StatusChip tone={rs.status === 'active' ? 'success' : 'neutral'}>
                                  {rs.status === 'active' ? '运行中' : '已暂停'}
                                </StatusChip>
                              </div>
                            </div>
                            <Popconfirm
                              title="移除这条本地记录？（不会直接删除远端定时）"
                              onConfirm={() => void handleDeleteRemoteSchedule(rs.id)}
                            >
                              <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                            </Popconfirm>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              ),
            },
            {
              key: 'diagnostics',
              label: '状态与诊断',
              children: (
                <div className="mb-stack-16">
                  <div className={styles.actionRow}>
                    <Button
                      size="small"
                      icon={<ReloadOutlined />}
                      loading={verifying}
                      onClick={() => void handleVerifyNow()}
                    >
                      立即归属检测
                    </Button>
                    <Button
                      size="small"
                      loading={dryRunLoading}
                      onClick={() => void handleDryRunHeartbeat()}
                    >
                      模拟心跳体检
                    </Button>
                    <Button
                      size="small"
                      loading={testingWakeEmail}
                      onClick={() => void handleTestWakeEmail()}
                    >
                      测试唤醒邮件
                    </Button>
                  </div>

                  {dryRunResult && (
                    <div className={styles.iosGroup}>
                      <div className={styles.iosRow}>
                        <div className={styles.iosMain}>
                          <div className={styles.iosTitleLine}>
                            <span className={styles.iosTitle}>模拟心跳体检结果</span>
                            <StatusChip tone={dryRunResult.payload?.needs_attention ? 'warning' : 'success'} dot>
                              {dryRunResult.payload?.needs_attention ? '需唤醒 (needs_attention=true)' : '静默健康 (needs_attention=false)'}
                            </StatusChip>
                            <Tag className="mb-mono">
                              {dryRunResult.bytes} B · ~{dryRunResult.est_tokens} tokens
                            </Tag>
                          </div>
                          <div className={styles.iosDesc}>
                            触发原因：
                            {dryRunResult.payload?.attention_reasons?.length
                              ? dryRunResult.payload.attention_reasons.join('、')
                              : '无（条件定时将彻底静默）'}
                          </div>
                          {dryRunResult.payload?.preflight_snapshots &&
                            dryRunResult.payload.preflight_snapshots.length > 0 && (
                              <div className={styles.iosDesc}>
                                本地预检快照：
                                {dryRunResult.payload.preflight_snapshots
                                  .map((s) => `[${s.bot_id}] ${s.summary}`)
                                  .join(' | ')}
                              </div>
                            )}
                        </div>
                        <Button size="small" type="text" onClick={() => setDryRunResult(null)}>
                          收起
                        </Button>
                      </div>
                    </div>
                  )}

                  <div className="mb-stack-8">
                    <div className={styles.iosTitleLine}>
                      <span className={styles.iosTitle}>远端定时快捷控制</span>
                      {accountPendingDirectives.length > 0 && (
                        <StatusChip tone="accent">
                          有 {accountPendingDirectives.length} 条同步指令待执行
                        </StatusChip>
                      )}
                    </div>
                    <div className={styles.simpleGrid}>
                      <div className={styles.quickActionCard}>
                        <div>
                          <div className="mb-text-sm">
                            <strong>同步当前频率（{cadenceInfo.label}）</strong>
                          </div>
                          <div className={styles.iosDesc}>
                            改了巡检间隔后点一下，远端 AI 下次巡检会自动改时间。
                          </div>
                        </div>
                        <Button
                          size="small"
                          icon={<SyncOutlined />}
                          loading={syncingAction === 'update_schedule'}
                          onClick={() =>
                            void handleQuickDirective(
                              'update_schedule',
                              `同步巡检频率为 ${cadenceInfo.label}`
                            )
                          }
                        >
                          通知远端改频率
                        </Button>
                      </div>

                      <div className={styles.quickActionCard}>
                        <div>
                          <div className="mb-text-sm">
                            <strong>暂停远端定时</strong>
                          </div>
                          <div className={styles.iosDesc}>
                            暂时不想让远端 AI 继续定时巡检时点一下，节省额度。
                          </div>
                        </div>
                        <Button
                          size="small"
                          icon={<PauseCircleOutlined />}
                          loading={syncingAction === 'pause_schedule'}
                          onClick={() =>
                            void handleQuickDirective('pause_schedule', '用户主动暂停远端定时巡检')
                          }
                        >
                          下发暂停指令
                        </Button>
                      </div>
                    </div>
                  </div>
                </div>
              ),
            },
            {
              key: 'cards',
              label: `巡检卡 (${cards.length})`,
              children: (
                <BotPatrolAndWorkersSection
                  quickCardTitle={quickCardTitle}
                  onChangeQuickCardTitle={setQuickCardTitle}
                  quickCardWorkspace={quickCardWorkspace}
                  onChangeQuickCardWorkspace={setQuickCardWorkspace}
                  workspaces={workspaces}
                  addingCard={addingCard}
                  onAddQuickCard={() => void handleAddQuickCard()}
                  cards={cards}
                  onToggleCard={(c, checked) => void handleToggleCard(c, checked)}
                  onDeleteCard={(id) => void handleDeleteCard(id)}
                  workers={workers}
                  showWorkers={false}
                />
              ),
            },
          ]}
        />
      </Drawer>

      <BotEditorDrawerAndModal
        editingBot={editingBot}
        savingEdit={savingEdit}
        accounts={accounts}
        workspaces={workspaces}
        cadenceOptions={CADENCE_OPTIONS}
        onCloseEdit={() => setEditingBot(null)}
        onChangeEditingBot={setEditingBot}
        onSaveEdit={() => void handleSaveEdit()}
        onDeleteBot={(bot) => void handleDeleteBot(bot)}
        customOpen={customOpen}
        selectedAccountName={selectedAccount.name}
        customName={customName}
        customWorkspace={customWorkspace}
        customPrompt={customPrompt}
        savingCustom={savingCustom}
        onCloseCustom={() => setCustomOpen(false)}
        onChangeCustomName={setCustomName}
        onChangeCustomWorkspace={setCustomWorkspace}
        onChangeCustomPrompt={setCustomPrompt}
        onCreateCustomBot={() => void handleCreateCustomBot()}
      />
    </div>
  );
}
