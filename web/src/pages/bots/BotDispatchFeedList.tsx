import type { RefObject } from 'react';
import { Button, Input, Popconfirm, Tag, Tooltip } from 'antd';
import {
  ClockCircleOutlined,
  CodeOutlined,
  ExportOutlined,
  RedoOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import { isSafeNavigableUrl } from '../../api';
import { RelativeTime, StatusChip } from '../../components/ui';
import {
  SIMPLE_TEMPLATE_COPY,
  type BotBlueprintItem,
  type BotTemplateItem,
  type CliWorkerItem,
} from './botFactoryTypes';
import {
  formatDurationMs,
  getDispatchStatusMeta,
  type GroupedBotDispatch,
} from './BotDispatchDetailDrawer';
import styles from './BotChatroomWorkspace.module.css';

function formatShortClock(iso: string): string {
  const ms = Date.parse(iso);
  if (!Number.isFinite(ms)) return '--:--';
  const dt = new Date(ms);
  const hh = String(dt.getHours()).padStart(2, '0');
  const mm = String(dt.getMinutes()).padStart(2, '0');
  const ss = String(dt.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

function formatWaitDuration(createdAt: string, nowTick: number): string {
  const secs = Math.max(0, Math.floor((nowTick - (Date.parse(createdAt) || nowTick)) / 1000));
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `${mins}m ${rem}s`;
}

export interface BotDispatchFeedListProps {
  feedRef: RefObject<HTMLDivElement>;
  viewMode: 'project' | 'bot';
  feedFilter: 'all' | 'messages' | 'workers';
  statusFilter: 'all' | 'active' | 'done' | 'failed';
  feedQuery: string;
  nowTick: number;
  resendingId: string | null;
  currentWsLabel: string;
  activeBotInBotMode: BotBlueprintItem | null;
  activePresetInBotMode: BotTemplateItem | null;
  groupedDispatches: GroupedBotDispatch[];
  filteredDispatches: GroupedBotDispatch[];
  dispatchStatusCounts: { all: number; active: number; done: number; failed: number };
  roomWorkers: CliWorkerItem[];
  onChangeStatusFilter: (next: 'all' | 'active' | 'done' | 'failed') => void;
  onChangeFeedQuery: (q: string) => void;
  onSelectDetail: (dispatchId: string) => void;
  onOpenTaskDrawer: (ws: string, taskId: string) => void;
  onFillEdit: (d: GroupedBotDispatch) => void;
  onResendDispatch: (d: GroupedBotDispatch) => void;
  onFollowUpTask: (taskId: string, ws: string) => void;
  onCancelDispatch: (dispatchId: string, force: boolean) => void;
}

export function BotDispatchFeedList({
  feedRef,
  viewMode,
  feedFilter,
  statusFilter,
  feedQuery,
  nowTick,
  resendingId,
  currentWsLabel,
  activeBotInBotMode,
  activePresetInBotMode,
  groupedDispatches,
  filteredDispatches,
  dispatchStatusCounts,
  roomWorkers,
  onChangeStatusFilter,
  onChangeFeedQuery,
  onSelectDetail,
  onOpenTaskDrawer,
  onFillEdit,
  onResendDispatch,
  onFollowUpTask,
  onCancelDispatch,
}: BotDispatchFeedListProps) {
  const showDispatches = viewMode === 'bot' || feedFilter !== 'workers';
  const showWorkers = viewMode === 'project' && feedFilter !== 'messages';
  const visibleDispatches = showDispatches ? filteredDispatches : [];
  const visibleWorkers = showWorkers ? roomWorkers : [];

  return (
    <>
      {groupedDispatches.length > 0 && (
        <div className={styles.feedFilterBar}>
          <div className={styles.filterPills}>
            {(
              [
                { key: 'all', label: `全部 ${dispatchStatusCounts.all}` },
                { key: 'active', label: `进行中 ${dispatchStatusCounts.active}` },
                { key: 'done', label: `已完成 ${dispatchStatusCounts.done}` },
                { key: 'failed', label: `失败/取消 ${dispatchStatusCounts.failed}` },
              ] as const
            ).map((item) => (
              <button
                key={item.key}
                type="button"
                className={`${styles.filterPill} ${
                  statusFilter === item.key ? styles.filterPillActive : ''
                }`}
                onClick={() => onChangeStatusFilter(item.key)}
              >
                {item.label}
              </button>
            ))}
          </div>
          <Input
            size="small"
            allowClear
            className={styles.feedSearchInput}
            prefix={<SearchOutlined className="mb-muted" />}
            value={feedQuery}
            onChange={(e) => onChangeFeedQuery(e.target.value)}
            placeholder="搜单号 / 任务 / 内容..."
          />
        </div>
      )}

      <div className={styles.feed} ref={feedRef}>
        {visibleDispatches.length === 0 && visibleWorkers.length === 0 ? (
          <div className={styles.emptyFeed}>
            {groupedDispatches.length > 0 && (statusFilter !== 'all' || Boolean(feedQuery.trim())) ? (
              <>
                当前筛选条件下无匹配派单记录。
                <div className={styles.mt8}>
                  <Button
                    size="small"
                    onClick={() => {
                      onChangeStatusFilter('all');
                      onChangeFeedQuery('');
                    }}
                  >
                    重置筛选
                  </Button>
                </div>
              </>
            ) : viewMode === 'bot' ? (
              <>
                这里是「
                {activeBotInBotMode?.name ||
                  (activePresetInBotMode
                    ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title ||
                      activePresetInBotMode.name
                    : '流程 Bot')}
                」的任务列表。
                <br />
                点右上角「复制接单口令」在 Gemini 绑定 1 次，之后在下方选项目（支持多选批量派单）或输入要求回车即可。
              </>
            ) : (
              <>
                「{currentWsLabel}」暂无派单记录。
                <br />
                在下方选择 Bot 并输入任务回车，每次派单以单行卡片展示，悬停状态看全流程，点击查看详情与文件 Diff。
              </>
            )}
          </div>
        ) : (
          <div className={styles.dispatchList}>
            {visibleDispatches.map((d) => {
              const statusMeta = getDispatchStatusMeta(d.latestStatus);
              const isWaiting = d.latestStatus === 'pending' || d.latestStatus === 'mail_sent';
              const isRunning = d.latestStatus === 'received' || d.latestStatus === 'working';
              const isTerminal =
                d.latestStatus === 'done' ||
                d.latestStatus === 'failed' ||
                d.latestStatus === 'cancelled';
              const canCancel = isWaiting || d.latestStatus === 'queued';
              const startMs = Date.parse(d.createdAt);
              const elapsedText = Number.isFinite(startMs)
                ? formatDurationMs(
                    (isTerminal ? Date.parse(d.updatedAt) || nowTick : nowTick) - startMs
                  )
                : '';
              const primaryLabel =
                viewMode === 'bot'
                  ? !d.workspace || d.workspace === '__global__'
                    ? '全局主机'
                    : d.workspace
                  : d.botName || d.botId || '项目 Bot';
              const tooltipContent = (
                <div className={styles.tooltipTimeline}>
                  {d.events.map((ev) => {
                    const evMeta = getDispatchStatusMeta(ev.stage);
                    return (
                      <div key={ev.id} className={styles.tooltipStep}>
                        <span className={styles.tooltipStepTime}>
                          {formatShortClock(ev.created_at)}
                        </span>
                        <span className={styles.tooltipStepLabel}>{evMeta.label}</span>
                        {ev.content && (
                          <span className={styles.tooltipStepText}>{ev.content}</span>
                        )}
                      </div>
                    );
                  })}
                  {d.latestStatus === 'cancelled' &&
                    !d.events.some((e) => e.stage === 'cancelled') && (
                      <div className={styles.tooltipStep}>
                        <span className={styles.tooltipStepTime}>
                          {formatShortClock(d.updatedAt)}
                        </span>
                        <span className={styles.tooltipStepLabel}>已取消</span>
                      </div>
                    )}
                </div>
              );
              return (
                <div
                  key={d.dispatchId}
                  className={styles.dispatchRow}
                  onClick={() => onSelectDetail(d.dispatchId)}
                >
                  <div className={styles.dispatchMain}>
                    <div className={styles.dispatchTopLine}>
                      <span className={styles.dispatchProject} title={primaryLabel}>
                        {primaryLabel}
                      </span>
                      <span className={styles.monoId}>{d.dispatchId}</span>
                      {d.parentDispatchId && (
                        <Tag
                          className={`mb-mono ${styles.tagCompact}`}
                          title={`由主任务 ${d.parentDispatchId} 委派`}
                        >
                          子任务 ← {d.parentDispatchId}
                        </Tag>
                      )}
                      {d.taskId && d.workspace && d.workspace !== '__global__' && (
                        <Tag
                          className={`mb-mono ${styles.tagCompactClickable}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            onOpenTaskDrawer(d.workspace, d.taskId);
                          }}
                        >
                          {d.taskId}
                        </Tag>
                      )}
                      <Tooltip title={tooltipContent} placement="topLeft">
                        <span
                          className={styles.inlineCenter}
                          onClick={(e) => e.stopPropagation()}
                        >
                          <StatusChip tone={statusMeta.tone} dot>
                            {isWaiting
                              ? `${statusMeta.label} · ${formatWaitDuration(d.createdAt, nowTick)}`
                              : isRunning && elapsedText
                                ? `${statusMeta.label} · ${elapsedText}`
                                : statusMeta.label}
                          </StatusChip>
                        </span>
                      </Tooltip>
                      {isTerminal && elapsedText && (
                        <span className={`${styles.monoId} ${styles.elapsedBadge}`} title="总耗时">
                          <ClockCircleOutlined className={styles.iconXs} />
                          {elapsedText}
                        </span>
                      )}
                      <span className={styles.monoId}>
                        <RelativeTime value={d.updatedAt} />
                      </span>
                    </div>
                    <div className={styles.dispatchSummary} title={d.latestSummary}>
                      {d.latestSummary || d.promptContent}
                    </div>
                  </div>
                  <div className={styles.dispatchActions} onClick={(e) => e.stopPropagation()}>
                    <Button size="small" type="text" onClick={() => onSelectDetail(d.dispatchId)}>
                      详情
                    </Button>
                    <Button
                      size="small"
                      type="text"
                      title="将原指令填入输入框修改后重发"
                      onClick={() => onFillEdit(d)}
                    >
                      改词
                    </Button>
                    <Button
                      size="small"
                      type="text"
                      icon={<RedoOutlined />}
                      loading={resendingId === d.dispatchId}
                      title={isWaiting ? '重新发送唤醒邮件' : '用相同指令重新派单'}
                      onClick={() => onResendDispatch(d)}
                    >
                      重发
                    </Button>
                    {d.taskId && d.workspace && d.workspace !== '__global__' && (
                      <Button
                        size="small"
                        type="text"
                        onClick={() => onFollowUpTask(d.taskId, d.workspace)}
                      >
                        追问
                      </Button>
                    )}
                    {canCancel && (
                      <Popconfirm
                        title={`确认取消待执行任务 ${d.dispatchId}？`}
                        okText="取消任务"
                        cancelText="保留"
                        onConfirm={() => onCancelDispatch(d.dispatchId, false)}
                      >
                        <Button size="small" type="text" danger>
                          取消
                        </Button>
                      </Popconfirm>
                    )}
                    {isRunning && (
                      <Popconfirm
                        title={`强制终止卡住的任务 ${d.dispatchId}？`}
                        description="将释放该项目并发锁并自动启动下一条排队任务。"
                        okText="强制终止"
                        okButtonProps={{ danger: true }}
                        cancelText="保留"
                        onConfirm={() => onCancelDispatch(d.dispatchId, true)}
                      >
                        <Button size="small" type="text" danger>
                          强停
                        </Button>
                      </Popconfirm>
                    )}
                  </div>
                </div>
              );
            })}
            {visibleWorkers.map((w) => {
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
                    ? '编码中'
                    : '编码失败';
              return (
                <div
                  key={`w-${w.id}`}
                  className={`${styles.dispatchRow} ${styles.cursorDefault}`}
                >
                  <div className={styles.dispatchMain}>
                    <div className={styles.dispatchTopLine}>
                      <CodeOutlined />
                      <span className={styles.dispatchProject}>{w.engine}</span>
                      <Tag className={`mb-mono ${styles.tagFlush}`}>{w.id}</Tag>
                      <StatusChip tone={workerTone} dot>
                        {workerLabel}
                      </StatusChip>
                      {w.branch && <Tag className={styles.tagFlush}>{w.branch}</Tag>}
                      <RelativeTime value={w.created_at} />
                    </div>
                    <div className={styles.dispatchSummary} title={w.prompt}>
                      {w.prompt}
                    </div>
                  </div>
                  {w.preview_url && (
                    <div className={styles.dispatchActions}>
                      <Button
                        size="small"
                        type="link"
                        icon={<ExportOutlined />}
                        href={isSafeNavigableUrl(w.preview_url) ? w.preview_url : undefined}
                        target="_blank"
                        rel="noopener noreferrer"
                      >
                        预览
                      </Button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </>
  );
}
