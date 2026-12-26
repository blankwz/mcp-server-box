import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Collapse,
  Drawer,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Switch,
  Tag,
  message,
} from 'antd';
import {
  ArrowLeftOutlined,
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  ExportOutlined,
  PauseCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RightOutlined,
  RobotOutlined,
  SettingOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { OAuthClientItem, TokenItem, WorkspaceItem, apiFetch } from '../api';
import type { BotSyncState } from '../components/BotControlDiagram';
import { Banner, CodeBlock, MetricInline, MetricRow, RelativeTime, StatusChip } from '../components/ui';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { useNavigation } from '../utils/navigation';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import styles from './BotFactoryPage.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';

interface BotTemplateItem {
  id: string;
  name: string;
  role: string;
  summary: string;
  autonomy_level: string;
  tool_profile: string;
  cadence_hint: string;
  cooldown_mins: number;
  max_failures: number;
  notify_condition: string;
}

interface BotBlueprintItem {
  id: string;
  name: string;
  role: string;
  workspace: string;
  tool_profile: string;
  autonomy_level: string;
  prompt: string;
  notify_condition: string;
  cadence_hint: string;
  cooldown_mins: number;
  memory_notes: string;
  consecutive_failures: number;
  max_failures: number;
  status: string;
  owner_account?: string;
  last_run_at?: string | null;
  last_outcome?: string | null;
  last_summary?: string | null;
}

interface PatrolCardItem {
  id: string;
  workspace: string;
  title: string;
  check_prompt: string;
  status: string;
  last_checked_at?: string | null;
  last_result?: string | null;
}

interface CliWorkerItem {
  id: string;
  workspace: string;
  engine: string;
  prompt: string;
  branch: string;
  status: string;
  preview_url: string;
  created_at: string;
}

interface AIAccountOption {
  key: string;
  name: string;
  appName: string;
  accountNote: string;
  kind: 'oauth' | 'token' | 'legacy';
}

const CADENCE_OPTIONS = [
  { label: '每 10 分钟', value: '10m', cron: '*/10 * * * *', mins: 10 },
  { label: '每 30 分钟', value: '30m', cron: '*/30 * * * *', mins: 30 },
  { label: '每 1 小时', value: '1h', cron: '0 * * * *', mins: 60 },
  { label: '每 4 小时', value: '4h', cron: '0 */4 * * *', mins: 240 },
  { label: '每天一次', value: 'daily', cron: '0 9 * * *', mins: 1440 },
] as const;

type CadenceKey = (typeof CADENCE_OPTIONS)[number]['value'];

const SIMPLE_TEMPLATE_COPY: Record<string, { title: string; desc: string }> = {
  'sre-watchdog': {
    title: '运维哨兵',
    desc: '自动盯住电脑负载、磁盘空间、端口与报错日志，正常静默，出异常才提醒你。',
  },
  'pm-guardian': {
    title: '项目管家',
    desc: '每天巡检项目进度与任务看板，发现卡住或待确认事项时推给你做选择。',
  },
  'nightly-coder': {
    title: '夜间研发',
    desc: '自动认领高优待办任务，在隔离分支里写代码跑测试，做完附上预览链接。',
  },
  'intel-curator': {
    title: '情报策展',
    desc: '定时收集你关注的技术与开源动态，自动去重后提炼 3 句话摘要。',
  },
  'desktop-rpa': {
    title: '桌面值守',
    desc: '后台静默检查指定软件窗口，不抢鼠标；出现异常弹窗才截图提醒你。',
  },
};

export function BotFactoryPage() {
  const { navigate } = useNavigation();

  const [accounts, setAccounts] = useState<AIAccountOption[]>([]);
  const [selectedAccountKey, setSelectedAccountKey] = useState<string | null>(null);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [templates, setTemplates] = useState<BotTemplateItem[]>([]);
  const [bots, setBots] = useState<BotBlueprintItem[]>([]);
  const [syncState, setSyncState] = useState<BotSyncState | null>(null);
  const [cards, setCards] = useState<PatrolCardItem[]>([]);
  const [workers, setWorkers] = useState<CliWorkerItem[]>([]);

  const [loading, setLoading] = useState(false);
  const [togglingKey, setTogglingKey] = useState<string | null>(null);
  const [cadenceKey, setCadenceKey] = useState<CadenceKey>('10m');
  const [mcpMention, setMcpMention] = useState('@McpHome');
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [showPromptPreview, setShowPromptPreview] = useState(false);
  const [syncingAction, setSyncingAction] = useState<string | null>(null);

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

  const primaryTemplateBots = useMemo(() => {
    const map = new Map<string, BotBlueprintItem>();
    for (const tpl of templates) {
      const found = currentAccountBots.find((b) => b.role === tpl.role);
      if (found) map.set(tpl.id, found);
    }
    return map;
  }, [currentAccountBots, templates]);

  const extraAccountBots = useMemo(() => {
    const matchedIds = new Set(Array.from(primaryTemplateBots.values()).map((b) => b.id));
    return currentAccountBots.filter((b) => !matchedIds.has(b.id));
  }, [currentAccountBots, primaryTemplateBots]);

  const accountRemoteSchedules = useMemo(() => {
    const all = syncState?.remote_schedules || [];
    if (!selectedAccount || selectedAccount.key === '__legacy__') return all;
    return all.filter(
      (rs) =>
        rs.peer_client === selectedAccount.name ||
        rs.name.includes(selectedAccount.name)
    );
  }, [syncState, selectedAccount]);

  const accountPendingDirectives = useMemo(() => {
    const all = syncState?.pending_directives || [];
    if (!selectedAccount || selectedAccount.key === '__legacy__') return all;
    return all.filter(
      (d) =>
        !d.target_schedule ||
        d.target_schedule.includes(selectedAccount.name)
    );
  }, [syncState, selectedAccount]);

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
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action: 'pause_schedule',
          target_schedule: `McpHome 自动巡检（${selectedAccount.name}）`,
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
      const existing = currentAccountBots.find((b) => b.role === tpl.role);
      const ownerVal = selectedAccount.key === '__legacy__' ? '' : selectedAccount.key;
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
              owner_account: ownerVal,
              cooldown_mins: cadenceInfo.mins,
            }),
          });
        }
        message.success(`已开启「${SIMPLE_TEMPLATE_COPY[tpl.id]?.title || tpl.name}」`);
      } else if (existing) {
        await apiFetch('/api/admin/bots', {
          method: 'POST',
          body: JSON.stringify({
            bot_id: existing.id,
            status: 'paused',
          }),
        });
        message.success(`已关闭「${SIMPLE_TEMPLATE_COPY[tpl.id]?.title || tpl.name}」`);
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
    if (!selectedAccount) return;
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
          owner_account: selectedAccount.key === '__legacy__' ? '' : selectedAccount.key,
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
          workspace: editingBot.workspace,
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

  const buildStartPrompt = () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const scheduleTitle = `McpHome 自动巡检（${peerName}）`;
    const activeNames =
      activeAccountBots.length > 0
        ? activeAccountBots.map((b) => `「${b.name}」`).join('、')
        : '当前已开启的 Bot';

    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';

    return [
      `${mention} 请为我创建（或更新）1 个后台定时任务「${scheduleTitle}」：`,
      `- 定时频率：${cadenceInfo.label}（参考 cron：${cadenceInfo.cron}，如平台不支持该间隔则取最接近的频率）`,
      `- 本次启用的 Bot：${activeNames}`,
      `- 每次定时触发时：调用 bot_heartbeat(peer_client="${peerName}"${ownerArg})；若有待同步指令先执行并回执；只执行已到点的 Bot，没事就回复 1 行静默确认，有异常再详细提醒我。`,
      `- 建好定时后，请立即调用 bot_schedule_sync(peer_client="${peerName}", name="${scheduleTitle}", cadence="${cadenceInfo.cron}", status="active") 同步状态回本机，最后只回复 1 句确认即可。`,
    ].join('\n');
  };

  const handleCopyStartPrompt = async () => {
    const text = buildStartPrompt();
    try {
      await navigator.clipboard.writeText(text);
      setCopiedPrompt(true);
      message.success('已复制启动提示词，去远端 AI 新建会话粘贴发送即可');
      window.setTimeout(() => setCopiedPrompt(false), 2000);
    } catch {
      setShowPromptPreview(true);
      message.info('已展开提示词，请手动复制');
    }
  };

  const handleCopyPullPrompt = async () => {
    const mention = mcpMention.trim() || '@McpHome';
    const peerName = selectedAccount ? selectedAccount.name : 'AI 助手';
    const text = `${mention} 请查看你当前账号下所有与 McpHome 相关的定时任务，调用 bot_schedule_sync(peer_client="${peerName}", schedules=[...]) 同步回来，最后用 1 句话告诉我已同步几条即可。`;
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
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action,
          target_schedule: `McpHome 自动巡检（${selectedAccount.name}）`,
          cron: action === 'update_schedule' ? cadenceInfo.cron : '',
          trigger_description: action === 'update_schedule' ? cadenceInfo.label : '',
          reason,
        }),
      });
      message.success(
        action === 'pause_schedule'
          ? '已下发暂停指令，远端 AI 下次巡检时会自动暂停定时'
          : `已下发改频指令（${cadenceInfo.label}），远端 AI 下次巡检时自动生效`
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
    if (!selectedAccount || customOpen) return;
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
  }, [selectedAccount, customOpen]);

  // ==================== Level 1: Authorized AI Accounts ====================
  if (!selectedAccount) {
    return (
      <div className={styles.page}>
        <div className={styles.topBar}>
          <div>
            <h3 className={styles.accountTitle}>选择一个已授权的 AI 账号</h3>
            <div className={styles.accountSub}>
              先点选你要用哪个 AI（如 Gemini、Claude），进去打开预设 Bot 开关，再复制一句提示词即可自动定时跑起来。
            </div>
          </div>
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
            刷新
          </Button>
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
                      <div className={styles.iosDesc}>{acc.appName}</div>
                    </div>
                  </div>
                  <div className={styles.iosRight}>
                    {activeCount > 0 ? (
                      <StatusChip tone="success" dot>
                        已开启 {activeCount} 个 Bot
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
  const hasActiveRemoteForAcc = accountRemoteSchedules.some((rs) => rs.status === 'active');
  const hasPausedRemoteForAcc =
    !hasActiveRemoteForAcc && accountRemoteSchedules.some((rs) => rs.status === 'paused');
  const lastPeerMatched =
    selectedAccount.key === '__legacy__' ||
    syncState?.heartbeat_meta?.last_peer_client === selectedAccount.name;
  const accountLastHeartbeat = lastPeerMatched ? syncState?.heartbeat_meta?.last_heartbeat_at : null;
  const health = hasPausedRemoteForAcc
    ? 'paused'
    : hasActiveRemoteForAcc || (lastPeerMatched && syncState?.loop_health === 'active')
      ? 'active'
      : lastPeerMatched && syncState?.loop_health === 'stale'
        ? 'stale'
        : 'unbound';
  const healthTone = health === 'active' ? 'success' : health === 'paused' ? 'warning' : 'neutral';
  const healthLabel =
    health === 'active'
      ? '远端定时已连通'
      : health === 'paused'
        ? '远端定时已暂停'
        : health === 'stale'
          ? '很久未收到巡检心跳'
          : '等待远端首次启动';

  return (
    <div className={styles.page}>
      {/* Top navigation back to account list */}
      <div className={styles.topBar}>
        <div className={styles.backRow}>
          <Button
            size="small"
            icon={<ArrowLeftOutlined />}
            onClick={() => setSelectedAccountKey(null)}
          >
            切换 AI 账号
          </Button>
          <div>
            <div className={styles.iosTitleLine}>
              <span className={styles.accountTitle}>{selectedAccount.name}</span>
              <StatusChip tone={healthTone} dot>
                {healthLabel}
              </StatusChip>
            </div>
            <div className={styles.accountSub}>
              {accountLastHeartbeat ? (
                <>
                  最近一次自动巡检：<RelativeTime value={accountLastHeartbeat} />
                </>
              ) : (
                '打开下方 Bot 开关并复制提示词发给远端 AI 后，这里会自动显示连通状态'
              )}
            </div>
          </div>
        </div>
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
          刷新
        </Button>
      </div>

      <div className={wbStyles.telemetryStrip}>
        <MetricRow>
          <MetricInline
            label="当前账号已开启"
            value={`${botsForAccount(selectedAccount.key).filter((b) => b.status === 'active').length}/${botsForAccount(selectedAccount.key).length}`}
          />
          <MetricInline label="巡检卡" value={cards.length} />
          <MetricInline label="远端定时" value={accountRemoteSchedules.length} />
        </MetricRow>
        <span className="mb-text-xs mb-muted mb-mono">Esc 返回账号列表</span>
      </div>

      {/* Step 1: Preset Bot Switches */}
      <div className={styles.stepCard}>
        <div className={styles.stepHeader}>
          <div>
            <div className={styles.stepTitleRow}>
              <span className={styles.stepBadge}>1</span>
              <span className={styles.stepTitle}>打开想让它自动做的事</span>
            </div>
            <div className={styles.iosDesc}>
              直接拨动开关即可启用，无需填写复杂参数；默认没事不打扰，发现异常才提醒你。
            </div>
          </div>
          <Button size="small" icon={<PlusOutlined />} onClick={() => setCustomOpen(true)}>
            自定义巡检
          </Button>
        </div>

        <div className={styles.iosGroup}>
          {templates.map((tpl) => {
            const copy = SIMPLE_TEMPLATE_COPY[tpl.id] || { title: tpl.name, desc: tpl.summary };
            const existing = primaryTemplateBots.get(tpl.id);
            const isOn = existing?.status === 'active';
            const isTripped = existing?.status === 'tripped';
            return (
              <div key={tpl.id} className={styles.iosRow}>
                <div className={styles.iosMain}>
                  <div className={styles.iosTitleLine}>
                    <span className={styles.iosTitle}>{copy.title}</span>
                    {existing?.workspace && <Tag>{existing.workspace}</Tag>}
                    {isTripped && <StatusChip tone="danger">连续失败已暂停，重新打开可恢复</StatusChip>}
                  </div>
                  <div className={styles.iosDesc}>{copy.desc}</div>
                  {existing?.last_summary && (
                    <div className="mb-text-xs mb-muted">最近结果：{existing.last_summary}</div>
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

          {extraAccountBots.map((bot) => {
            const isOn = bot.status === 'active';
            return (
              <div key={bot.id} className={styles.iosRow}>
                <div className={styles.iosMain}>
                  <div className={styles.iosTitleLine}>
                    <span className={styles.iosTitle}>{bot.name}</span>
                    <Tag>自定义</Tag>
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

      {/* Step 2: Foolproof Remote AI Trigger */}
      <div className={styles.stepCard}>
        <div className={styles.stepTitleRow}>
          <span className={styles.stepBadge}>2</span>
          <span className={styles.stepTitle}>去远端 AI 新建会话，粘贴提示词启动定时</span>
        </div>

        {activeAccountBots.length === 0 ? (
          <Banner tone="info">
            请先在上方至少打开 1 个 Bot 开关，再复制启动提示词。
          </Banner>
        ) : (
          <>
            <div>
              <div className={styles.fieldLabel}>希望远端 AI 多久巡检一次？</div>
              <Segmented
                block
                value={cadenceKey}
                onChange={(v) => void handleChangeCadence(v as CadenceKey)}
                options={CADENCE_OPTIONS.map((c) => ({ label: c.label, value: c.value }))}
              />
            </div>

            <ol className={styles.guideList}>
              <li>打开你的远端 AI（如 Gemini 网页版、ChatGPT 或 Claude），新建一个空白会话。</li>
              <li>点击下方按钮复制提示词，直接粘贴发给它（当前已包含已开启的 {activeAccountBots.length} 个 Bot 与「{cadenceInfo.label}」定时）。</li>
              <li>等 AI 回复「已开启」后就可以关闭会话，后续它会在后台自动巡检，正常不打扰、有事才通知。</li>
            </ol>

            <div className={styles.actionRow}>
              <Button
                type="primary"
                icon={copiedPrompt ? <CheckOutlined /> : <CopyOutlined />}
                onClick={() => void handleCopyStartPrompt()}
              >
                {copiedPrompt ? '已复制启动提示词' : '一键复制启动提示词'}
              </Button>
              <Button size="small" onClick={() => setShowPromptPreview((v) => !v)}>
                {showPromptPreview ? '收起提示词预览' : '查看提示词内容'}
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
        )}
      </div>

      {/* Step 3: Simplified "More Controls" (replaces confusing Advanced Console) */}
      <Collapse
        items={[
          {
            key: 'more',
            label: '更多控制（改频率、暂停远端定时、临时加盯一件事 — 平时一般不用管）',
            children: (
              <div className="mb-stack-16">
                {/* 1. One-click remote timer sync */}
                <div className="mb-stack-8">
                  <div className={styles.iosTitleLine}>
                    <span className={styles.iosTitle}>远端定时快捷控制</span>
                    {accountPendingDirectives.length > 0 && (
                      <StatusChip tone="accent">
                        有 {accountPendingDirectives.length} 条同步指令等待远端下次巡检自动执行
                      </StatusChip>
                    )}
                  </div>
                  <div className={styles.iosDesc}>
                    平时完全自动运行。只有在你想改频率、暂时停掉、或想核对远端定时状态时点下面对应按钮即可。
                  </div>
                  <div className={styles.simpleGrid}>
                    <div className={styles.quickActionCard}>
                      <div>
                        <div className="mb-text-sm">
                          <strong>同步当前频率（{cadenceInfo.label}）</strong>
                        </div>
                        <div className={styles.iosDesc}>
                          改了上面的巡检间隔后点一下，远端 AI 下次巡检会自动改时间。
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

                    <div className={styles.quickActionCard}>
                      <div>
                        <div className="mb-text-sm">
                          <strong>核对远端已有定时</strong>
                        </div>
                        <div className={styles.iosDesc}>
                          忘记远端开了几个定时？复制 1 句话发给 AI，把状态同步回来看。
                        </div>
                      </div>
                      <Button
                        size="small"
                        icon={<CopyOutlined />}
                        onClick={() => void handleCopyPullPrompt()}
                      >
                        复制核对提示词
                      </Button>
                    </div>
                  </div>

                  {accountRemoteSchedules.length > 0 && (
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
                  )}
                </div>

                {/* 2. Quick extra patrol item */}
                <div className="mb-stack-8">
                  <div className={styles.iosTitle}>临时多盯一件事</div>
                  <div className={styles.iosDesc}>
                    想让 AI 下次顺便帮你看一眼某个具体问题（例如「检查 8080 端口有没有掉」），写一句话点添加就行。
                  </div>
                  <div className={styles.actionRow}>
                    <Input
                      className="mb-w-full"
                      value={quickCardTitle}
                      onChange={(e) => setQuickCardTitle(e.target.value)}
                      placeholder="例如：每天检查磁盘剩余空间是否低于 20GB"
                      onPressEnter={() => void handleAddQuickCard()}
                    />
                    <Select
                      className="mb-w-full"
                      allowClear
                      popupMatchSelectWidth={false}
                      value={quickCardWorkspace || undefined}
                      onChange={(v) => setQuickCardWorkspace(v || '')}
                      placeholder="关联项目（可选，默认不限）"
                      options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
                    />
                    <Button
                      type="primary"
                      size="small"
                      icon={<PlusOutlined />}
                      loading={addingCard}
                      onClick={() => void handleAddQuickCard()}
                    >
                      添加
                    </Button>
                  </div>

                  {cards.length > 0 && (
                    <div className={styles.iosGroup}>
                      {cards.map((c) => (
                        <div key={c.id} className={styles.iosRow}>
                          <div className={styles.iosMain}>
                            <div className={styles.iosTitleLine}>
                              <span className="mb-text-sm">
                                <strong>{c.title}</strong>
                              </span>
                              {c.workspace && <Tag>{c.workspace}</Tag>}
                            </div>
                            {c.last_result && (
                              <div className={styles.iosDesc}>最近检查：{c.last_result}</div>
                            )}
                          </div>
                          <div className={styles.iosRight}>
                            <Switch
                              size="small"
                              checked={c.status === 'active'}
                              onChange={(checked) => void handleToggleCard(c, checked)}
                            />
                            <Popconfirm
                              title="移除这条巡检项？"
                              onConfirm={() => void handleDeleteCard(c.id)}
                            >
                              <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                            </Popconfirm>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>

                {/* 3. Read-only background worker progress */}
                {workers.length > 0 && (
                  <div className="mb-stack-8">
                    <div className={styles.iosTitle}>后台自动编码记录</div>
                    <div className={styles.iosDesc}>
                      当「夜间研发」Bot 自动领任务写代码时，进度和预览链接会自动出现在这里。
                    </div>
                    <div className={styles.iosGroup}>
                      {workers.slice(0, 8).map((w) => (
                        <div key={w.id} className={styles.iosRow}>
                          <div className={styles.iosMain}>
                            <div className={styles.iosTitleLine}>
                              <span className="mb-text-sm">
                                <strong>{w.workspace || w.id}</strong>
                              </span>
                              {w.branch && <Tag>{w.branch}</Tag>}
                              <StatusChip
                                tone={
                                  w.status === 'completed'
                                    ? 'success'
                                    : w.status === 'running'
                                      ? 'accent'
                                      : 'danger'
                                }
                              >
                                {w.status === 'completed'
                                  ? '已完成'
                                  : w.status === 'running'
                                    ? '运行中'
                                    : '失败'}
                              </StatusChip>
                            </div>
                            <div className={styles.iosDesc}>{w.prompt}</div>
                          </div>
                          {w.preview_url && (
                            <Button
                              size="small"
                              type="link"
                              icon={<ExportOutlined />}
                              href={w.preview_url}
                              target="_blank"
                              rel="noopener noreferrer"
                            >
                              预览
                            </Button>
                          )}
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

      {/* Simple Drawer for fine-tuning a single Bot */}
      <Drawer
        title={editingBot ? `微调 · ${editingBot.name}` : '微调 Bot'}
        open={editingBot !== null}
        onClose={() => setEditingBot(null)}
        width={440}
        extra={
          <div className="mb-row">
            {editingBot && (
              <Popconfirm
                title={`确认删除「${editingBot.name}」？`}
                onConfirm={() => void handleDeleteBot(editingBot)}
              >
                <Button size="small" danger icon={<DeleteOutlined />}>
                  删除
                </Button>
              </Popconfirm>
            )}
            <Button type="primary" size="small" loading={savingEdit} onClick={() => void handleSaveEdit()}>
              保存
            </Button>
          </div>
        }
      >
        {editingBot && (
          <div className="mb-stack-12">
            <div>
              <div className={styles.fieldLabel}>名称</div>
              <Input
                className="mb-w-full"
                value={editingBot.name}
                onChange={(e) => setEditingBot({ ...editingBot, name: e.target.value })}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>归属 AI 账号（留空表示所有 AI 通用）</div>
              <Select
                className="mb-w-full"
                allowClear
                popupMatchSelectWidth={false}
                value={editingBot.owner_account || undefined}
                onChange={(v) => setEditingBot({ ...editingBot, owner_account: v || '' })}
                placeholder="不限账号（通用）"
                options={accounts
                  .filter((a) => a.kind !== 'legacy')
                  .map((a) => ({ label: a.name, value: a.key }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>限定项目（留空表示所有项目）</div>
              <Select
                className="mb-w-full"
                allowClear
                popupMatchSelectWidth={false}
                value={editingBot.workspace || undefined}
                onChange={(v) => setEditingBot({ ...editingBot, workspace: v || '' })}
                placeholder="全部项目"
                options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>最短触发间隔</div>
              <Select
                className="mb-w-full"
                popupMatchSelectWidth={false}
                value={editingBot.cooldown_mins}
                onChange={(v) => setEditingBot({ ...editingBot, cooldown_mins: v })}
                options={CADENCE_OPTIONS.map((c) => ({ label: c.label, value: c.mins }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>什么时候通知我</div>
              <Input
                className="mb-w-full"
                value={editingBot.notify_condition}
                onChange={(e) =>
                  setEditingBot({ ...editingBot, notify_condition: e.target.value })
                }
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>具体检查要求</div>
              <Input.TextArea
                className="mb-w-full"
                rows={4}
                value={editingBot.prompt}
                onChange={(e) => setEditingBot({ ...editingBot, prompt: e.target.value })}
              />
            </div>
          </div>
        )}
      </Drawer>

      {/* Simple Modal for adding a custom Bot */}
      <Modal
        title={`给「${selectedAccount.name}」添加自定义巡检`}
        open={customOpen}
        onCancel={() => setCustomOpen(false)}
        onOk={() => void handleCreateCustomBot()}
        confirmLoading={savingCustom}
        okText="添加并开启"
        cancelText="取消"
      >
        <div className="mb-stack-12">
          <div>
            <div className={styles.fieldLabel}>起个名字</div>
            <Input
              className="mb-w-full"
              value={customName}
              onChange={(e) => setCustomName(e.target.value)}
              placeholder="例如：每日备份检查"
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>关联项目（可选）</div>
            <Select
              className="mb-w-full"
              allowClear
              popupMatchSelectWidth={false}
              value={customWorkspace || undefined}
              onChange={(v) => setCustomWorkspace(v || '')}
              placeholder="不限项目"
              options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>想让 AI 定期帮你检查什么？</div>
            <Input.TextArea
              className="mb-w-full"
              rows={3}
              value={customPrompt}
              onChange={(e) => setCustomPrompt(e.target.value)}
              placeholder="用大白话写清楚即可，例如：检查今天有没有新的报错日志，如果有就总结原因发给我。"
            />
          </div>
        </div>
      </Modal>
    </div>
  );
}
