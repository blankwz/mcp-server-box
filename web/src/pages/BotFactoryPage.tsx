import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Collapse,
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
  const didAutoSelectAccountRef = useRef(false);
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
  const [customKind, setCustomKind] = useState<'workflow' | 'patrol'>('workflow');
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
        message.success(
          isWorkflowTpl
            ? `已开启流程 Bot「${baseTitle}」（所有项目通用）`
            : `已为「${activeRoomLabel}」开启「${baseTitle}」`
        );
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
      message.success(`已添加自定义${isWf ? '流程' : '值守'} Bot「${customName.trim()}」`);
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
          {accounts.length > 1 && (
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
          )}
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
        {accounts.length > 1 && (
          <span className="mb-text-xs mb-muted mb-mono">Esc 返回账号列表</span>
        )}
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
        templates={templates}
        workers={workers}
        roomActivity={syncState?.room_latest_activity || {}}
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
              label: `Bot 开关 (${activeAccountBots.length})`,
              children: (
                <div className="mb-stack-16">
                  <div className={styles.stepHeader}>
                    <div className={styles.iosDesc}>
                      <strong>流程 Bot</strong>（按需发项目名即跑，跨项目通用）与 <strong>值守 Bot</strong>（当前项目 <strong>{activeRoomLabel}</strong> 后台定时巡检）分开管理。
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

                  <div className="mb-stack-8">
                    <div className={styles.iosTitle}>流程 Bot · 提示词流水线（不跑定时，发项目名即执行）</div>
                    <div className={styles.iosGroup}>
                      {workflowTemplates.map((tpl) => {
                        const copy = SIMPLE_TEMPLATE_COPY[tpl.id] || { title: tpl.name, desc: tpl.summary };
                        const existing = primaryTemplateBots.get(tpl.id);
                        const isOn = existing?.status === 'active';
                        return (
                          <div key={tpl.id} className={styles.iosRow}>
                            <div className={styles.iosMain}>
                              <div className={styles.iosTitleLine}>
                                <span className={styles.iosTitle}>{copy.title}</span>
                                <Tag color="blue">流程</Tag>
                                {existing && <Tag className="mb-mono">{existing.id}</Tag>}
                              </div>
                              <div className={styles.iosDesc}>{copy.desc}</div>
                            </div>
                            <div className={styles.iosRight}>
                              {existing && (
                                <Button
                                  size="small"
                                  type="text"
                                  icon={<SettingOutlined />}
                                  onClick={() => setEditingBot({ ...existing })}
                                >
                                  改提示词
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
                    </div>
                  </div>

                  <div className="mb-stack-8">
                    <div className={styles.iosTitle}>值守 Bot · 后台定时巡检（作用域：{activeRoomLabel}）</div>
                    <div className={styles.iosGroup}>
                      {patrolTemplates.map((tpl) => {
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
                    </div>
                  </div>

                  {extraAccountBots.length > 0 && (
                    <div className="mb-stack-8">
                      <div className={styles.iosTitle}>自定义 Bot</div>
                      <div className={styles.iosGroup}>
                        {extraAccountBots.map((bot) => {
                          const isOn = bot.status === 'active';
                          const isWf = bot.bot_kind === 'workflow';
                          return (
                            <div key={bot.id} className={styles.iosRow}>
                              <div className={styles.iosMain}>
                                <div className={styles.iosTitleLine}>
                                  <span className={styles.iosTitle}>{bot.name}</span>
                                  <Tag className="mb-mono">{bot.id}</Tag>
                                  <Tag color={isWf ? 'blue' : undefined}>{isWf ? '流程' : '值守'}</Tag>
                                  {bot.workspace && <Tag>{bot.workspace}</Tag>}
                                </div>
                                <div className={styles.iosDesc}>{bot.prompt}</div>
                              </div>
                              <div className={styles.iosRight}>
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
                  )}
                </div>
              ),
            },
            {
              key: 'schedule',
              label: `定时与激活 (${accountHealth.activeRemoteCount})`,
              children: (
                <div className="mb-stack-16">
                  <Banner tone={accountHealth.status === 'active' ? 'success' : 'info'}>
                    <div>
                      <strong>它是干什么的？</strong> 云端 Gemini 不能被本机直接调用，所以只需要复制下方口令给 Gemini 建好两条自动规则：
                      <strong> ① 发任务时靠邮件秒级醒来接单</strong>；
                      <strong> ② 没人发任务时按设定频率静默巡检兜底</strong>（健康期 0 打扰）。
                    </div>
                  </Banner>

                  <div className={styles.iosGroup}>
                    <div className={styles.iosRow}>
                      <div className={styles.iosMain}>
                        <div className={styles.iosTitleLine}>
                          <span className={styles.iosTitle}>当前激活状态</span>
                          <StatusChip tone={healthTone} dot>
                            {accountHealth.label}
                          </StatusChip>
                          {accountLastHeartbeat && (
                            <span className="mb-text-xs mb-muted">
                              最近心跳 <RelativeTime value={accountLastHeartbeat} />
                            </span>
                          )}
                        </div>
                        <div className={styles.iosDesc}>
                          已开启 {activeAccountBots.length} 个 Bot · 已绑定 {accountHealth.activeRemoteCount} 条远端自动规则
                        </div>
                      </div>
                      <Button
                        type="primary"
                        icon={copiedPrompt ? <CheckOutlined /> : <CopyOutlined />}
                        disabled={activeAccountBots.length === 0}
                        onClick={() => void handleCopyStartPrompt()}
                      >
                        {copiedPrompt ? '已复制激活口令' : '一键复制激活口令'}
                      </Button>
                    </div>
                  </div>

                  <div>
                    <div className={styles.fieldLabel}>
                      后台兜底巡检频率（仅影响「值守 Bot」；「流程 Bot」按需触发不耗定时额度）
                      {isGeminiAccount ? ' · Gemini 最低间隔 1 小时' : ''}
                    </div>
                    <Segmented
                      block
                      value={cadenceKey}
                      onChange={(v) => void handleChangeCadence(v as CadenceKey)}
                      options={availableCadenceOptions.map((c) => ({ label: c.label, value: c.value }))}
                    />
                  </div>

                  <Collapse
                    size="small"
                    items={[
                      {
                        key: 'advanced',
                        label: `高级选项（提示词预览、自检探针、单 Bot 独立定时、已登记规则 ${accountRemoteSchedules.length} 条）`,
                        children: (
                          <div className="mb-stack-12">
                            <div className={styles.actionRow}>
                              <Button size="small" icon={<CopyOutlined />} onClick={() => void handleCopyVerifyProbe()}>
                                复制自检探针
                              </Button>
                              <Button size="small" icon={<CopyOutlined />} onClick={() => void handleCopyPullPrompt()}>
                                核对远端已有定时
                              </Button>
                              <Button size="small" onClick={() => setShowPromptPreview((v) => !v)}>
                                {showPromptPreview ? '收起提示词' : '查看原始提示词'}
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

                            <div>
                              <div className={styles.fieldLabel}>定时拆分粒度</div>
                              <Segmented
                                block
                                size="small"
                                value={scheduleScopeMode}
                                onChange={(v) => setScheduleScopeMode(v as 'account' | 'per_bot')}
                                options={[
                                  { label: '合并 1 个定时（推荐）', value: 'account' },
                                  { label: '单 Bot 独立定时', value: 'per_bot' },
                                ]}
                              />
                            </div>

                            {scheduleScopeMode === 'per_bot' && activeAccountBots.length > 0 && (
                              <div className={styles.iosGroup}>
                                {activeAccountBots.map((bot) => (
                                  <div key={bot.id} className={styles.iosRow}>
                                    <div className={styles.iosMain}>
                                      <div className={styles.iosTitleLine}>
                                        <span className={styles.iosTitle}>{bot.name}</span>
                                        <Tag className="mb-mono">{bot.id}</Tag>
                                      </div>
                                    </div>
                                    <Button
                                      size="small"
                                      icon={copiedBotId === bot.id ? <CheckOutlined /> : <CopyOutlined />}
                                      onClick={() => void handleCopyStartPrompt(bot)}
                                    >
                                      {copiedBotId === bot.id ? '已复制' : '复制单 Bot 口令'}
                                    </Button>
                                  </div>
                                ))}
                              </div>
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
                    ]}
                  />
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
        customKind={customKind}
        customName={customName}
        customWorkspace={customWorkspace}
        customPrompt={customPrompt}
        savingCustom={savingCustom}
        onCloseCustom={() => setCustomOpen(false)}
        onChangeCustomKind={setCustomKind}
        onChangeCustomName={setCustomName}
        onChangeCustomWorkspace={setCustomWorkspace}
        onChangeCustomPrompt={setCustomPrompt}
        onCreateCustomBot={() => void handleCreateCustomBot()}
      />
    </div>
  );
}
