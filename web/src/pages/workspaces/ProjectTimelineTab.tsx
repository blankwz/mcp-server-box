import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Empty,
  Input,
  Skeleton,
  Space,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  CheckSquareOutlined,
  DiffOutlined,
  FileTextOutlined,
  MessageOutlined,
  ReloadOutlined,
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

type TimelineFilter = 'all' | 'task' | 'conversation' | 'snapshot';

interface TimelineEntry {
  key: string;
  kind: 'task' | 'conversation' | 'snapshot';
  timestamp: string;
  title: string;
  subtitle?: string;
  content?: string;
  tags: Array<{ label: string; color?: string }>;
  snapshotId?: number;
  taskId?: string;
  direction?: string;
}

const TASK_STATUS_LABEL: Record<string, { label: string; color: string }> = {
  todo: { label: '待办', color: 'default' },
  in_progress: { label: '进行中', color: 'processing' },
  in_review: { label: '待验收', color: 'purple' },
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
        apiFetch<{ items: AgentLogRecord[] }>(
          `/api/admin/agent-logs?workspace=${encodeURIComponent(workspaceName)}&limit=100`
        ).catch(() => ({ items: [] })),
        apiFetch<SnapshotItem[]>(
          `/api/admin/snapshots?workspace=${encodeURIComponent(workspaceName)}&limit=100`
        ).catch(() => [] as SnapshotItem[]),
      ]);
      setTasks(tasksResp.tasks || []);
      setLogs(logsResp.items || []);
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

  const entries = useMemo<TimelineEntry[]>(() => {
    const out: TimelineEntry[] = [];

    for (const t of tasks) {
      const st = TASK_STATUS_LABEL[t.status] || { label: t.status, color: 'default' };
      const tags: Array<{ label: string; color?: string }> = [
        { label: t.id, color: 'default' },
        { label: st.label, color: st.color },
      ];
      if (t.source) {
        tags.push({ label: `🤖 ${t.source}`, color: 'purple' });
      }
      if ((t.checklist_total ?? 0) > 0) {
        tags.push({
          label: `子任务 ${t.checklist_done ?? 0}/${t.checklist_total}`,
          color: t.checklist_done === t.checklist_total ? 'success' : 'processing',
        });
      }
      out.push({
        key: `task-${t.id}`,
        kind: 'task',
        timestamp: t.updated_at || t.created_at,
        title: t.title,
        subtitle: t.rel_path,
        tags,
        taskId: t.id,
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
            ? 'purple'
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

    for (const s of snapshots) {
      const op = OP_META[s.operation] || { label: s.operation, color: 'default' };
      const tags: Array<{ label: string; color?: string }> = [
        { label: op.label, color: op.color },
      ];
      if (s.task_id) {
        tags.push({ label: `任务 ${s.task_id}`, color: 'purple' });
      }
      if (s.rolled_back) {
        tags.push({ label: '已撤销', color: 'default' });
      }
      out.push({
        key: `snap-${s.id}`,
        kind: 'snapshot',
        timestamp: s.timestamp,
        title: s.rel_path,
        subtitle: `操作方：${s.token_name}`,
        tags,
        snapshotId: s.id,
        taskId: s.task_id || undefined,
      });
    }

    out.sort((a, b) => (b.timestamp || '').localeCompare(a.timestamp || ''));
    return out;
  }, [tasks, logs, snapshots]);

  const counts = useMemo(
    () => ({
      all: entries.length,
      task: tasks.length,
      conversation: logs.length,
      snapshot: snapshots.length,
    }),
    [entries.length, tasks.length, logs.length, snapshots.length]
  );

  const filtered = useMemo(() => {
    const kw = keyword.trim().toLowerCase();
    return entries.filter((item) => {
      if (filterKind !== 'all' && item.kind !== filterKind) return false;
      if (!kw) return true;
      return (
        item.title.toLowerCase().includes(kw) ||
        (item.subtitle || '').toLowerCase().includes(kw) ||
        (item.content || '').toLowerCase().includes(kw) ||
        (item.taskId || '').toLowerCase().includes(kw)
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

  const filterButtons: Array<{ key: TimelineFilter; label: string; count: number }> = [
    { key: 'all', label: '全部', count: counts.all },
    { key: 'task', label: '任务', count: counts.task },
    { key: 'conversation', label: '远端对话', count: counts.conversation },
    { key: 'snapshot', label: '文件改动', count: counts.snapshot },
  ];

  return (
    <Space direction="vertical" size={12} style={{ width: '100%' }}>
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(4, minmax(0, 1fr))',
          gap: 6,
        }}
      >
        {filterButtons.map((btn) => (
          <button
            key={btn.key}
            type="button"
            className={`mobile-grid-btn inline${filterKind === btn.key ? ' active' : ''}`}
            onClick={() => setFilterKind(btn.key)}
          >
            <span>{btn.label}</span>
            <span className="mobile-grid-btn-cnt">{btn.count}</span>
          </button>
        ))}
      </div>

      <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
        <Input
          size="small"
          allowClear
          prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
          placeholder="搜索任务、对话内容或文件路径..."
          value={keyword}
          onChange={(e) => setKeyword(e.target.value)}
          style={{ flex: 1 }}
        />
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadAll}>
          刷新
        </Button>
      </div>

      {loading && entries.length === 0 ? (
        <Skeleton active paragraph={{ rows: 4 }} />
      ) : filtered.length === 0 ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无时间线记录" />
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {filtered.map((item) => {
            const expanded = Boolean(expandedKeys[item.key]);
            const iconBg =
              item.kind === 'task'
                ? '#eef2ff'
                : item.kind === 'conversation'
                  ? item.direction === 'user_input'
                    ? '#e0f2fe'
                    : '#f3e8ff'
                  : '#ecfeff';
            const iconColor =
              item.kind === 'task'
                ? '#4f46e5'
                : item.kind === 'conversation'
                  ? item.direction === 'user_input'
                    ? '#0284c7'
                    : '#7c3aed'
                  : '#0891b2';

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
                  ) : item.kind === 'conversation' ? (
                    item.direction === 'user_input' ? (
                      <UserOutlined />
                    ) : item.direction === 'agent_output' ? (
                      <RobotOutlined />
                    ) : (
                      <MessageOutlined />
                    )
                  ) : (
                    <FileTextOutlined />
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
                    }}
                  >
                    <Space size={4} wrap>
                      {item.tags.map((t, idx) => (
                        <Tag key={idx} color={t.color} style={{ margin: 0, fontSize: 11 }}>
                          {t.label}
                        </Tag>
                      ))}
                    </Space>
                    <span className="text-12 text-tertiary">
                      <RelativeTime value={item.timestamp} />
                    </span>
                  </div>

                  <div
                    style={{
                      marginTop: 6,
                      fontWeight: 600,
                      fontSize: 13.5,
                      color: 'var(--text-primary)',
                      wordBreak: 'break-word',
                    }}
                  >
                    {item.title}
                  </div>

                  {item.subtitle && (
                    <div
                      className="text-12 text-secondary font-mono"
                      style={{ marginTop: 2, wordBreak: 'break-all' }}
                    >
                      {item.subtitle}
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
                          onClick={() =>
                            setExpandedKeys((prev) => ({
                              ...prev,
                              [item.key]: !prev[item.key],
                            }))
                          }
                        >
                          {expanded ? '收起全文' : '展开全文'}
                        </Button>
                      )}
                    </div>
                  )}

                  {item.snapshotId && (
                    <div style={{ marginTop: 6 }}>
                      <Button
                        size="small"
                        icon={<DiffOutlined />}
                        onClick={() => handleOpenDiff(item.snapshotId!)}
                      >
                        查看改动 Diff
                      </Button>
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>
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
