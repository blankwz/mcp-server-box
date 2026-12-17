import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Empty,
  Input,
  Pagination,
  Skeleton,
  Space,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  CheckSquareOutlined,
  CloseCircleOutlined,
  DiffOutlined,
  DownOutlined,
  FileTextOutlined,
  MessageOutlined,
  QuestionCircleOutlined,
  ReloadOutlined,
  RightOutlined,
  RobotOutlined,
  SearchOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SnapshotDiffResponse, SnapshotItem, apiFetch } from '../../api';
import { RelativeTime } from '../../components/ui';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import type { ProjectTaskSummary, ProjectTasksResp } from './ProjectTasksTab';

interface AgentLogRecord {
  id: number;
  timestamp: string;
  workspace: string;
  source_agent: string;
  token_name: string;
  session_key: string;
  direction: 'user_input' | 'agent_output' | 'note' | string;
  summary: string;
  content: string;
}

type TimelineFilter = 'all' | 'task' | 'conversation';

interface TimelineEntry {
  key: string;
  kind: 'task' | 'unknown_task' | 'conversation';
  timestamp: string;
  title: string;
  subtitle?: string;
  content?: string;
  tags: Array<{ label: string; color?: string }>;
  taskId?: string;
  direction?: string;
  snapshots?: SnapshotItem[];
}

const TASK_STATUS_LABEL: Record<string, { label: string; color: string }> = {
  todo: { label: '待办', color: 'default' },
  in_progress: { label: '进行中', color: 'processing' },
  in_review: { label: '待验收', color: 'blue' },
  blocked: { label: '阻塞', color: 'error' },
  done: { label: '已完成', color: 'success' },
};

const OP_META: Record<string, { label: string; color: string }> = {
  write: { label: '写入', color: 'blue' },
  patch: { label: '修改', color: 'cyan' },
  delete: { label: '删除', color: 'red' },
  move_src: { label: '移动源', color: 'orange' },
  move_dst: { label: '移动目标', color: 'orange' },
};

export interface ProjectTimelineTabProps {
  workspaceName: string;
}

export const ProjectTimelineTab: React.FC<ProjectTimelineTabProps> = ({ workspaceName }) => {
  const [loading, setLoading] = useState(true);
  const [tasks, setTasks] = useState<ProjectTaskSummary[]>([]);
  const [logs, setLogs] = useState<AgentLogRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [filterKind, setFilterKind] = useState<TimelineFilter>('all');
  const [keyword, setKeyword] = useState('');
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  const [expandedKeys, setExpandedKeys] = useState<Record<string, boolean>>({});

  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [tasksResp, logsResp, snapsResp] = await Promise.all([
        apiFetch<ProjectTasksResp>(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks`
        ).catch(() => ({ workspace: workspaceName, dir: '', tasks: [] })),
        apiFetch<{ logs: AgentLogRecord[] }>(
          `/api/admin/agent-logs?workspace=${encodeURIComponent(workspaceName)}&limit=200`
        ).catch(() => ({ logs: [] })),
        apiFetch<SnapshotItem[]>(
          `/api/admin/snapshots?workspace=${encodeURIComponent(workspaceName)}&limit=200`
        ).catch(() => [] as SnapshotItem[]),
      ]);
      setTasks(tasksResp.tasks || []);
      setLogs(logsResp.logs || []);
      setSnapshots(snapsResp || []);
    } catch (e: any) {
      message.error(`加载项目时间线失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, [workspaceName]);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  // Group file snapshots by known task_id; anything unbound/unrecognized goes into "未知任务"
  const { snapsByTask, unknownSnaps } = useMemo(() => {
    const taskIdSet = new Set(tasks.map((t) => t.id));
    const byTask: Record<string, SnapshotItem[]> = {};
    const unbound: SnapshotItem[] = [];
    for (const s of snapshots) {
      const tid = (s.task_id || '').trim();
      if (tid && taskIdSet.has(tid)) {
        if (!byTask[tid]) byTask[tid] = [];
        byTask[tid].push(s);
      } else {
        unbound.push(s);
      }
    }
    return { snapsByTask: byTask, unknownSnaps: unbound };
  }, [tasks, snapshots]);

  const entries = useMemo<TimelineEntry[]>(() => {
    const out: TimelineEntry[] = [];

    for (const t of tasks) {
      const taskSnaps = snapsByTask[t.id] || [];
      const st = TASK_STATUS_LABEL[t.status] || { label: t.status, color: 'default' };
      const tags: Array<{ label: string; color?: string }> = [
        { label: t.id, color: 'default' },
        { label: st.label, color: st.color },
      ];
      if (t.source) {
        tags.push({ label: t.source, color: 'blue' });
      }
      if ((t.checklist_total ?? 0) > 0) {
        tags.push({
          label: `子任务 ${t.checklist_done ?? 0}/${t.checklist_total}`,
          color: t.checklist_done === t.checklist_total ? 'success' : 'processing',
        });
      }
      if (taskSnaps.length > 0) {
        tags.push({ label: `改动 ${taskSnaps.length} 次`, color: 'cyan' });
      }
      out.push({
        key: `task-${t.id}`,
        kind: 'task',
        timestamp: t.updated_at || t.created_at,
        title: t.title,
        subtitle: t.rel_path,
        tags,
        taskId: t.id,
        snapshots: taskSnaps,
      });
    }

    if (unknownSnaps.length > 0) {
      const latestTs = unknownSnaps[0]?.timestamp || '';
      out.push({
        key: 'task-unknown-unbound',
        kind: 'unknown_task',
        timestamp: latestTs,
        title: '未知任务（未归属的文件改动）',
        subtitle: `包含 ${unknownSnaps.length} 条未绑定到具体任务的文件改动记录`,
        tags: [
          { label: '未知任务', color: 'default' },
          { label: `改动 ${unknownSnaps.length} 次`, color: 'orange' },
        ],
        snapshots: unknownSnaps,
      });
    }

    for (const l of logs) {
      const dirLabel =
        l.direction === 'user_input'
          ? '用户指令'
          : l.direction === 'agent_output'
            ? 'AI 回复'
            : '里程碑';
      const dirColor =
        l.direction === 'user_input'
          ? 'blue'
          : l.direction === 'agent_output'
            ? 'default'
            : 'gold';
      const tags: Array<{ label: string; color?: string }> = [
        { label: dirLabel, color: dirColor },
      ];
      if (l.source_agent) {
        tags.push({ label: l.source_agent, color: 'geekblue' });
      }
      out.push({
        key: `log-${l.id}`,
        kind: 'conversation',
        timestamp: l.timestamp,
        title: l.summary || '(无标题对话)',
        content: l.content,
        tags,
        direction: l.direction,
      });
    }

    out.sort((a, b) => (b.timestamp || '').localeCompare(a.timestamp || ''));
    return out;
  }, [tasks, logs, snapsByTask, unknownSnaps]);

  const counts = useMemo(
    () => ({
      all: entries.length,
      task: tasks.length + (unknownSnaps.length > 0 ? 1 : 0),
      conversation: logs.length,
    }),
    [entries.length, tasks.length, unknownSnaps.length, logs.length]
  );

  const filtered = useMemo(() => {
    const kw = keyword.trim().toLowerCase();
    return entries.filter((item) => {
      if (filterKind === 'task' && item.kind !== 'task' && item.kind !== 'unknown_task') {
        return false;
      }
      if (filterKind === 'conversation' && item.kind !== 'conversation') {
        return false;
      }
      if (!kw) return true;
      const snapMatch = (item.snapshots || []).some((s) =>
        s.rel_path.toLowerCase().includes(kw)
      );
      return (
        item.title.toLowerCase().includes(kw) ||
        (item.subtitle || '').toLowerCase().includes(kw) ||
        (item.content || '').toLowerCase().includes(kw) ||
        (item.taskId || '').toLowerCase().includes(kw) ||
        snapMatch
      );
    });
  }, [entries, filterKind, keyword]);

  const handleOpenDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      setDiffData(await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`));
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const toggleExpand = (key: string) => {
    setExpandedKeys((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const hasActiveFilters = filterKind !== 'all' || Boolean(keyword.trim());
  const totalPages = Math.max(1, Math.ceil(filtered.length / pageSize));
  const safePage = Math.min(page, totalPages);

  useEffect(() => {
    if (page > totalPages) setPage(totalPages);
  }, [page, totalPages]);

  const paged = useMemo(() => {
    const start = (safePage - 1) * pageSize;
    return filtered.slice(start, start + pageSize);
  }, [filtered, safePage, pageSize]);

  const handleResetFilters = () => {
    setFilterKind('all');
    setKeyword('');
    setPage(1);
  };

  const filterButtons: Array<{ key: TimelineFilter; label: string; count: number }> = [
    { key: 'all', label: '全部', count: counts.all },
    { key: 'task', label: '任务与改动', count: counts.task },
    { key: 'conversation', label: '远端对话', count: counts.conversation },
  ];

  return (
    <Space direction="vertical" size={12} style={{ width: '100%' }}>
      <div className="mobile-status-grid-3">
        {filterButtons.map((btn) => (
          <button
            key={btn.key}
            type="button"
            className={`mobile-grid-btn inline${filterKind === btn.key ? ' active' : ''}`}
            onClick={() => {
              setFilterKind(btn.key);
              setPage(1);
            }}
          >
            <span>{btn.label}</span>
            <span className="mobile-grid-btn-cnt">{btn.count}</span>
          </button>
        ))}
      </div>

      <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
        <Input
          allowClear
          prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
          placeholder="搜索任务、对话内容或修改过的文件..."
          value={keyword}
          onChange={(e) => {
            setKeyword(e.target.value);
            setPage(1);
          }}
          style={{ flex: 1, minWidth: 200, borderRadius: 9999 }}
        />
        {hasActiveFilters && (
          <Button
            type="text"
            size="small"
            icon={<CloseCircleOutlined />}
            onClick={handleResetFilters}
            style={{ color: 'var(--color-primary)' }}
          >
            重置筛选
          </Button>
        )}
        <span className="text-12 text-secondary">
          {hasActiveFilters
            ? `筛选命中 ${filtered.length} 条（共 ${entries.length} 条）`
            : `共 ${entries.length} 条`}
        </span>
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadAll}>
          刷新
        </Button>
      </div>

      {loading && entries.length === 0 ? (
        <Skeleton active paragraph={{ rows: 4 }} />
      ) : filtered.length === 0 ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={hasActiveFilters ? '当前筛选条件下没有匹配的时间线记录' : '暂无时间线记录'}
        >
          {hasActiveFilters && <Button onClick={handleResetFilters}>重置筛选</Button>}
        </Empty>
      ) : (
        <>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {paged.map((item) => {
            const expanded = Boolean(expandedKeys[item.key]);
            const isTaskLike = item.kind === 'task' || item.kind === 'unknown_task';
            const snaps = item.snapshots || [];

            const iconBg =
              item.kind === 'task'
                ? 'var(--color-primary-bg)'
                : item.kind === 'unknown_task'
                  ? 'var(--color-warning-bg)'
                  : item.direction === 'user_input'
                    ? 'var(--color-primary-bg)'
                    : 'var(--bg-subtle)';
            const iconColor =
              item.kind === 'task'
                ? 'var(--color-primary)'
                : item.kind === 'unknown_task'
                  ? 'var(--color-warning)'
                  : item.direction === 'user_input'
                    ? 'var(--color-primary)'
                    : 'var(--text-primary)';

            return (
              <div
                key={item.key}
                style={{
                  borderRadius: 10,
                  border: '1px solid var(--border-subtle)',
                  background: 'var(--bg-surface)',
                  padding: '10px 12px',
                  display: 'flex',
                  gap: 10,
                  alignItems: 'flex-start',
                }}
              >
                <div
                  style={{
                    width: 28,
                    height: 28,
                    borderRadius: 8,
                    background: iconBg,
                    color: iconColor,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    flexShrink: 0,
                    marginTop: 2,
                    fontSize: 14,
                  }}
                >
                  {item.kind === 'task' ? (
                    <CheckSquareOutlined />
                  ) : item.kind === 'unknown_task' ? (
                    <QuestionCircleOutlined />
                  ) : item.direction === 'user_input' ? (
                    <UserOutlined />
                  ) : item.direction === 'agent_output' ? (
                    <RobotOutlined />
                  ) : (
                    <MessageOutlined />
                  )}
                </div>

                <div style={{ minWidth: 0, flex: 1 }}>
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                      flexWrap: 'wrap',
                      cursor: isTaskLike ? 'pointer' : 'default',
                    }}
                    onClick={() => isTaskLike && toggleExpand(item.key)}
                  >
                    <Space size={4} wrap>
                      {item.tags.map((t, idx) => (
                        <Tag key={idx} color={t.color} style={{ margin: 0, fontSize: 11 }}>
                          {t.label}
                        </Tag>
                      ))}
                    </Space>
                    <Space size={6}>
                      <span className="text-12 text-tertiary">
                        <RelativeTime value={item.timestamp} />
                      </span>
                      {isTaskLike && (
                        <span className="text-12 text-secondary">
                          {expanded ? <DownOutlined /> : <RightOutlined />}
                        </span>
                      )}
                    </Space>
                  </div>

                  <div
                    style={{
                      marginTop: 6,
                      fontWeight: 600,
                      fontSize: 13.5,
                      color: 'var(--text-primary)',
                      wordBreak: 'break-word',
                      cursor: isTaskLike ? 'pointer' : 'default',
                    }}
                    onClick={() => isTaskLike && toggleExpand(item.key)}
                  >
                    {item.title}
                  </div>

                  {item.subtitle && (
                    <div
                      className="text-12 text-secondary"
                      style={{ marginTop: 2, wordBreak: 'break-all' }}
                    >
                      {item.subtitle}
                    </div>
                  )}

                  {isTaskLike && expanded && (
                    <div style={{ marginTop: 10 }}>
                      {snaps.length === 0 ? (
                        <div className="text-12 text-tertiary">
                          该任务暂无关联的文件改动记录。
                        </div>
                      ) : (
                        <div className="task-snap-list">
                          {snaps.map((s) => {
                            const op = OP_META[s.operation] || {
                              label: s.operation,
                              color: 'default',
                            };
                            return (
                              <div key={s.id} className="task-snap-row">
                                <div style={{ minWidth: 0, flex: 1 }}>
                                  <Space size={6} wrap>
                                    <Tag color={op.color} style={{ margin: 0, fontSize: 11 }}>
                                      {op.label}
                                    </Tag>
                                    <span
                                      className="font-mono text-12"
                                      style={{
                                        wordBreak: 'break-all',
                                        color: 'var(--text-primary)',
                                      }}
                                    >
                                      <FileTextOutlined
                                        style={{ marginRight: 4, color: 'var(--text-tertiary)' }}
                                      />
                                      {s.rel_path}
                                    </span>
                                  </Space>
                                  <div className="text-11 text-tertiary" style={{ marginTop: 2 }}>
                                    <RelativeTime value={s.timestamp} />
                                    {s.rolled_back ? ' · 已撤销' : ''}
                                  </div>
                                </div>
                                <Button
                                  size="small"
                                  icon={<DiffOutlined />}
                                  onClick={() => handleOpenDiff(s.id)}
                                >
                                  Diff
                                </Button>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  )}

                  {item.content && (
                    <div style={{ marginTop: 6 }}>
                      <Typography.Paragraph
                        style={{
                          margin: 0,
                          fontSize: 12.5,
                          whiteSpace: 'pre-wrap',
                          wordBreak: 'break-word',
                          maxHeight: expanded ? 'none' : 96,
                          overflow: 'hidden',
                          background: 'var(--bg-subtle)',
                          padding: '8px 10px',
                          borderRadius: 6,
                        }}
                      >
                        {item.content}
                      </Typography.Paragraph>
                      {item.content.length > 160 && (
                        <Button
                          type="link"
                          size="small"
                          style={{ padding: 0, height: 'auto', marginTop: 4 }}
                          onClick={() => toggleExpand(item.key)}
                        >
                          {expanded ? '收起全文' : '展开全文'}
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>
        {filtered.length > pageSize && (
          <div className="audit-pagination-bar">
            <Pagination
              current={safePage}
              pageSize={pageSize}
              total={filtered.length}
              pageSizeOptions={['20', '50', '100']}
              showSizeChanger
              showTotal={(total, range) => `第 ${range[0]}-${range[1]} 条 / 共 ${total} 条`}
              onChange={(nextPage, nextSize) => {
                if (nextSize !== pageSize) {
                  setPageSize(nextSize);
                  setPage(1);
                } else {
                  setPage(nextPage);
                }
              }}
            />
          </div>
        )}
        </>
      )}

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
      />
    </Space>
  );
};
