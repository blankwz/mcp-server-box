import React, { useMemo, useState } from 'react';
import { Button, Modal, Popconfirm, Skeleton, Space, Tag, message } from 'antd';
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
import { EmptyState, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import {
  TOOL_VERB_MAP,
  extractTargetFromArgs,
  parseBlockedReason,
} from '../../utils/terminology';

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

function getDayLabel(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '更早';
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((startOfToday - startOfDay) / 86400000);
  if (diffDays === 0) return '今天';
  if (diffDays === 1) return '昨天';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function getTimeHHMM(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '--:--';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export interface ActivityTimelineProps {
  entries: TimelineEntry[];
  loading: boolean;
  hasActiveFilters?: boolean;
  onResetFilters?: () => void;
  onSelectAudit: (record: AuditRecord) => void;
  onOpenDiff: (snapshotId: number) => void;
  onUndoSingle: (snapshotId: number, relPath: string) => Promise<void>;
  onUndoBatch: (batchId: string) => Promise<void>;
  onRefresh: () => void;
}

export const ActivityTimeline: React.FC<ActivityTimelineProps> = ({
  entries,
  loading,
  hasActiveFilters = false,
  onResetFilters,
  onSelectAudit,
  onOpenDiff,
  onUndoSingle,
  onUndoBatch,
  onRefresh,
}) => {
  const { navigate, setGlobalWriteMode, resumeAllAI } = useNavigation();
  const [expandedBatches, setExpandedBatches] = useState<Record<string, boolean>>({});
  const [expandedBlocked, setExpandedBlocked] = useState<Record<number, boolean>>({});
  const [fixingId, setFixingId] = useState<number | null>(null);
  const [undoingKey, setUndoingKey] = useState<string | null>(null);

  const groupedByDay = useMemo(() => {
    const groups: { day: string; items: TimelineEntry[] }[] = [];
    const map = new Map<string, TimelineEntry[]>();
    for (const entry of entries) {
      const day = getDayLabel(entry.timestamp);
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
    } catch (e: any) {
      message.error(e.message);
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
        <div style={{ marginTop: 8 }}>
          <div className="text-13 text-secondary" style={{ marginBottom: 8 }}>
            以下文件将恢复到 AI 修改之前的状态：
          </div>
          <ul className="font-mono text-12" style={{ maxHeight: 200, overflowY: 'auto', paddingLeft: 18 }}>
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
    return <Skeleton active paragraph={{ rows: 8 }} />;
  }

  if (entries.length === 0) {
    if (hasActiveFilters) {
      return (
        <EmptyState
          title="当前筛选条件下没有匹配记录"
          description="尝试放宽时间范围、清空搜索词或重置筛选条件。"
          action={
            onResetFilters ? (
              <Button onClick={onResetFilters}>重置筛选</Button>
            ) : undefined
          }
        />
      );
    }
    return (
      <EmptyState
        title="AI 还没有做过任何事"
        description="连接成功后，AI 的每一次查看、修改和命令运行都会显示在这里。"
        action={
          <Button type="primary" onClick={() => navigate('connections')}>
            连接新的 AI
          </Button>
        }
      />
    );
  }

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      {groupedByDay.map((group) => (
        <div key={group.day}>
          <div className="timeline-day-header">{group.day}</div>
          <div>
            {group.items.map((entry) => {
              if (entry.kind === 'snapshot_batch') {
                const isMulti = entry.items.length > 1;
                const pendingItems = entry.items.filter((i) => !i.rolled_back);
                const expanded = !!expandedBatches[entry.batchId];
                const single = entry.items[0];

                return (
                  <div key={entry.key} className="timeline-row" style={{ flexDirection: 'column', gap: 8 }}>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        width: '100%',
                        gap: 12,
                        flexWrap: 'wrap',
                      }}
                    >
                      <Space size={10} wrap>
                        <span className="font-mono text-12 text-tertiary">{getTimeHHMM(entry.timestamp)}</span>
                        <EditOutlined className="text-accent" />
                        <span className="text-13 text-primary">
                          <Button
                            type="link"
                            size="small"
                            style={{ padding: 0, height: 'auto' }}
                            onClick={() => navigate('connections', { conn: entry.tokenName })}
                          >
                            {entry.tokenName}
                          </Button>{' '}
                          {isMulti ? (
                            <>
                              修改了 <strong>{entry.items.length}</strong> 个文件
                            </>
                          ) : (
                            <>
                              {single.operation === 'delete' ? '删除了' : '修改了'}{' '}
                              <Button
                                type="link"
                                size="small"
                                style={{ padding: 0, height: 'auto' }}
                                onClick={() => navigate('folders', { folder: single.workspace })}
                              >
                                {single.workspace}
                              </Button>{' '}
                              / <code className="font-mono text-12">{single.rel_path}</code>
                            </>
                          )}
                        </span>
                        {pendingItems.length === 0 && (
                          <StatusDot status="idle" label="已撤销" muted />
                        )}
                      </Space>

                      <Space size={6}>
                        {isMulti ? (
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
                                description="撤销后将恢复该次修改前的内容，当前内容无法再通过界面还原。"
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
                        )}
                      </Space>
                    </div>

                    {isMulti && expanded && (
                      <div
                        className="surface-subtle"
                        style={{ width: '100%', display: 'flex', flexDirection: 'column', gap: 8 }}
                      >
                        {entry.items.map((item) => (
                          <div
                            key={item.id}
                            style={{
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'space-between',
                              gap: 8,
                              flexWrap: 'wrap',
                            }}
                          >
                            <Space size={8}>
                              <span className="text-12 text-secondary">{item.workspace}</span>
                              <code className="font-mono text-12 text-primary">{item.rel_path}</code>
                              {item.rolled_back && <Tag>已撤销</Tag>}
                            </Space>
                            <Space size={4}>
                              <Button size="small" type="link" onClick={() => onOpenDiff(item.id)}>
                                查看改动
                              </Button>
                              {!item.rolled_back && (
                                <Popconfirm
                                  title={`确认撤销对 ${item.rel_path} 的改动？`}
                                  description="撤销后将恢复该次修改前的内容，当前内容无法再通过界面还原。"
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
                                  <Button
                                    size="small"
                                    loading={undoingKey === `s:${item.id}`}
                                  >
                                    撤销
                                  </Button>
                                </Popconfirm>
                              )}
                            </Space>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                );
              }

              const rec = entry.record;
              const meta = TOOL_VERB_MAP[rec.tool_name] || { verb: `调用了 ${rec.tool_name}`, category: 'system' };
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
                <InfoCircleOutlined className="text-secondary" />
              ) : isBlocked ? (
                <StopOutlined className="text-error" />
              ) : meta.category === 'write' ? (
                <EditOutlined className="text-accent" />
              ) : meta.category === 'exec' ? (
                <PlayCircleOutlined className="text-warning" />
              ) : (
                <EyeOutlined className="text-secondary" />
              );

              return (
                <div
                  key={entry.key}
                  className="timeline-row"
                  style={{ flexDirection: 'column', gap: 8, cursor: 'pointer' }}
                  onClick={() => onSelectAudit(rec)}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      width: '100%',
                      gap: 12,
                      flexWrap: 'wrap',
                    }}
                  >
                    <Space size={10} wrap>
                      <span className="font-mono text-12 text-tertiary">{getTimeHHMM(rec.timestamp)}</span>
                      {icon}
                      {isOAuthProbe ? (
                        <span className="text-13 text-secondary">
                          客户端发起了 OAuth 授权探测 <code className="font-mono text-12">/mcp</code>（已引导授权）
                        </span>
                      ) : (
                        <span className="text-13 text-primary">
                          <Button
                            type="link"
                            size="small"
                            style={{ padding: 0, height: 'auto' }}
                            onClick={(e) => {
                              e.stopPropagation();
                              navigate('connections', { conn: rec.token_name });
                            }}
                          >
                            {rec.token_name}
                          </Button>{' '}
                          {isBlocked ? '尝试' : ''}
                          {meta.verb}
                          {rec.workspace && (
                            <>
                              {' '}
                              <Button
                                type="link"
                                size="small"
                                style={{ padding: 0, height: 'auto' }}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  navigate('folders', { folder: rec.workspace });
                                }}
                              >
                                {rec.workspace}
                              </Button>
                            </>
                          )}
                          {target && (
                            <>
                              {rec.workspace ? ' / ' : ' '}
                              <code className="font-mono text-12 text-secondary">{target}</code>
                            </>
                          )}
                          {isBlocked && <span className="text-error">，被拦下</span>}
                          {isError && <span className="text-warning">，执行出错</span>}
                        </span>
                      )}
                    </Space>

                    <Space size={8} onClick={(e) => e.stopPropagation()}>
                      <span className="font-mono text-12 text-tertiary">{rec.duration_ms} ms</span>
                      {isBlocked && (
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
                      )}
                    </Space>
                  </div>

                  {isBlocked && showWhy && diag && (
                    <div
                      className="surface-error"
                      style={{
                        width: '100%',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 12,
                        flexWrap: 'wrap',
                      }}
                      onClick={(e) => e.stopPropagation()}
                    >
                      <div>
                        <div className="text-13 fw-500 text-error">{diag.headline}</div>
                        {diag.detail && diag.detail !== diag.headline && (
                          <div className="text-12 text-secondary" style={{ marginTop: 2 }}>
                            {diag.detail}
                          </div>
                        )}
                      </div>
                      <Button
                        size="small"
                        type="primary"
                        loading={fixingId === rec.id}
                        onClick={() => handleApplyFix(rec)}
                      >
                        {diag.actionLabel}
                      </Button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </Space>
  );
};
