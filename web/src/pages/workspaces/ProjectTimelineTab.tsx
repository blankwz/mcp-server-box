import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Pagination, message } from 'antd';
import {
  CheckSquareOutlined,
  DiffOutlined,
  DownOutlined,
  MessageOutlined,
  QuestionCircleOutlined,
  RightOutlined,
  RobotOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SnapshotDiffResponse, SnapshotItem, apiFetch } from '../../api';
import {
  EmptyState,
  FilterBar,
  ListSkeleton,
  RelativeTime,
  StatusChip,
  StatusChipTone,
} from '../../components/ui';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { ProjectTaskSummary, ProjectTasksResp, TASK_STATUS_LABELS } from './taskTypes';
import styles from './workspaces.module.css';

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
  chips: Array<{ label: string; tone?: StatusChipTone }>;
  taskId?: string;
  direction?: string;
  snapshots?: SnapshotItem[];
}

export interface ProjectTimelineTabProps {
  workspaceName: string;
}

export function ProjectTimelineTab({ workspaceName }: ProjectTimelineTabProps) {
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
        ).catch(() => ({ workspace: workspaceName, dir: '', tasks: [] as ProjectTaskSummary[] })),
        apiFetch<{ logs: AgentLogRecord[] }>(
          `/api/admin/agent-logs?workspace=${encodeURIComponent(workspaceName)}&limit=200`
        ).catch(() => ({ logs: [] as AgentLogRecord[] })),
        apiFetch<SnapshotItem[]>(
          `/api/admin/snapshots?workspace=${encodeURIComponent(workspaceName)}&limit=200`
        ).catch(() => [] as SnapshotItem[]),
      ]);
      setTasks(tasksResp.tasks || []);
      setLogs(logsResp.logs || []);
      setSnapshots(snapsResp || []);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载时间线失败');
    } finally {
      setLoading(false);
    }
  }, [workspaceName]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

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
      const tone: StatusChipTone =
        t.status === 'done'
          ? 'success'
          : t.status === 'blocked'
            ? 'danger'
            : t.status === 'in_progress'
              ? 'accent'
              : 'neutral';
      const chips: Array<{ label: string; tone?: StatusChipTone }> = [
        { label: t.id, tone: 'neutral' },
        { label: TASK_STATUS_LABELS[t.status] || t.status, tone },
      ];
      if (taskSnaps.length > 0) {
        chips.push({ label: `${taskSnaps.length} 处改动`, tone: 'accent' });
      }
      out.push({
        key: `task-${t.id}`,
        kind: 'task',
        timestamp: t.updated_at || t.created_at,
        title: t.title,
        subtitle: t.rel_path,
        chips,
        taskId: t.id,
        snapshots: taskSnaps,
      });
    }

    if (unknownSnaps.length > 0) {
      out.push({
        key: 'task-unknown-unbound',
        kind: 'unknown_task',
        timestamp: unknownSnaps[0]?.timestamp || '',
        title: '未归属任务的文件改动',
        subtitle: `包含 ${unknownSnaps.length} 条未关联具体任务的文件改动记录`,
        chips: [{ label: `${unknownSnaps.length} 处改动`, tone: 'warning' }],
        snapshots: unknownSnaps,
      });
    }

    for (const l of logs) {
      const dirLabel =
        l.direction === 'user_input'
          ? '用户指令'
          : l.direction === 'agent_output'
            ? 'AI 回复'
            : '记录';
      const chips: Array<{ label: string; tone?: StatusChipTone }> = [
        { label: dirLabel, tone: l.direction === 'user_input' ? 'accent' : 'neutral' },
      ];
      if (l.source_agent) chips.push({ label: l.source_agent, tone: 'neutral' });
      out.push({
        key: `log-${l.id}`,
        kind: 'conversation',
        timestamp: l.timestamp,
        title: l.summary || '(无摘要记录)',
        content: l.content,
        chips,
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
      const snapMatch = (item.snapshots || []).some((s) => s.rel_path.toLowerCase().includes(kw));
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载差异失败');
    } finally {
      setDiffLoading(false);
    }
  };

  const toggleExpand = (key: string) => {
    setExpandedKeys((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const totalPages = Math.max(1, Math.ceil(filtered.length / pageSize));
  const safePage = Math.min(page, totalPages);
  const paged = filtered.slice((safePage - 1) * pageSize, safePage * pageSize);
  const hasActiveFilters = filterKind !== 'all' || keyword.trim().length > 0;

  return (
    <div className="mb-stack-16">
      <FilterBar
        searchValue={keyword}
        searchPlaceholder="搜索任务、对话或文件路径…"
        onSearchChange={(v) => {
          setKeyword(v);
          setPage(1);
        }}
        chips={[
          { key: 'all', label: '全部', count: counts.all },
          { key: 'task', label: '任务与改动', count: counts.task },
          { key: 'conversation', label: '对话记录', count: counts.conversation },
        ]}
        activeChip={filterKind}
        onChipChange={(k) => {
          setFilterKind(k as TimelineFilter);
          setPage(1);
        }}
        hasActiveFilter={hasActiveFilters}
        onClear={() => {
          setFilterKind('all');
          setKeyword('');
          setPage(1);
        }}
        resultCount={filtered.length}
        resultUnit="条记录"
      />

      {loading && entries.length === 0 ? (
        <ListSkeleton rows={4} />
      ) : filtered.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title={hasActiveFilters ? '当前筛选下没有时间线记录' : '暂无项目时间线记录'}
            description="任务推进、AI 对话与文件改动会自动汇总在这里。"
          />
        </div>
      ) : (
        <>
          <div className={styles.taskListBox}>
            {paged.map((item) => {
              const expanded = Boolean(expandedKeys[item.key]);
              const isTaskLike = item.kind === 'task' || item.kind === 'unknown_task';
              const snaps = item.snapshots || [];

              return (
                <div key={item.key} className="mb-stack-8">
                  <div
                    className={styles.taskListRow}
                    onClick={() => isTaskLike && toggleExpand(item.key)}
                  >
                    <div className={styles.taskRowLeft}>
                      <span className="mb-muted">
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
                      </span>
                      <span className="mb-text-sm mb-fw-500">{item.title}</span>
                      {item.chips.slice(0, 2).map((c, idx) => (
                        <StatusChip key={idx} tone={c.tone}>
                          {c.label}
                        </StatusChip>
                      ))}
                    </div>

                    <div className={styles.taskRowRight}>
                      <RelativeTime value={item.timestamp} />
                      {isTaskLike && (
                        <span className="mb-text-xs mb-tertiary">
                          {expanded ? <DownOutlined /> : <RightOutlined />}
                        </span>
                      )}
                    </div>
                  </div>

                  {isTaskLike && expanded && (
                    <div className="mb-subtle-box">
                      {snaps.length === 0 ? (
                        <span className="mb-text-xs mb-tertiary">暂无关联的文件改动记录</span>
                      ) : (
                        <div className={styles.snapList}>
                          {snaps.map((s) => (
                            <div key={s.id} className={styles.snapRow}>
                              <div className="mb-row-wrap">
                                <StatusChip tone="neutral">{s.operation}</StatusChip>
                                <code className="mb-mono mb-text-xs">{s.rel_path}</code>
                                {s.rolled_back && <StatusChip tone="neutral">已撤销</StatusChip>}
                              </div>
                              <Button
                                size="small"
                                icon={<DiffOutlined />}
                                onClick={() => void handleOpenDiff(s.id)}
                              >
                                查看改动
                              </Button>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}

                  {item.content && (
                    <div className="mb-subtle-box mb-text-xs mb-muted">
                      {expanded ? item.content : item.content.slice(0, 200)}
                      {item.content.length > 200 && (
                        <Button
                          type="link"
                          size="small"
                          onClick={() => toggleExpand(item.key)}
                        >
                          {expanded ? '收起' : '展开全文'}
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {filtered.length > pageSize && (
            <div className="mb-row-between">
              <span />
              <Pagination
                current={safePage}
                pageSize={pageSize}
                total={filtered.length}
                pageSizeOptions={['20', '50', '100']}
                showSizeChanger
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
    </div>
  );
}
