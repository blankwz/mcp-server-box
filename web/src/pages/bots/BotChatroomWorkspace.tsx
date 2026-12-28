import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Popconfirm, Segmented, Select, Switch, Tag, message } from 'antd';
import {
  CheckOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  ExportOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SendOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import { RelativeTime, StatusChip } from '../../components/ui';
import type { AIAccountOption, BotBlueprintItem, CliWorkerItem } from './botFactoryTypes';
import styles from './BotChatroomWorkspace.module.css';

export interface BotDispatchMessageItem {
  id: number;
  dispatch_id: string;
  workspace: string;
  bot_id: string;
  bot_name: string;
  stage: string;
  sender: string;
  content: string;
  status: string;
  created_at: string;
}

type FeedEntry =
  | { kind: 'msg'; key: string; ts: number; data: BotDispatchMessageItem }
  | { kind: 'worker'; key: string; ts: number; data: CliWorkerItem };

interface Props {
  workspaces: WorkspaceItem[];
  selectedWs: string;
  onSelectWs: (ws: string) => void;
  bots: BotBlueprintItem[];
  workers: CliWorkerItem[];
  selectedAccount: AIAccountOption | null;
  mcpMention: string;
  onOpenNewBot: (workspaceName: string) => void;
  onEditBot: (bot: BotBlueprintItem) => void;
  onOpenSettings: (tab?: 'bots' | 'schedule' | 'diagnostics' | 'cards') => void;
  onRefreshBots: () => void;
}

function sanitizeWsWakeToken(workspace: string): string {
  const raw = workspace.trim();
  if (!raw || raw === '__global__') {
    return 'McpHomeWake_global';
  }
  const clean = raw.replace(/[^A-Za-z0-9]/g, '_').replace(/^_+|_+$/g, '');
  return clean ? `McpHomeWake_${clean}` : 'McpHomeWake_global';
}

const STAGE_LABEL: Record<string, { label: string; tone: 'accent' | 'success' | 'warning' | 'danger' | 'neutral' }> = {
  user_task: { label: '已下发任务', tone: 'accent' },
  mail_sent: { label: '已发唤醒邮件', tone: 'accent' },
  received: { label: '对方已接单', tone: 'warning' },
  working: { label: '执行中', tone: 'warning' },
  done: { label: '已完成', tone: 'success' },
  failed: { label: '执行失败', tone: 'danger' },
  system: { label: '系统记录', tone: 'neutral' },
};

export function BotChatroomWorkspace({
  workspaces,
  selectedWs,
  onSelectWs,
  bots,
  workers,
  selectedAccount,
  mcpMention,
  onOpenNewBot,
  onEditBot,
  onOpenSettings,
  onRefreshBots,
}: Props) {
  const [feedFilter, setFeedFilter] = useState<'all' | 'messages' | 'workers'>('all');
  const [messages, setMessages] = useState<BotDispatchMessageItem[]>([]);
  const [loadingMsgs, setLoadingMsgs] = useState(false);
  const [nudging, setNudging] = useState(false);
  const [targetBotId, setTargetBotId] = useState<string>('');
  const [draft, setDraft] = useState('');
  const [sendWakeEmail, setSendWakeEmail] = useState(true);
  const [sending, setSending] = useState(false);
  const [copiedRoomPrompt, setCopiedRoomPrompt] = useState(false);
  const feedRef = useRef<HTMLDivElement | null>(null);
  const didAutoSelectRef = useRef(false);
  const requestSeqRef = useRef(0);
  const shouldScrollBottomRef = useRef(true);

  const channelOptions = useMemo(() => {
    const list: Array<{ key: string; label: string; wsValue: string }> = [
      { key: '__global__', label: '全局主机值班室', wsValue: '' },
    ];
    for (const w of workspaces) {
      list.push({ key: w.name, label: w.name, wsValue: w.name });
    }
    return list;
  }, [workspaces]);

  useEffect(() => {
    if (didAutoSelectRef.current || workspaces.length === 0) return;
    didAutoSelectRef.current = true;
    if (selectedWs === '__global__') {
      const hasGlobalBot = bots.some((b) => !b.workspace.trim() && b.status === 'active');
      if (!hasGlobalBot) {
        const firstActiveWs = workspaces.find((w) =>
          bots.some((b) => b.workspace === w.name && b.status === 'active')
        );
        if (firstActiveWs) {
          onSelectWs(firstActiveWs.name);
        }
      }
    }
  }, [workspaces, bots, selectedWs, onSelectWs]);

  const roomBots = useMemo(() => {
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return bots.filter((b) => (b.workspace || '').trim() === wantWs);
  }, [bots, selectedWs]);

  const activeRoomBots = useMemo(
    () => roomBots.filter((b) => b.status === 'active'),
    [roomBots]
  );

  useEffect(() => {
    if (activeRoomBots.length > 0) {
      if (!activeRoomBots.some((b) => b.id === targetBotId)) {
        setTargetBotId(activeRoomBots[0].id);
      }
    } else if (roomBots.length > 0) {
      if (!roomBots.some((b) => b.id === targetBotId)) {
        setTargetBotId(roomBots[0].id);
      }
    } else {
      setTargetBotId('');
    }
  }, [activeRoomBots, roomBots, targetBotId]);

  const loadMessages = useCallback(
    async (silent = false) => {
      const seq = ++requestSeqRef.current;
      if (!silent) setLoadingMsgs(true);
      try {
        const res = await apiFetch<{ items: BotDispatchMessageItem[] }>(
          `/api/admin/bots/messages?workspace=${encodeURIComponent(selectedWs)}&limit=100`
        );
        if (seq !== requestSeqRef.current) return;
        const el = feedRef.current;
        if (el) {
          const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
          if (nearBottom) {
            shouldScrollBottomRef.current = true;
          }
        }
        setMessages(Array.isArray(res.items) ? res.items : []);
      } catch {
        // ignore transient polling errors
      } finally {
        if (!silent && seq === requestSeqRef.current) setLoadingMsgs(false);
      }
    },
    [selectedWs]
  );

  useEffect(() => {
    setMessages([]);
    shouldScrollBottomRef.current = true;
    void loadMessages();
    const timer = window.setInterval(() => void loadMessages(true), 10_000);
    return () => window.clearInterval(timer);
  }, [loadMessages]);

  const roomWorkers = useMemo(() => {
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return workers.filter((w) => {
      if (!wantWs) return true;
      return (w.workspace || '').trim() === wantWs;
    });
  }, [workers, selectedWs]);

  const feedEntries = useMemo<FeedEntry[]>(() => {
    const items: FeedEntry[] = [];
    if (feedFilter !== 'workers') {
      for (const m of messages) {
        const ts = Date.parse(m.created_at) || 0;
        items.push({ kind: 'msg', key: `m-${m.id}`, ts, data: m });
      }
    }
    if (feedFilter !== 'messages') {
      for (const w of roomWorkers) {
        const ts = Date.parse(w.created_at) || 0;
        items.push({ kind: 'worker', key: `w-${w.id}`, ts, data: w });
      }
    }
    items.sort((a, b) => a.ts - b.ts);
    return items;
  }, [messages, roomWorkers, feedFilter]);

  useEffect(() => {
    if (feedRef.current && shouldScrollBottomRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
      shouldScrollBottomRef.current = false;
    }
  }, [feedEntries]);

  const handleDispatch = async () => {
    const text = draft.trim();
    if (!text) {
      message.warning('请输入要下发给 Bot 的任务内容');
      return;
    }
    setSending(true);
    try {
      const res = await apiFetch<{
        dispatch_id: string;
        mail_sent: boolean;
        mail_detail: string;
      }>('/api/admin/bots/dispatch', {
        method: 'POST',
        body: JSON.stringify({
          workspace: selectedWs,
          bot_id: targetBotId,
          content: text,
          send_wake_email: sendWakeEmail,
        }),
      });
      setDraft('');
      message.success(`已下发任务 ${res.dispatch_id}：${res.mail_detail}`);
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '任务下发失败');
    } finally {
      setSending(false);
    }
  };

  const unackedCount = useMemo(
    () =>
      messages.filter(
        (m) => m.stage === 'user_task' && (m.status === 'pending' || m.status === 'mail_sent')
      ).length,
    [messages]
  );

  const handleNudge = async () => {
    setNudging(true);
    try {
      const res = await apiFetch<{ sent: boolean; count: number; detail: string }>(
        '/api/admin/bots/nudge',
        {
          method: 'POST',
          body: JSON.stringify({ workspace: selectedWs }),
        }
      );
      if (res.sent) {
        message.success(res.detail);
      } else {
        message.info(res.detail);
      }
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '补发唤醒失败');
    } finally {
      setNudging(false);
    }
  };

  const handleClearMessages = async () => {
    try {
      const res = await apiFetch<{ deleted: number }>(
        `/api/admin/bots/messages?workspace=${encodeURIComponent(selectedWs)}`,
        { method: 'DELETE' }
      );
      message.success(`已清空本值班室 ${res.deleted} 条记录`);
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清空失败');
    }
  };

  const buildRoomActivationPrompt = () => {
    const mention = mcpMention.trim() || '@McpHome';
    const wakeToken = sanitizeWsWakeToken(selectedWs);
    const wsArg = `, workspace="${selectedWs}"`;
    const peerName = selectedAccount ? selectedAccount.name : 'Gemini';
    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';
    const titlePrefix = selectedWs === '__global__' ? '全局主机' : selectedWs;
    return [
      `${mention} 请把当前这个新对话绑定为「${titlePrefix}」项目的专属值班室，一次性帮我建好以下 2 条互不串台的后台自动化：`,
      `1) 【秒级任务接单（邮件触发器）】：过滤条件设置为 subject:"${wakeToken}"（精准隔离本项目，不与其他项目串台）。收到后立刻调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}) 领取 pending_dispatches（自动向聊天室回写「已接单」），执行任务后调用 bot_record_run(..., dispatch_id="D-xxx", stage="done", memory_mode="append") 回写结果并汇报给我。`,
      `2) 【每 4 小时零打扰兜底（条件定时）】：每 4 小时左右检查一次，前置 condition 仅当 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}).needs_attention == true 时才执行并通知我，健康期彻底静默 0 推送。`,
      `3) 建好后调用 bot_schedule_sync 登记状态，并调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}, verify_only=true) 完成握手校验，最后用 1 句话告诉我「${titlePrefix} 专属值班室已就绪」。`,
    ].join('\n');
  };

  const handleCopyRoomPrompt = async () => {
    const text = buildRoomActivationPrompt();
    try {
      await navigator.clipboard.writeText(text);
      setCopiedRoomPrompt(true);
      message.success('已复制本项目专属值班室口令！请在 Gemini 新建空白对话粘贴发送');
      window.setTimeout(() => setCopiedRoomPrompt(false), 2500);
    } catch {
      message.error('复制失败，请检查浏览器剪贴板权限');
    }
  };

  const currentWsLabel = selectedWs === '__global__' ? '全局主机值班室' : selectedWs;
  const currentWsTag = selectedWs === '__global__' ? 'global' : selectedWs;

  return (
    <div className={styles.shell}>
      <aside className={styles.sidebar}>
        <div className={styles.sidebarHeader}>
          <span>项目值班室</span>
          <Tag>{channelOptions.length}</Tag>
        </div>
        <div className={styles.channelList}>
          {channelOptions.map((ch) => {
            const countActive = bots.filter(
              (b) => (b.workspace || '').trim() === ch.wsValue && b.status === 'active'
            ).length;
            const isSelected = selectedWs === ch.key;
            return (
              <button
                key={ch.key}
                type="button"
                className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                onClick={() => onSelectWs(ch.key)}
              >
                <div className={styles.channelMain}>
                  <span className={styles.channelName}>{ch.label}</span>
                  <span className={styles.channelMeta}>
                    {countActive > 0 ? `${countActive} 个活跃 Bot` : '暂无活跃 Bot'}
                  </span>
                </div>
                <StatusChip tone={countActive > 0 ? 'success' : 'neutral'} dot>
                  {countActive > 0 ? '值班' : '空闲'}
                </StatusChip>
              </button>
            );
          })}
        </div>
      </aside>

      <section className={styles.chatCard}>
        <header className={styles.chatHeader}>
          <div className={styles.chatHeaderLeft}>
            <div className={styles.chatTitle}>
              <RobotOutlined />
              <span>{currentWsLabel}</span>
              <Tag className="mb-mono">WS:{currentWsTag}</Tag>
            </div>
            <div className={styles.chatSub}>
              直接在此下发任务；发邮件、Gemini 接单、执行进展与完成结果全部自动留痕。
            </div>
          </div>
          <div className={styles.chatActions}>
            <Button
              size="small"
              icon={<SettingOutlined />}
              onClick={() => onOpenSettings('bots')}
            >
              管理本室 Bot
            </Button>
            {unackedCount > 0 && (
              <Button
                size="small"
                loading={nudging}
                onClick={() => void handleNudge()}
              >
                补发唤醒 ({unackedCount})
              </Button>
            )}
            <Button
              size="small"
              icon={<PlusOutlined />}
              onClick={() => onOpenNewBot(selectedWs === '__global__' ? '' : selectedWs)}
            >
              新建自定义 Bot
            </Button>
            <Button
              size="small"
              type="primary"
              icon={copiedRoomPrompt ? <CheckOutlined /> : <CopyOutlined />}
              onClick={() => void handleCopyRoomPrompt()}
            >
              {copiedRoomPrompt ? '已复制激活口令' : '复制本项目值班室口令'}
            </Button>
            <Button
              size="small"
              icon={<ReloadOutlined />}
              loading={loadingMsgs}
              onClick={() => {
                void loadMessages();
                onRefreshBots();
              }}
            >
              刷新
            </Button>
            <Popconfirm
              title={`确认清空「${currentWsLabel}」的全部聊天记录？`}
              okText="清空"
              cancelText="取消"
              disabled={messages.length === 0}
              onConfirm={() => void handleClearMessages()}
            >
              <Button
                size="small"
                danger
                icon={<DeleteOutlined />}
                disabled={messages.length === 0}
              >
                清空记录
              </Button>
            </Popconfirm>
          </div>
        </header>

        <div className={styles.botStrip}>
          <div className={styles.botStripLeft}>
            <span className={styles.botStripLabel}>当前值班成员：</span>
            {roomBots.length === 0 ? (
              <Button
                size="small"
                type="link"
                onClick={() => onOpenSettings('bots')}
              >
                去开启预设或新建 Bot
              </Button>
            ) : (
              roomBots.map((b) => (
                <Tag
                  key={b.id}
                  color={targetBotId === b.id ? 'blue' : undefined}
                  onClick={() => setTargetBotId(b.id)}
                >
                  <span>
                    {b.name} ({b.id}) · {b.status === 'active' ? '在线' : b.status}
                  </span>
                  {' '}
                  <EditOutlined
                    title="编辑此 Bot"
                    onClick={(e) => {
                      e.stopPropagation();
                      onEditBot(b);
                    }}
                  />
                </Tag>
              ))
            )}
          </div>
          <div className={styles.botStripRight}>
            <Segmented
              size="small"
              value={feedFilter}
              onChange={(v) => setFeedFilter(v as 'all' | 'messages' | 'workers')}
              options={[
                { label: `全部 (${messages.length + roomWorkers.length})`, value: 'all' },
                { label: `任务 (${messages.length})`, value: 'messages' },
                { label: `编码 (${roomWorkers.length})`, value: 'workers' },
              ]}
            />
          </div>
        </div>

        <div className={styles.feed} ref={feedRef}>
          {feedEntries.length === 0 ? (
            <div className={styles.emptyFeed}>
              这里是「{currentWsLabel}」专属任务聊天室。
              <br />
              首次使用：点右上角「复制本项目值班室口令」，在 Gemini 新开一个空白对话粘贴发送。
              <br />
              之后直接在下方输入任务回车，发邮件、Gemini 接单、完成回执与后台自动编码记录都会出现在这里。
            </div>
          ) : (
            feedEntries.map((entry) => {
              if (entry.kind === 'worker') {
                const w = entry.data;
                const workerTone =
                  w.status === 'completed'
                    ? 'success'
                    : w.status === 'running'
                      ? 'accent'
                      : 'danger';
                const workerLabel =
                  w.status === 'completed'
                    ? '编码完成'
                    : w.status === 'running'
                      ? '自动编码中'
                      : '编码失败';
                return (
                  <div key={entry.key} className={styles.rowAgent}>
                    <div className={styles.bubbleWorker}>
                      <div className={styles.bubbleMeta}>
                        <CodeOutlined />
                        <Tag className="mb-mono">{w.id}</Tag>
                        <StatusChip tone={workerTone} dot>
                          {workerLabel}
                        </StatusChip>
                        <span>{w.engine}</span>
                        {w.workspace && <Tag>{w.workspace}</Tag>}
                        {w.branch && <Tag>{w.branch}</Tag>}
                        <RelativeTime value={w.created_at} />
                      </div>
                      <div className={styles.bubbleText}>{w.prompt}</div>
                      {w.preview_url && (
                        <div className={styles.workerFooter}>
                          <Button
                            size="small"
                            type="link"
                            icon={<ExportOutlined />}
                            href={w.preview_url}
                            target="_blank"
                            rel="noreferrer"
                          >
                            打开预览
                          </Button>
                        </div>
                      )}
                    </div>
                  </div>
                );
              }
              const m = entry.data;
              const meta = STAGE_LABEL[m.stage] || STAGE_LABEL.system;
              if (m.stage === 'mail_sent' || m.stage === 'system') {
                return (
                  <div key={entry.key} className={styles.rowSystem}>
                    <div className={styles.bubbleSystem}>
                      <StatusChip tone={meta.tone} dot>
                        {meta.label}
                      </StatusChip>
                      <span className="mb-mono">{m.dispatch_id}</span>
                      <span>{m.content}</span>
                      <RelativeTime value={m.created_at} />
                    </div>
                  </div>
                );
              }
              const isUser = m.stage === 'user_task';
              return (
                <div key={entry.key} className={isUser ? styles.rowUser : styles.rowAgent}>
                  <div className={isUser ? styles.bubbleUser : styles.bubbleAgent}>
                    <div className={styles.bubbleMeta}>
                      <Tag className="mb-mono">{m.dispatch_id}</Tag>
                      <StatusChip tone={meta.tone} dot>
                        {meta.label}
                      </StatusChip>
                      <span>{isUser ? `你 → ${m.bot_name || '项目 Bot'}` : `${m.sender} · ${m.bot_name || m.bot_id}`}</span>
                      <RelativeTime value={m.created_at} />
                    </div>
                    <div className={styles.bubbleText}>{m.content}</div>
                  </div>
                </div>
              );
            })
          )}
        </div>

        <div className={styles.composer}>
          <div className={styles.composerTop}>
            <div className={styles.composerControls}>
              <Select
                size="small"
                className={styles.botSelect}
                value={targetBotId || '__auto__'}
                onChange={(v) => setTargetBotId(v === '__auto__' ? '' : v)}
                options={[
                  { label: '自动指派本项目 Bot', value: '__auto__' },
                  ...roomBots.map((b) => ({
                    label: `@${b.name} (${b.id})`,
                    value: b.id,
                  })),
                ]}
              />
              <Switch
                size="small"
                checked={sendWakeEmail}
                onChange={setSendWakeEmail}
                checkedChildren="发秒级唤醒邮件"
                unCheckedChildren="仅入队等定时"
              />
            </div>
            <span className={styles.chatSub}>Ctrl + Enter 快速下发</span>
          </div>
          <div className={styles.composerInputRow}>
            <Input.TextArea
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder={`给「${currentWsLabel}」下发任务，例如：检查最近报错并给出修复方案...`}
              autoSize={{ minRows: 2, maxRows: 4 }}
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                  e.preventDefault();
                  void handleDispatch();
                }
              }}
            />
            <Button
              type="primary"
              icon={<SendOutlined />}
              loading={sending}
              onClick={() => void handleDispatch()}
            >
              下发任务
            </Button>
          </div>
        </div>
      </section>
    </div>
  );
}
