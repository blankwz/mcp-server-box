import { useMemo, useState } from 'react';
import { Button, Modal, Popconfirm, message } from 'antd';
import {
  DownOutlined,
  EditOutlined,
  EyeOutlined,
  InfoCircleOutlined,
  PlayCircleOutlined,
  RollbackOutlined,
  StopOutlined,
  UpOutlined,
} from '@ant-design/icons';
import { AuditRecord, SnapshotItem, apiFetch } from '../../api';
import { EmptyState, ListSkeleton, StatusChip } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import {
  TOOL_VERB_MAP,
  extractTargetFromArgs,
  parseBlockedReason,
} from '../../utils/terminology';
import {
  ListRow,
  ListRowTone,
  StickyDayGroup,
  formatTimelineDay,
  formatTimelineHM,
} from './ListRow';
import styles from './audit.module.css';

export type TimelineEntry =
  | {
      kind: 'audit';
      key: string;
      timestamp: string;
      record: AuditRecord;
    }
  | {
      kind: 'snapshot_batch';
      key: string;
      timestamp: string;
      batchId: string;
      tokenName: string;
      workspace: string;
      items: SnapshotItem[];
    };

export interface ActivityTimelineProps {
  entries: TimelineEntry[];
  loading: boolean;
  hasActiveFilters?: boolean;
  selectedKey?: string | null;
  onResetFilters?: () => void;
  onSelectAudit: (record: AuditRecord) => void;
  onOpenDiff: (snapshotId: number) => void;
  onUndoSingle: (snapshotId: number, relPath: string) => Promise<void>;
  onUndoBatch: (batchId: string) => Promise<void>;
  onRefresh: () => void;
}

export function ActivityTimeline({
  entries,
  loading,
  hasActiveFilters = false,
  selectedKey,
  onResetFilters,
  onSelectAudit,
  onOpenDiff,
  onUndoSingle,
  onUndoBatch,
  onRefresh,
}: ActivityTimelineProps) {
  const { navigate, setGlobalWriteMode, resumeAllAI } = useNavigation();
  const [expandedBatches, setExpandedBatches] = useState<Record<string, boolean>>({});
  const [expandedBlocked, setExpandedBlocked] = useState<Record<number, boolean>>({});
  const [fixingId, setFixingId] = useState<number | null>(null);
  const [undoingKey, setUndoingKey] = useState<string | null>(null);

  const groupedByDay = useMemo(() => {
    const groups: { day: string; items: TimelineEntry[] }[] = [];
    const map = new Map<string, TimelineEntry[]>();
    for (const entry of entries) {
      const day = formatTimelineDay(entry.timestamp);
      let arr = map.get(day);
      if (!arr) {
        arr = [];
        map.set(day, arr);
        groups.push({ day, items: arr });
      }
      arr.push(entry);
    }
    return groups;
  }, [entries]);

  const handleApplyFix = async (record: AuditRecord) => {
    const diag = parseBlockedReason(record);
    setFixingId(record.id);
    try {
      if (diag.actionType === 'resume_ai') {
        await resumeAllAI();
        onRefresh();
      } else if (diag.actionType === 'enable_global') {
        await setGlobalWriteMode('readwrite');
        onRefresh();
      } else if (diag.actionType === 'enable_folder_rw' && diag.folderName) {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(diag.folderName)}`, {
          method: 'PUT',
          body: JSON.stringify({ permission: 'RW' }),
        });
        message.success(`已将文件夹 ${diag.folderName} 改为可修改`);
        onRefresh();
      } else if (diag.actionType === 'open_policy_exec') {
        navigate('policies', { focus: 'policy-group-exec' });
      } else {
        navigate('policies', { focus: 'policy-group-write' });
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    } finally {
      setFixingId(null);
    }
  };

  const confirmBatchUndo = (batchId: string, items: SnapshotItem[]) => {
    Modal.confirm({
      title: `撤销这 ${items.length} 个文件的改动`,
      okText: '全部撤销',
      okButtonProps: { danger: true },
      cancelText: '取消',
      content: (
        <div className="mb-stack-8">
          <div className="mb-text-sm mb-muted">以下文件将恢复到 AI 修改之前的状态：</div>
          <ul className={`mb-mono mb-text-xs ${styles.batchUndoList}`}>
            {items.map((it) => (
              <li key={it.id}>
                {it.workspace} / {it.rel_path}
              </li>
            ))}
          </ul>
        </div>
      ),
      onOk: () => onUndoBatch(batchId),
    });
  };

  if (loading && entries.length === 0) {
    return <ListSkeleton rows={6} />;
  }

  if (entries.length === 0) {
    if (hasActiveFilters) {
      return (
        <EmptyState
          title="当前筛选条件下没有匹配记录"
          description="尝试放宽时间范围、清空搜索词或重置筛选条件。"
          action={onResetFilters ? <Button onClick={onResetFilters}>清空筛选</Button> : undefined}
        />
      );
    }
    return (
      <EmptyState
        title="AI 还没有做过任何事"
        description="连接成功后，AI 的每一次查看、修改和命令运行都会显示在这里。"
        action={<Button onClick={() => navigate('connections')}>连接新的 AI</Button>}
      />
    );
  }

  return (
    <div>
      {groupedByDay.map((group) => (
        <StickyDayGroup key={group.day} day={group.day}>
          {group.items.map((entry) => {
            if (entry.kind === 'snapshot_batch') {
              const isMulti = entry.items.length > 1;
              const pendingItems = entry.items.filter((i) => !i.rolled_back);
              const expanded = !!expandedBatches[entry.batchId];
              const single = entry.items[0];

              return (
                <ListRow
                  key={entry.key}
                  selected={selectedKey === entry.key}
                  icon={<EditOutlined />}
                  tone="accent"
                  time={formatTimelineHM(entry.timestamp)}
                  sentence={
                    <span className="mb-row-wrap">
                      <button
                        type="button"
                        className={styles.inlineLink}
                        onClick={() => navigate('connections', { conn: entry.tokenName })}
                      >
                        {entry.tokenName}
                      </button>
                      {isMulti ? (
                        <span>
                          修改了 <strong>{entry.items.length}</strong> 个文件
                        </span>
                      ) : (
                        <span>
                          {single.operation === 'delete' ? '删除了' : '修改了'}{' '}
                          <button
                            type="button"
                            className={styles.inlineLink}
                            onClick={() => navigate('folders', { folder: single.workspace })}
                          >
                            {single.workspace}
                          </button>{' '}
                          / <code className="mb-mono mb-text-xs">{single.rel_path}</code>
                        </span>
                      )}
                      {pendingItems.length === 0 && <StatusChip tone="neutral">已撤销</StatusChip>}
                    </span>
                  }
                  actions={
                    isMulti ? (
                      <>
                        <Button
                          size="small"
                          type="text"
                          icon={expanded ? <UpOutlined /> : <DownOutlined />}
                          onClick={() =>
                            setExpandedBatches((prev) => ({
                              ...prev,
                              [entry.batchId]: !prev[entry.batchId],
                            }))
                          }
                        >
                          {expanded ? '收起' : '展开'}
                        </Button>
                        {pendingItems.length > 0 && (
                          <Button
                            size="small"
                            icon={<RollbackOutlined />}
                            onClick={() => confirmBatchUndo(entry.batchId, pendingItems)}
                          >
                            全部撤销
                          </Button>
                        )}
                      </>
                    ) : (
                      <>
                        <Button size="small" type="link" onClick={() => onOpenDiff(single.id)}>
                          查看改动
                        </Button>
                        {!single.rolled_back && (
                          <Popconfirm
                            title={`确认撤销对 ${single.rel_path} 的改动？`}
                            description="撤销后将恢复该次修改前的内容。"
                            okText="确认撤销"
                            okButtonProps={{ danger: true }}
                            cancelText="取消"
                            onConfirm={async () => {
                              setUndoingKey(`s:${single.id}`);
                              try {
                                await onUndoSingle(single.id, single.rel_path);
                              } finally {
                                setUndoingKey(null);
                              }
                            }}
                          >
                            <Button
                              size="small"
                              icon={<RollbackOutlined />}
                              loading={undoingKey === `s:${single.id}`}
                            >
                              撤销
                            </Button>
                          </Popconfirm>
                        )}
                      </>
                    )
                  }
                >
                  {isMulti && expanded && (
                    <div className={styles.expandedBox} onClick={(e) => e.stopPropagation()}>
                      {entry.items.map((item) => (
                        <div key={item.id} className={styles.batchItemRow}>
                          <div className="mb-row-wrap">
                            <span className="mb-text-xs mb-muted">{item.workspace}</span>
                            <code className="mb-mono mb-text-xs">{item.rel_path}</code>
                            {item.rolled_back && <StatusChip tone="neutral">已撤销</StatusChip>}
                          </div>
                          <div className="mb-row">
                            <Button size="small" type="link" onClick={() => onOpenDiff(item.id)}>
                              查看改动
                            </Button>
                            {!item.rolled_back && (
                              <Popconfirm
                                title={`确认撤销对 ${item.rel_path} 的改动？`}
                                okText="确认撤销"
                                okButtonProps={{ danger: true }}
                                cancelText="取消"
                                onConfirm={async () => {
                                  setUndoingKey(`s:${item.id}`);
                                  try {
                                    await onUndoSingle(item.id, item.rel_path);
                                  } finally {
                                    setUndoingKey(null);
                                  }
                                }}
                              >
                                <Button size="small" loading={undoingKey === `s:${item.id}`}>
                                  撤销
                                </Button>
                              </Popconfirm>
                            )}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </ListRow>
              );
            }

            const rec = entry.record;
            const meta = TOOL_VERB_MAP[rec.tool_name] || {
              verb: `调用了 ${rec.tool_name}`,
              category: 'system',
            };
            const target = extractTargetFromArgs(rec.args_summary);
            const isOAuthProbe =
              rec.status === 'challenge' ||
              (rec.tool_name === 'mcp_http_auth' &&
                (rec.error_message || '').includes('missing Bearer token'));
            const isBlocked = !isOAuthProbe && rec.status === 'blocked';
            const isError = rec.status === 'error';
            const showWhy = !!expandedBlocked[rec.id];
            const diag = isBlocked ? parseBlockedReason(rec) : null;

            const icon = isOAuthProbe ? (
              <InfoCircleOutlined />
            ) : isBlocked ? (
              <StopOutlined />
            ) : meta.category === 'write' ? (
              <EditOutlined />
            ) : meta.category === 'exec' ? (
              <PlayCircleOutlined />
            ) : (
              <EyeOutlined />
            );

            const tone: ListRowTone = isOAuthProbe
              ? 'neutral'
              : isBlocked
                ? 'danger'
                : meta.category === 'write'
                  ? 'accent'
                  : meta.category === 'exec'
                    ? 'warning'
                    : 'neutral';

            return (
              <ListRow
                key={entry.key}
                selected={selectedKey === entry.key}
                icon={icon}
                tone={tone}
                onClick={() => onSelectAudit(rec)}
                time={`${rec.duration_ms}ms · ${formatTimelineHM(rec.timestamp)}`}
                sentence={
                  isOAuthProbe ? (
                    <span className="mb-muted">
                      客户端发起了 OAuth 授权探测 <code className="mb-mono mb-text-xs">/mcp</code>
                      （已引导授权）
                    </span>
                  ) : (
                    <span>
                      <button
                        type="button"
                        className={styles.inlineLink}
                        onClick={(e) => {
                          e.stopPropagation();
                          navigate('connections', { conn: rec.token_name });
                        }}
                      >
                        {rec.token_name}
                      </button>{' '}
                      {isBlocked ? '尝试' : ''}
                      {meta.verb}
                      {rec.workspace && (
                        <>
                          {' '}
                          <button
                            type="button"
                            className={styles.inlineLink}
                            onClick={(e) => {
                              e.stopPropagation();
                              navigate('folders', { folder: rec.workspace });
                            }}
                          >
                            {rec.workspace}
                          </button>
                        </>
                      )}
                      {target && (
                        <>
                          {rec.workspace ? ' / ' : ' '}
                          <code className="mb-mono mb-text-xs mb-muted">{target}</code>
                        </>
                      )}
                      {isBlocked && <span className="mb-danger">，被拦下</span>}
                      {isError && <span className="mb-warning">，执行出错</span>}
                    </span>
                  )
                }
                actions={
                  isBlocked ? (
                    <Button
                      size="small"
                      type="link"
                      icon={<InfoCircleOutlined />}
                      onClick={() =>
                        setExpandedBlocked((prev) => ({ ...prev, [rec.id]: !prev[rec.id] }))
                      }
                    >
                      {showWhy ? '收起原因' : '为什么？'}
                    </Button>
                  ) : undefined
                }
              >
                {isBlocked && showWhy && diag && (
                  <div className={styles.expandedDanger} onClick={(e) => e.stopPropagation()}>
                    <div className="mb-stack-4">
                      <div className="mb-text-sm mb-fw-500 mb-danger">{diag.headline}</div>
                      {diag.detail && diag.detail !== diag.headline && (
                        <div className="mb-text-xs mb-muted">{diag.detail}</div>
                      )}
                    </div>
                    <Button
                      size="small"
                      loading={fixingId === rec.id}
                      onClick={() => void handleApplyFix(rec)}
                    >
                      {diag.actionLabel}
                    </Button>
                  </div>
                )}
              </ListRow>
            );
          })}
        </StickyDayGroup>
      ))}
    </div>
  );
}
