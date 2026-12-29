import { useMemo, useState } from 'react';
import { Button, Input, Popconfirm, Select, Tag, Tooltip, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { Section, StatusChip } from './ui';
import styles from './BotControlDiagram.module.css';

export interface BotHeartbeatMeta {
  last_heartbeat_at?: string | null;
  last_peer_client: string;
  total_heartbeats: number;
}

export interface BotAccountHeartbeat {
  owner_account: string;
  last_heartbeat_at?: string | null;
  last_peer_client: string;
  last_caller_account: string;
  last_bot_ids: string;
  last_verify_status: string;
  last_verify_note: string;
  total_heartbeats: number;
  updated_at: string;
}

export interface RemoteScheduleItem {
  id: string;
  peer_client: string;
  remote_id: string;
  name: string;
  cadence: string;
  status: string;
  notes: string;
  owner_account?: string;
  bot_ids?: string;
  last_synced_at: string;
  created_at: string;
  updated_at: string;
}

export interface ScheduleDirectiveSummary {
  id: string;
  action: string;
  target_schedule: string;
  cron: string;
  trigger_description: string;
  reason: string;
  status: string;
  owner_account?: string;
  bot_id?: string;
  ack_note?: string | null;
  created_at: string;
  acked_at?: string | null;
}

export interface ActiveDispatchCount {
  running: number;
  waiting: number;
  queued: number;
}

export interface BotSyncState {
  server_time_utc: string;
  heartbeat_meta: BotHeartbeatMeta;
  account_heartbeats?: BotAccountHeartbeat[];
  remote_schedules: RemoteScheduleItem[];
  pending_directives: ScheduleDirectiveSummary[];
  all_directives: ScheduleDirectiveSummary[];
  active_bot_count: number;
  total_bot_count: number;
  min_cooldown_mins?: number | null;
  recommended_cron: string;
  recommended_cadence: string;
  loop_health: 'active' | 'paused' | 'stale' | 'unbound' | string;
  deadlock_warning: boolean;
  room_latest_activity?: Record<string, string>;
  room_active_counts?: Record<string, ActiveDispatchCount>;
  bot_active_counts?: Record<string, ActiveDispatchCount>;
}

type PromptKind = 'bootstrap' | 'extract' | 'flush';

interface Props {
  syncState: BotSyncState | null;
  loading: boolean;
  onRefresh: () => void;
}

const PEER_OPTIONS = [
  { label: '任意 Web AI（通用）', value: 'Web AI' },
  { label: 'Gemini', value: 'Gemini' },
  { label: 'ChatGPT Tasks', value: 'ChatGPT' },
  { label: 'Claude', value: 'Claude' },
];

export function BotControlDiagram({ syncState, loading, onRefresh }: Props) {
  const [peerClient, setPeerClient] = useState<string>('Web AI');
  const [mcpMention, setMcpMention] = useState<string>('@McpHome');
  const [previewKind, setPreviewKind] = useState<PromptKind | null>(null);
  const [enqueueing, setEnqueueing] = useState<string | null>(null);

  const effectivePeer = useMemo(() => {
    if (peerClient !== 'Web AI') return peerClient;
    return syncState?.heartbeat_meta?.last_peer_client || 'Web AI';
  }, [peerClient, syncState]);

  const buildPrompt = (kind: PromptKind): string => {
    const mention = mcpMention.trim() || '@McpHome';
    const isGenericPeer = peerClient === 'Web AI';
    const peerParam = isGenericPeer ? '<填入当前平台名，如 Gemini/ChatGPT/Claude>' : peerClient;
    const cron = syncState?.recommended_cron || '0 * * * *';
    const cadence = syncState?.recommended_cadence || '每小时一次';
    const pending = Array.isArray(syncState?.pending_directives) ? syncState.pending_directives : [];

    if (kind === 'bootstrap') {
      return [
        `${mention} 请为我创建（或更新）1 个名为「McpHome 总巡检」的后台条件定时任务：`,
        `- 触发频率：${cadence}（参考 cron: ${cron}，Gemini 等平台最低支持每小时一次，若不支持分钟级请取 1 小时）`,
        `- 零打扰前置条件（condition）：调用 bot_heartbeat(peer_client="${peerParam}")，仅当 needs_attention == true 时触发执行并汇报，否则彻底静默不推送。`,
        `- 定时任务执行内容：若有 pending_directives 先执行自身定时增删改停并调用 patrol_directive_ack + bot_schedule_sync；直接复用 preflight_snapshots 执行到期 Bot 并调用 bot_record_run(..., memory_mode="append") 回写滚动时间线。`,
        `- 建好定时后，请立即调用 bot_schedule_sync(peer_client="${peerParam}", name="McpHome 总巡检", cadence="${cron}", status="active") 把定时信息同步回 McpHome${isGenericPeer ? '（请把 peer_client 替换为你当前所在平台名）' : ''}。`,
        `- 会话防污染约束：仅执行上述工具调用，最终回复不超过 2 行，勿展开解释（建议在新建临时会话执行，用完即可删除）。`,
      ].join('\n');
    }

    if (kind === 'extract') {
      return [
        `${mention} 请读取你当前账号下所有与 McpHome 相关的定时任务（名称、ID、频率、运行/暂停状态），并调用 bot_schedule_sync(peer_client="${peerParam}", schedules=[...]) 将完整列表同步回 McpHome${isGenericPeer ? '（请把 peer_client 替换为你当前所在平台名）' : ''}。`,
        `会话防污染约束：仅执行读取与同步工具，最终用 1~2 行列出已同步条数即可，不要展开说明。`,
      ].join('\n');
    }

    const lines =
      pending.length > 0
        ? pending.map(
            (d) =>
              `- [${d.id}] action=${d.action} target="${d.target_schedule || 'McpHome 总巡检'}"${d.cron ? ` cron="${d.cron}"` : ''}${d.reason ? ` reason="${d.reason}"` : ''}`
          )
        : ['- 当前无待执行指令，请先调用 bot_heartbeat() 检查并同步最新定时状态。'];

    return [
      `${mention} 请立即执行以下 McpHome 定时同步队列（不等待下次定时心跳）：`,
      ...lines,
      `执行完毕后：对每条指令调用 patrol_directive_ack(directive_id=..., status="acked")，并调用 bot_schedule_sync(peer_client="${peerParam}", ...) 回写最新定时状态。`,
      `会话防污染约束：仅执行上述操作，最终回复不超过 2 行，完成后可直接关闭此临时会话。`,
    ].join('\n');
  };

  const handleCopyPrompt = async (kind: PromptKind) => {
    const text = buildPrompt(kind);
    setPreviewKind(kind);
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制提示词！建议在 Web AI 新建临时会话粘贴执行（≤2 行静默回执，不污染日常对话）');
    } catch {
      message.info('已展开提示词预览，请手动复制');
    }
  };

  const handleQuickDirective = async (
    action: 'update_schedule' | 'pause_schedule' | 'resume_schedule' | 'delete_schedule',
    targetSchedule: string,
    cron?: string
  ) => {
    const key = `${action}:${targetSchedule}`;
    setEnqueueing(key);
    try {
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action,
          target_schedule: targetSchedule || 'McpHome 总巡检',
          cron: cron || '',
          trigger_description:
            action === 'update_schedule' ? syncState?.recommended_cadence || '' : '',
          reason: `在控制图快捷下发 ${action}`,
        }),
      });
      message.success(
        syncState?.loop_health === 'active'
          ? '已写入被动任务队列，对端下次心跳将静默执行并回执'
          : '已写入队列；对端当前未处于在线心跳，可点击「复制立即执行队列提示词」主动唤醒'
      );
      onRefresh();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '入队失败');
    } finally {
      setEnqueueing(null);
    }
  };

  const handleDeleteRemoteSchedule = async (id: string) => {
    try {
      await apiFetch(`/api/admin/bots/remote-schedules/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success(`已移除本地台账记录 ${id}`);
      onRefresh();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  const health = syncState?.loop_health || 'unbound';
  const healthTone =
    health === 'active'
      ? 'success'
      : health === 'paused' || health === 'stale'
        ? 'warning'
        : 'neutral';
  const healthLabel =
    health === 'active'
      ? '心跳在线'
      : health === 'paused'
        ? '对端已暂停'
        : health === 'stale'
          ? '心跳超时'
          : '尚未绑定';

  const pendingCount = Array.isArray(syncState?.pending_directives)
    ? syncState.pending_directives.length
    : 0;
  const remoteSchedules = Array.isArray(syncState?.remote_schedules)
    ? syncState.remote_schedules
    : [];
  const totalHeartbeats = syncState?.heartbeat_meta?.total_heartbeats ?? 0;
  const lastHeartbeatAt = syncState?.heartbeat_meta?.last_heartbeat_at ?? null;

  return (
    <Section
      title="Bot ↔ Web AI 对端双向控制图"
      description="不限 Gemini，只要对端 Web AI 支持定时任务（如 Gemini、ChatGPT Tasks、Claude 等）均可联动：对端仅需 1 个总心跳，本地托管 N 个 Bot。"
      actions={
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={onRefresh}>
          刷新状态
        </Button>
      }
    >
      <div className={styles.diagramShell}>
        {syncState?.deadlock_warning && (
          <div className={styles.warnBanner}>
            <span>
              检测到 {pendingCount} 条待执行指令，但对端定时器当前处于「{healthLabel}」状态，被动队列无法触达。请改用下方「复制立即执行队列提示词」在临时会话主动唤醒。
            </span>
            <Button
              size="small"
              type="primary"
              icon={<CopyOutlined />}
              onClick={() => void handleCopyPrompt('flush')}
            >
              一键复制唤醒提示词
            </Button>
          </div>
        )}

        <div className={styles.diagramGrid}>
          {/* 左侧：McpHome 本地 Bot 引擎 */}
          <div className={`${styles.nodeCard} ${styles.nodeCardAccent}`}>
            <div className={styles.nodeHeader}>
              <span className={styles.nodeTitle}>McpHome 本地引擎</span>
              <StatusChip tone={syncState && syncState.active_bot_count > 0 ? 'success' : 'neutral'}>
                {syncState ? `${syncState.active_bot_count}/${syncState.total_bot_count} 运行中` : '加载中'}
              </StatusChip>
            </div>
            <div className={styles.nodeMeta}>
              <span>
                最小冷却：{syncState?.min_cooldown_mins != null ? `${syncState.min_cooldown_mins} 分钟` : '无活跃 Bot'}
              </span>
              <span>推荐总心跳：{syncState?.recommended_cadence || '每小时一次'}</span>
              <span>待同步队列：{pendingCount} 条指令</span>
            </div>
          </div>

          {/* 中间：主动通道 + 被动通道 */}
          <div className={styles.channelsCol}>
            <div className={`${styles.channelBand} ${styles.channelActive}`}>
              <div className={styles.channelTop}>
                <span className={styles.channelLabel}>① 主动通道 · 复制提示词（冷启动 / 提取同步 / 唤醒）</span>
                <Tag color="green">临时会话 · 防污染</Tag>
              </div>
              <svg className={styles.arrowSvg} viewBox="0 0 280 16" preserveAspectRatio="none" aria-hidden="true">
                <line x1="6" y1="8" x2="266" y2="8" className={styles.arrowLineSuccess} />
                <polygon points="274,8 264,3 264,13" className={styles.arrowFillSuccess} />
              </svg>
              <div className={styles.channelDesc}>
                一键复制短指令到对端新建临时会话 → 建定时 / 提取对端定时回写 bot_schedule_sync → ≤2 行回复即关。
              </div>
            </div>

            <div
              className={`${styles.channelBand} ${
                syncState?.deadlock_warning ? styles.channelWarn : styles.channelPassive
              }`}
            >
              <div className={styles.channelTop}>
                <span className={styles.channelLabel}>② 被动通道 · 指令队列（日常改频 / 暂停 / 恢复 / 删除）</span>
                <Tag color={pendingCount > 0 ? 'orange' : 'blue'}>
                  {pendingCount > 0 ? `${pendingCount} 待拉取` : '队列空闲'}
                </Tag>
              </div>
              <svg className={styles.arrowSvg} viewBox="0 0 280 16" preserveAspectRatio="none" aria-hidden="true">
                <line
                  x1="14"
                  y1="8"
                  x2="274"
                  y2="8"
                  className={syncState?.deadlock_warning ? styles.arrowLineWarn : styles.arrowLineAccent}
                />
                <polygon
                  points="6,8 16,3 16,13"
                  className={syncState?.deadlock_warning ? styles.arrowFillWarn : styles.arrowFillAccent}
                />
              </svg>
              <div className={styles.channelDesc}>
                变更写入 schedule_directives → 对端下次后台心跳拉取 → 调原生定时工具生效 → ack + sync 静默闭环。
              </div>
            </div>
          </div>

          {/* 右侧：对端 Web AI 定时调度器 */}
          <div
            className={`${styles.nodeCard} ${
              health === 'active'
                ? styles.nodeCardSuccess
                : health === 'paused' || health === 'stale'
                  ? styles.nodeCardWarning
                  : ''
            }`}
          >
            <div className={styles.nodeHeader}>
              <span className={styles.nodeTitle}>对端 Web AI 定时器</span>
              <StatusChip tone={healthTone}>{healthLabel}</StatusChip>
            </div>
            <div className={styles.nodeMeta}>
              <span>已识别对端：{effectivePeer}</span>
              <span>已同步定时：{remoteSchedules.length} 个（累计心跳 {totalHeartbeats} 次）</span>
              <span>
                最近心跳：
                {lastHeartbeatAt
                  ? lastHeartbeatAt.slice(0, 19).replace('T', ' ')
                  : '尚未收到'}
              </span>
            </div>
          </div>
        </div>

        {/* 底部 Loop 闭环说明 */}
        <div className={styles.loopBar}>
          <span>③ 定时 Loop 闭环（后台独立槽，不污染日常对话）：</span>
          <div className={styles.loopSteps}>
            <span className={styles.loopStep}>对端定时触发</span>
            <span>→</span>
            <span className={styles.loopStep}>bot_heartbeat</span>
            <span>→</span>
            <span className={styles.loopStep}>先消化 pending_directives</span>
            <span>→</span>
            <span className={styles.loopStep}>按冷却+watermark 巡检 due_bots</span>
            <span>→</span>
            <span className={styles.loopStep}>无事静默 / 异常 ask_user</span>
            <span>→</span>
            <span className={styles.loopStep}>bot_record_run</span>
          </div>
        </div>

        {/* 主动通道：一键复制提示词 */}
        <div className={styles.promptBar}>
          <div className={styles.promptControls}>
            <div className="mb-row-wrap">
              <Select
                size="small"
                className={styles.peerInput}
                value={peerClient}
                onChange={setPeerClient}
                options={PEER_OPTIONS}
              />
              <Tooltip title="复制提示词开头的 MCP 调用前缀，可按你的客户端配置修改">
                <Input
                  size="small"
                  className={styles.mentionInput}
                  value={mcpMention}
                  onChange={(e) => setMcpMention(e.target.value)}
                  placeholder="@McpHome"
                />
              </Tooltip>
            </div>
            <div className="mb-row-wrap">
              <Button
                size="small"
                type="primary"
                icon={<ThunderboltOutlined />}
                onClick={() => void handleCopyPrompt('bootstrap')}
              >
                复制「创建总心跳」提示词
              </Button>
              <Button
                size="small"
                icon={<SyncOutlined />}
                onClick={() => void handleCopyPrompt('extract')}
              >
                复制「提取并同步对端定时」
              </Button>
              <Button
                size="small"
                icon={<CopyOutlined />}
                onClick={() => void handleCopyPrompt('flush')}
              >
                复制「立即执行队列{pendingCount > 0 ? ` (${pendingCount})` : ''}」
              </Button>
            </div>
          </div>

          {previewKind && (
            <div className="mb-stack-4">
              <div className="mb-row-between">
                <span className="mb-text-xs mb-muted">
                  提示词预览（建议粘贴到对端 Web AI 新建的临时会话，执行完可直接删除该会话，避免污染工作对话）：
                </span>
                <Button size="small" type="link" onClick={() => setPreviewKind(null)}>
                  收起预览
                </Button>
              </div>
              <pre className={styles.promptPreview}>{buildPrompt(previewKind)}</pre>
            </div>
          )}
        </div>

        {/* 已同步的对端定时任务台账 */}
        <div className={styles.scheduleList}>
          <div className="mb-row-between">
            <span className="mb-text-xs mb-muted">
              已同步的对端定时台账（由对端调用 bot_schedule_sync 自动回写，可一键入队改频 / 启停 / 删除）：
            </span>
          </div>
          {remoteSchedules.length === 0 ? (
            <div className="mb-text-xs mb-muted">
              暂无已同步的对端定时记录。首次使用时点击上方「复制『创建总心跳』提示词」或「复制『提取并同步对端定时』」粘贴到任意带定时器的 Web AI 即可自动建立台账。
            </div>
          ) : (
            remoteSchedules.map((sch) => (
              <div key={sch.id} className={styles.scheduleRow}>
                <div className="mb-row-wrap">
                  <Tag>{sch.id}</Tag>
                  <Tag color="geekblue">{sch.peer_client}</Tag>
                  <strong>{sch.name}</strong>
                  {sch.cadence && <Tag color="purple">{sch.cadence}</Tag>}
                  <StatusChip
                    tone={
                      sch.status === 'active'
                        ? 'success'
                        : sch.status === 'paused'
                          ? 'warning'
                          : 'neutral'
                    }
                  >
                    {sch.status === 'active'
                      ? '运行中'
                      : sch.status === 'paused'
                        ? '已暂停'
                        : sch.status === 'deleted'
                          ? '已删除'
                          : sch.status}
                  </StatusChip>
                  <span className="mb-text-xs mb-muted">
                    同步于 {sch.last_synced_at.slice(0, 19).replace('T', ' ')}
                  </span>
                </div>
                <div className="mb-row-wrap">
                  <Button
                    size="small"
                    loading={enqueueing === `update_schedule:${sch.name}`}
                    onClick={() =>
                      void handleQuickDirective(
                        'update_schedule',
                        sch.name,
                        syncState?.recommended_cron || '0 * * * *'
                      )
                    }
                  >
                    同步推荐频率
                  </Button>
                  <Button
                    size="small"
                    icon={sch.status === 'active' ? <PauseCircleOutlined /> : <PlayCircleOutlined />}
                    loading={
                      enqueueing ===
                      `${sch.status === 'active' ? 'pause_schedule' : 'resume_schedule'}:${sch.name}`
                    }
                    onClick={() =>
                      void handleQuickDirective(
                        sch.status === 'active' ? 'pause_schedule' : 'resume_schedule',
                        sch.name
                      )
                    }
                  >
                    {sch.status === 'active' ? '入队暂停' : '入队恢复'}
                  </Button>
                  <Popconfirm
                    title={`确认入队指令让对端删除定时「${sch.name}」？`}
                    onConfirm={() => void handleQuickDirective('delete_schedule', sch.name)}
                  >
                    <Button size="small" danger>
                      入队删除
                    </Button>
                  </Popconfirm>
                  <Popconfirm
                    title={`仅从本地台账移除 ${sch.id}（不影响对端）？`}
                    onConfirm={() => void handleDeleteRemoteSchedule(sch.id)}
                  >
                    <Button size="small" icon={<DeleteOutlined />} />
                  </Popconfirm>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </Section>
  );
}
