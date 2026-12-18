import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Badge,
  Button,
  Card,
  Drawer,
  Dropdown,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Skeleton,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  AppstoreOutlined,
  ArrowRightOutlined,
  BranchesOutlined,
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  EditOutlined,
  ExclamationOutlined,
  FileTextOutlined,
  FolderOutlined,
  MoreOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  RedoOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { SnapshotDiffResponse, SnapshotItem, WorkspaceItem, apiFetch } from '../../api';
import { RelativeTime } from '../../components/ui';
import { useResponsive } from '../../utils/responsive';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { PromptLibraryPicker, appendPromptToBody } from './PromptLibraryPicker';
import { TASK_TYPE_META } from './ProjectTasksTab';
import type {
  ProjectTask,
  ProjectTaskSummary,
  ProjectTasksResp,
  TaskPriority,
  TaskStatus,
  TaskType,
} from './ProjectTasksTab';

const LAST_TASK_WS_KEY = 'mcp_box_last_task_workspace';
const SHOW_DONE_KEY = 'mcp_box_kanban_show_done';

interface KanbanTaskItem extends ProjectTaskSummary {
  workspace: string;
}

const COLUMNS: Array<{
  status: TaskStatus;
  label: string;
  dotColor: string;
  tagColor: string;
}> = [
  { status: 'todo', label: '待办', dotColor: '#8c8c8c', tagColor: 'default' },
  { status: 'in_progress', label: '进行中', dotColor: '#1677ff', tagColor: 'processing' },
  { status: 'in_review', label: '待验收', dotColor: '#722ed1', tagColor: 'purple' },
  { status: 'blocked', label: '阻塞', dotColor: '#ff4d4f', tagColor: 'error' },
  { status: 'done', label: '已完成', dotColor: '#52c41a', tagColor: 'success' },
];

const PRIORITY_META: Record<
  TaskPriority,
  { label: string; color: string; stripeColor: string }
> = {
  urgent: { label: '紧急', color: 'red', stripeColor: '#ef4444' },
  high: { label: '高', color: 'orange', stripeColor: '#f59e0b' },
  medium: { label: '中', color: 'blue', stripeColor: '#3b82f6' },
  low: { label: '低', color: 'default', stripeColor: '#9ca3af' },
};

const STATUS_LABELS: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  in_review: '待验收',
  blocked: '阻塞',
  done: '已完成',
};

/** One-tap next-step workflow transition (Linear / Todoist inspired) */
const NEXT_STEP: Record<
  TaskStatus,
  { next: TaskStatus; label: string; icon: React.ReactNode; primary?: boolean }
> = {
  todo: {
    next: 'in_progress',
    label: '开始执行',
    icon: <PlayCircleOutlined />,
    primary: true,
  },
  in_progress: {
    next: 'in_review',
    label: '提交验收',
    icon: <ArrowRightOutlined />,
    primary: true,
  },
  in_review: {
    next: 'done',
    label: '通过完成',
    icon: <CheckOutlined />,
    primary: true,
  },
  blocked: {
    next: 'in_progress',
    label: '恢复进行',
    icon: <PlayCircleOutlined />,
  },
  done: {
    next: 'todo',
    label: '重新打开',
    icon: <RedoOutlined />,
  },
};

const TASK_BODY_PLACEHOLDER = `描述需要实现的功能或修复的问题即可（可选）。
验收标准无需手动填写；如未提供，AI 会自动制定合理的验收标准并完成自测。`;

export interface ProjectKanbanBoardProps {
  workspaces: WorkspaceItem[];
  onTasksChanged?: () => void;
  onOpenWorkspace?: (ws: WorkspaceItem) => void;
}

export const ProjectKanbanBoard: React.FC<ProjectKanbanBoardProps> = ({
  workspaces,
  onTasksChanged,
  onOpenWorkspace,
}) => {
  const { isMobile } = useResponsive();
  const [tasks, setTasks] = useState<KanbanTaskItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [selectedWs, setSelectedWs] = useState<string>('all');
  const [selectedPriority, setSelectedPriority] = useState<'all' | TaskPriority>('all');
  const [selectedSource, setSelectedSource] = useState<'all' | 'manual' | 'remote'>('all');
  const [showDone, setShowDone] = useState<boolean>(() => {
    try {
      return localStorage.getItem(SHOW_DONE_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [mobileStatus, setMobileStatus] = useState<TaskStatus>('todo');
  const [mobileGrouped, setMobileGrouped] = useState<boolean>(true);
  const [keyword, setKeyword] = useState('');
  const [updatingKey, setUpdatingKey] = useState<string | null>(null);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<{ workspace: string; id: string } | null>(null);
  const [formWorkspace, setFormWorkspace] = useState('');
  const [formTitle, setFormTitle] = useState('');
  const [formStatus, setFormStatus] = useState<TaskStatus>('todo');
  const [formPriority, setFormPriority] = useState<TaskPriority>('medium');
  const [formBranch, setFormBranch] = useState('');
  const [formBody, setFormBody] = useState('');
  const [formNote, setFormNote] = useState('');
  const [saving, setSaving] = useState(false);

  const [taskSnapshots, setTaskSnapshots] = useState<SnapshotItem[]>([]);
  const [taskSnapsLoading, setTaskSnapsLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const wsMap = useMemo(() => {
    const map: Record<string, WorkspaceItem> = {};
    for (const w of workspaces) map[w.name] = w;
    return map;
  }, [workspaces]);

  const loadAllTasks = useCallback(async () => {
    if (workspaces.length === 0) {
      setTasks([]);
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const results = await Promise.all(
        workspaces.map((w) =>
          apiFetch<ProjectTasksResp>(
            `/api/admin/workspaces/${encodeURIComponent(w.name)}/tasks`
          )
            .then((resp) =>
              (resp.tasks || []).map((t) => ({
                ...t,
                workspace: w.name,
              }))
            )
            .catch(() => [] as KanbanTaskItem[])
        )
      );
      setTasks(results.flat());
    } catch (e: any) {
      message.error(`加载任务看板失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, [workspaces]);

  useEffect(() => {
    loadAllTasks();
  }, [loadAllTasks]);

  const openCountsByWs = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const t of tasks) {
      if (t.status !== 'done') {
        counts[t.workspace] = (counts[t.workspace] || 0) + 1;
      }
    }
    return counts;
  }, [tasks]);

  const filteredTasks = useMemo(() => {
    const kw = keyword.trim().toLowerCase();
    return tasks.filter((t) => {
      if (selectedWs !== 'all' && t.workspace !== selectedWs) return false;
      if (selectedPriority !== 'all' && t.priority !== selectedPriority) return false;
      if (selectedSource === 'remote' && !t.source) return false;
      if (selectedSource === 'manual' && t.source) return false;
      if (!kw) return true;
      return (
        t.id.toLowerCase().includes(kw) ||
        t.title.toLowerCase().includes(kw) ||
        t.workspace.toLowerCase().includes(kw) ||
        (t.source || '').toLowerCase().includes(kw)
      );
    });
  }, [tasks, selectedWs, selectedPriority, selectedSource, keyword]);

  const groupedByStatus = useMemo(() => {
    const groups: Record<TaskStatus, KanbanTaskItem[]> = {
      todo: [],
      in_progress: [],
      in_review: [],
      blocked: [],
      done: [],
    };
    for (const t of filteredTasks) {
      if (groups[t.status]) {
        groups[t.status].push(t);
      }
    }
    return groups;
  }, [filteredTasks]);

  const defaultCreateWs = () => {
    if (selectedWs !== 'all') return selectedWs;
    try {
      const remembered = localStorage.getItem(LAST_TASK_WS_KEY);
      if (remembered && workspaces.some((w) => w.name === remembered)) {
        return remembered;
      }
    } catch {}
    const rw = workspaces.find((w) => w.permission === 'RW');
    return rw?.name || workspaces[0]?.name || '';
  };

  const openCreateModal = (initialStatus: TaskStatus = 'todo') => {
    if (workspaces.length === 0) {
      message.warning('请先添加至少一个项目文件夹');
      return;
    }
    setEditingTask(null);
    setFormWorkspace(defaultCreateWs());
    setFormTitle('');
    setFormStatus(initialStatus);
    setFormPriority('medium');
    setFormBranch('');
    setFormBody('');
    setFormNote('');
    setTaskSnapshots([]);
    setModalOpen(true);
  };

  const openEditModal = async (item: KanbanTaskItem) => {
    try {
      setTaskSnapsLoading(true);
      setTaskSnapshots([]);
      const [resp, snapsResp] = await Promise.all([
        apiFetch<{ task: ProjectTask }>(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`
        ),
        apiFetch<{ snapshots: SnapshotItem[] }>(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}/snapshots`
        ).catch(() => ({ snapshots: [] as SnapshotItem[] })),
      ]);
      const t = resp.task;
      setEditingTask({ workspace: item.workspace, id: t.id });
      setFormWorkspace(item.workspace);
      setFormTitle(t.title);
      setFormStatus(t.status);
      setFormPriority(t.priority);
      setFormBranch(t.branch || '');
      setFormBody(t.body || '');
      setFormNote('');
      setTaskSnapshots(snapsResp.snapshots || []);
      setModalOpen(true);
    } catch (e: any) {
      message.error(`读取任务详情失败：${e.message}`);
    } finally {
      setTaskSnapsLoading(false);
    }
  };

  const handleOpenSnapshotDiff = async (id: number) => {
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

  const handleSaveModal = async () => {
    const title = formTitle.trim();
    if (!title) {
      message.warning('请填写任务标题');
      return;
    }
    if (!formWorkspace) {
      message.warning('请选择所属项目');
      return;
    }
    setSaving(true);
    try {
      if (editingTask) {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(editingTask.workspace)}/tasks/${encodeURIComponent(editingTask.id)}`,
          {
            method: 'PUT',
            body: JSON.stringify({
              title,
              status: formStatus,
              priority: formPriority,
              branch: formBranch,
              body: formBody,
              progress_note: formNote.trim() || undefined,
            }),
          }
        );
        message.success(`已更新任务 ${editingTask.id}`);
      } else {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(formWorkspace)}/tasks`,
          {
            method: 'POST',
            body: JSON.stringify({
              title,
              priority: formPriority,
              branch: formBranch,
              body: formBody,
            }),
          }
        );
        try {
          localStorage.setItem(LAST_TASK_WS_KEY, formWorkspace);
        } catch {}
        message.success(`已向「${formWorkspace}」添加任务`);
      }
      setModalOpen(false);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSaving(false);
    }
  };

  const handleQuickStatus = async (item: KanbanTaskItem, nextStatus: TaskStatus) => {
    const key = `${item.workspace}:${item.id}`;
    setUpdatingKey(key);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({ status: nextStatus }),
        }
      );
      message.success(`${item.id} 已移至「${STATUS_LABELS[nextStatus]}」`);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: any) {
      message.error(`更新状态失败：${e.message}`);
    } finally {
      setUpdatingKey(null);
    }
  };

  const handleDelete = async (item: KanbanTaskItem) => {
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
        { method: 'DELETE' }
      );
      message.success(`已删除任务 ${item.id}`);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: any) {
      message.error(`删除失败：${e.message}`);
    }
  };

  const copyPromptForAi = (item: KanbanTaskItem) => {
    const hasWt = Boolean(item.worktree_path);
    const wtPart = hasWt
      ? `请将文件读写与命令工具的 workspace 参数设为「${item.workspace}@${item.id}」（已在独立 Git Worktree 分支隔离），完工并通过验证后调用 worktree_finish 自动安全合并并清理分支。`
      : '开工前请自动检查 task_list(status="in_progress") 与 worktree_list：若无其他运行中的任务且主工作区干净，直接在主工作区修改；若存在并发运行或未提交冲突改动，请自动调用 worktree_create 开启隔离分支，完工后调用 worktree_finish 自动安全合并并清理。';
    const prompt = `请使用 task_get 读取项目「${item.workspace}」的任务 ${item.id}（${item.title}）：1) 先用自己的话复述理解（有歧义先追问）；2) 复述完成后，由你结合代码自主拆解为「## 拆解子任务」（- [ ]）并通过 task_update 写入正文且将状态设为 in_progress；3) ${wtPart} 4) 每完成并验证一项子任务勾选 - [x]，全部确认通过后再设为 in_review 并写明 progress_note。`;
    navigator.clipboard?.writeText(prompt);
    message.success(`已复制 ${item.workspace} / ${item.id} 的 AI 执行指令`);
  };

  const renderMobileTaskRow = (item: KanbanTaskItem, showProjectTag: boolean) => {
    const pMeta = PRIORITY_META[item.priority] || PRIORITY_META.medium;
    const step = NEXT_STEP[item.status] || NEXT_STEP.todo;
    const cardKey = `${item.workspace}:${item.id}`;
    const isBusy = updatingKey === cardKey;
    const isDone = item.status === 'done';

    const rowMenuItems: MenuProps['items'] = [
      {
        key: 'edit',
        icon: <EditOutlined />,
        label: '查看 / 编辑详情',
        onClick: () => openEditModal(item),
      },
      {
        key: 'copy',
        icon: <CopyOutlined />,
        label: '复制给 AI 执行指令',
        onClick: () => copyPromptForAi(item),
      },
      { type: 'divider' },
      ...COLUMNS.filter((c) => c.status !== item.status).map((c) => ({
        key: `move-${c.status}`,
        label: (
          <Space size={6}>
            <span
              className="mobile-status-dot"
              style={{ background: c.dotColor, display: 'inline-block' }}
            />
            <span>移至「{c.label}」</span>
          </Space>
        ),
        onClick: () => handleQuickStatus(item, c.status),
      })),
    ];

    const ringStyle: React.CSSProperties =
      item.status === 'done'
        ? { background: '#22c55e', borderColor: '#22c55e', color: '#fff' }
        : item.status === 'in_progress'
          ? { background: 'rgba(22, 119, 255, 0.14)', borderColor: '#1677ff', color: '#1677ff' }
          : item.status === 'in_review'
            ? { background: 'rgba(114, 46, 209, 0.14)', borderColor: '#722ed1', color: '#722ed1' }
            : item.status === 'blocked'
              ? { background: 'rgba(239, 68, 68, 0.14)', borderColor: '#ef4444', color: '#ef4444' }
              : { background: 'transparent', borderColor: pMeta.stripeColor, color: pMeta.stripeColor };

    return (
      <div key={cardKey} className="mobile-task-row">
        <button
          type="button"
          className="mobile-status-ring"
          style={ringStyle}
          disabled={isBusy}
          aria-label={step.label}
          title={`点击：${step.label}`}
          onClick={(e) => {
            e.stopPropagation();
            handleQuickStatus(item, step.next);
          }}
        >
          {item.status === 'done' ? (
            <CheckOutlined style={{ fontSize: 12 }} />
          ) : item.status === 'blocked' ? (
            <ExclamationOutlined style={{ fontSize: 11 }} />
          ) : item.status === 'in_progress' ? (
            <span
              style={{
                width: 8,
                height: 8,
                borderRadius: '50%',
                background: '#1677ff',
                display: 'inline-block',
              }}
            />
          ) : item.status === 'in_review' ? (
            <span
              style={{
                width: 8,
                height: 8,
                borderRadius: '50%',
                background: '#722ed1',
                display: 'inline-block',
              }}
            />
          ) : null}
        </button>

        <div className="mobile-task-row-main" onClick={() => openEditModal(item)}>
          <div
            className="mobile-task-row-title"
            style={
              isDone
                ? { textDecoration: 'line-through', color: 'var(--text-tertiary)' }
                : undefined
            }
          >
            {item.title}
          </div>
          <div className="mobile-task-row-meta">
            <span className="font-mono" style={{ fontSize: 11, color: 'var(--text-tertiary)' }}>
              {item.id}
            </span>
            <span style={{ color: pMeta.stripeColor, fontWeight: 500, fontSize: 11 }}>
              {pMeta.label}优
            </span>
            {showProjectTag && (
              <span className="mobile-task-row-ws">{item.workspace}</span>
            )}
            {item.source && (
              <span
                style={{
                  fontSize: 11,
                  color: '#7c3aed',
                  background: '#f3e8ff',
                  padding: '0 6px',
                  borderRadius: 999,
                  fontWeight: 500,
                }}
              >
                🤖 {item.source}
              </span>
            )}
            {(item.checklist_total ?? 0) > 0 && (
              <span
                style={{
                  fontSize: 11,
                  fontWeight: 500,
                  color:
                    item.checklist_done === item.checklist_total
                      ? 'var(--color-success)'
                      : 'var(--color-primary)',
                }}
              >
                ✓ {item.checklist_done ?? 0}/{item.checklist_total}
              </span>
            )}
            {(item.branch || item.worktree_path) && (
              <span style={{ color: '#0891b2', fontSize: 11 }}>
                <BranchesOutlined style={{ marginRight: 2 }} />
                {item.branch || 'worktree'}
              </span>
            )}
            {item.updated_at && (
              <span style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>
                <RelativeTime value={item.updated_at} />
              </span>
            )}
          </div>
        </div>

        <div className="mobile-task-row-actions" onClick={(e) => e.stopPropagation()}>
          <Button
            size="small"
            type="text"
            icon={<CopyOutlined />}
            onClick={() => copyPromptForAi(item)}
          />
          <Dropdown menu={{ items: rowMenuItems }} trigger={['click']} placement="bottomRight">
            <Button size="small" type="text" icon={<MoreOutlined />} />
          </Dropdown>
          <Popconfirm
            title={`删除任务 ${item.id}？`}
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDelete(item)}
          >
            <Button size="small" type="text" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </div>
      </div>
    );
  };

  const renderTaskCard = (item: KanbanTaskItem) => {
    const pMeta = PRIORITY_META[item.priority] || PRIORITY_META.medium;
    const step = NEXT_STEP[item.status] || NEXT_STEP.todo;
    const cardKey = `${item.workspace}:${item.id}`;
    const wsObj = wsMap[item.workspace];
    const isBusy = updatingKey === cardKey;
    const isDone = item.status === 'done';

    const statusSubItems: MenuProps['items'] = [
      {
        key: 'edit',
        icon: <EditOutlined />,
        label: '查看 / 编辑详情',
        onClick: () => openEditModal(item),
      },
      {
        key: 'copy',
        icon: <CopyOutlined />,
        label: '复制给 AI 执行指令',
        onClick: () => copyPromptForAi(item),
      },
      { type: 'divider' },
      ...COLUMNS.filter((c) => c.status !== item.status).map((c) => ({
        key: `move-${c.status}`,
        label: (
          <Space size={6}>
            <span
              className="mobile-status-dot"
              style={{ background: c.dotColor, display: 'inline-block' }}
            />
            <span>移至「{c.label}」</span>
          </Space>
        ),
        onClick: () => handleQuickStatus(item, c.status),
      })),
    ];

    return (
      <div
        key={cardKey}
        className={`kanban-card-v2${isDone ? ' done-compact' : ''}`}
        style={{ ['--task-prio-color' as any]: pMeta.stripeColor }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 6,
          }}
        >
          <Space size={6} align="center" style={{ flexShrink: 0 }}>
            <span className="font-mono text-12 text-tertiary">{item.id}</span>
            {item.task_type && (
              <Tag
                color={TASK_TYPE_META[item.task_type as TaskType]?.color || 'default'}
                style={{ margin: 0, fontSize: 11, lineHeight: '16px', padding: '0 5px' }}
              >
                {TASK_TYPE_META[item.task_type as TaskType]?.label ?? item.task_type}
              </Tag>
            )}
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                fontSize: 11,
                fontWeight: 500,
                color: pMeta.stripeColor,
                whiteSpace: 'nowrap',
              }}
            >
              <span
                style={{
                  width: 6,
                  height: 6,
                  borderRadius: '50%',
                  background: pMeta.stripeColor,
                  display: 'inline-block',
                }}
              />
              {pMeta.label}
            </span>
          </Space>

          <div className="kanban-card-v2-right" onClick={(e) => e.stopPropagation()}>
            {item.updated_at && (
              <span className="kanban-card-v2-time">
                <RelativeTime value={item.updated_at} />
              </span>
            )}
            <div className="kanban-card-v2-actions">
              <Tooltip title="复制给 AI 执行指令">
                <Button
                  size="small"
                  type="text"
                  icon={<CopyOutlined />}
                  onClick={() => copyPromptForAi(item)}
                />
              </Tooltip>
              <Dropdown menu={{ items: statusSubItems }} trigger={['click']} placement="bottomRight">
                <Button size="small" type="text" icon={<MoreOutlined />} />
              </Dropdown>
              <Popconfirm
                title={`删除任务 ${item.id}？`}
                description={`将删除 ${item.workspace} 中的 ${item.rel_path}，无法撤销。`}
                okText="确认删除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => handleDelete(item)}
              >
                <Button size="small" type="text" danger icon={<DeleteOutlined />} />
              </Popconfirm>
            </div>
          </div>
        </div>

        <div
          className="kanban-card-v2-title"
          style={
            isDone
              ? { textDecoration: 'line-through', color: 'var(--text-tertiary)', WebkitLineClamp: 1 }
              : undefined
          }
          onClick={() => openEditModal(item)}
        >
          {item.title}
        </div>

        {!isDone &&
          (Boolean(item.source) ||
            (item.checklist_total ?? 0) > 0 ||
            item.branch ||
            item.worktree_path) && (
            <Space size={6} wrap>
              {item.source && (
                <Tag
                  color="purple"
                  icon={<RobotOutlined />}
                  style={{ margin: 0, fontSize: 11, lineHeight: '18px' }}
                >
                  {item.source}
                </Tag>
              )}
              {(item.checklist_total ?? 0) > 0 && (
                <Tag
                  color={item.checklist_done === item.checklist_total ? 'success' : 'processing'}
                  style={{ margin: 0, fontSize: 11, lineHeight: '18px' }}
                >
                  子任务 {item.checklist_done ?? 0}/{item.checklist_total}
                </Tag>
              )}
              {(item.branch || item.worktree_path) && (
                <Tag
                  color="cyan"
                  icon={<BranchesOutlined />}
                  style={{ margin: 0, fontSize: 11, lineHeight: '18px' }}
                >
                  {item.branch || 'worktree'}
                </Tag>
              )}
            </Space>
          )}

        <div className="kanban-card-v2-foot">
          <Tooltip title={`打开项目「${item.workspace}」`}>
            <span
              className="mobile-task-row-ws"
              style={{
                cursor: wsObj && onOpenWorkspace ? 'pointer' : 'default',
                maxWidth: 140,
              }}
              onClick={() => wsObj && onOpenWorkspace?.(wsObj)}
            >
              {item.workspace}
            </span>
          </Tooltip>

          <button
            type="button"
            className="kanban-next-btn"
            disabled={isBusy}
            onClick={() => handleQuickStatus(item, step.next)}
          >
            {step.icon}
            <span>{step.label}</span>
          </button>
        </div>
      </div>
    );
  };

  const taskFormContent = (
    <Space direction="vertical" size={14} style={{ width: '100%' }}>
      {!editingTask && (
        <div>
          <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
            所属项目
          </div>
          <Select
            size={isMobile ? 'large' : 'middle'}
            showSearch
            optionFilterProp="label"
            value={formWorkspace}
            style={{ width: '100%' }}
            onChange={(v) => setFormWorkspace(v)}
            options={workspaces.map((w) => ({
              value: w.name,
              label: `${w.name} (${w.permission === 'RW' ? '可修改' : '只读'})`,
            }))}
          />
        </div>
      )}

      <div>
        <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
          任务标题
        </div>
        <Input
          size={isMobile ? 'large' : 'middle'}
          value={formTitle}
          onChange={(e) => setFormTitle(e.target.value)}
          placeholder="输入要完成的事情，例如：优化登录页加载速度"
        />
      </div>

      {isMobile ? (
        <Space direction="vertical" size={10} style={{ width: '100%' }}>
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
              优先级
            </div>
            <div className="mobile-prio-grid">
              {(Object.keys(PRIORITY_META) as TaskPriority[]).map((p) => {
                const active = formPriority === p;
                return (
                  <button
                    key={p}
                    type="button"
                    className={`mobile-grid-btn inline${active ? ' active' : ''}`}
                    onClick={() => setFormPriority(p)}
                  >
                    <span
                      className="mobile-status-dot"
                      style={{ background: active ? '#fff' : PRIORITY_META[p].stripeColor }}
                    />
                    <span>{PRIORITY_META[p].label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {editingTask && (
            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
                状态
              </div>
              <div className="mobile-status-grid">
                {COLUMNS.map((c) => {
                  const active = formStatus === c.status;
                  return (
                    <button
                      key={c.status}
                      type="button"
                      className={`mobile-grid-btn${active ? ' active' : ''}`}
                      onClick={() => setFormStatus(c.status)}
                    >
                      <span
                        className="mobile-status-dot"
                        style={{ background: active ? '#fff' : c.dotColor }}
                      />
                      <span>{c.label.replace('已完成', '完成').replace('进行中', '进行').replace('待验收', '验收')}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </Space>
      ) : (
        <Space size={12} wrap style={{ width: '100%' }}>
          {editingTask && (
            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                状态
              </div>
              <Select
                value={formStatus}
                style={{ width: 120 }}
                onChange={(v) => setFormStatus(v as TaskStatus)}
                options={COLUMNS.map((c) => ({
                  value: c.status,
                  label: c.label,
                }))}
              />
            </div>
          )}
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              优先级
            </div>
            <Select
              value={formPriority}
              style={{ width: 110 }}
              onChange={(v) => setFormPriority(v as TaskPriority)}
              options={(Object.keys(PRIORITY_META) as TaskPriority[]).map((p) => ({
                value: p,
                label: PRIORITY_META[p].label,
              }))}
            />
          </div>
        </Space>
      )}

      <div>
        <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
          需求说明（Markdown，验收标准可留空由 AI 自动判断）
        </div>
        <PromptLibraryPicker
          onInsert={(tpl) => {
            setFormBody((prev) => appendPromptToBody(prev, tpl));
            message.success(`已追加提示词「${tpl.title}」`);
          }}
        />
        <Input.TextArea
          rows={isMobile ? 6 : 8}
          value={formBody}
          onChange={(e) => setFormBody(e.target.value)}
          placeholder={TASK_BODY_PLACEHOLDER}
          style={{
            fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
            fontSize: isMobile ? 14 : 12,
          }}
        />
      </div>

      {editingTask && (
        <div>
          <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
            追加一条进展备注（可选，保存时自动带时间戳写入「## 进展记录」）
          </div>
          <Input
            value={formNote}
            onChange={(e) => setFormNote(e.target.value)}
            placeholder="例如：已验收通过，准备合并"
          />
        </div>
      )}

      {editingTask && (
        <div>
          <div
            className="text-12 text-secondary"
            style={{
              marginBottom: 6,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
            }}
          >
            <span>
              <FileTextOutlined style={{ marginRight: 4 }} />
              关联文件改动（{taskSnapshots.length}）
            </span>
          </div>
          {taskSnapsLoading ? (
            <Skeleton active paragraph={{ rows: 2 }} title={false} />
          ) : taskSnapshots.length === 0 ? (
            <div className="text-12 text-tertiary">
              暂无归属到此任务的文件改动（任务处于进行中时，AI 的文件写入/修改会自动绑定）。
            </div>
          ) : (
            <div className="task-snap-list">
              {taskSnapshots.map((s) => (
                <div key={s.id} className="task-snap-row">
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <Space size={6} wrap>
                      <Tag
                        color={
                          s.operation === 'delete'
                            ? 'red'
                            : s.operation === 'write'
                              ? 'blue'
                              : 'cyan'
                        }
                        style={{ margin: 0, fontSize: 11 }}
                      >
                        {s.operation}
                      </Tag>
                      <span
                        className="font-mono text-12"
                        style={{ wordBreak: 'break-all', color: 'var(--text-primary)' }}
                      >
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
                    onClick={() => handleOpenSnapshotDiff(s.id)}
                  >
                    Diff
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </Space>
  );

  if (workspaces.length === 0) {
    return (
      <Card>
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description="还没有项目文件夹，请先添加项目后再使用任务看板"
        />
      </Card>
    );
  }

  const totalOpen = tasks.filter((t) => t.status !== 'done').length;

  return (
    <Space direction="vertical" size={isMobile ? 10 : 14} style={{ width: '100%' }}>
      {isMobile ? (
        <div className="mobile-task-sticky-bar">
          {/* Project + Source dropdown row (no horizontal clipping) */}
          <div style={{ display: 'flex', gap: 8, width: '100%' }}>
            <Select
              size="middle"
              showSearch
              optionFilterProp="label"
              value={selectedWs}
              onChange={(v) => setSelectedWs(v)}
              style={{ flex: 1, minWidth: 0 }}
              options={[
                { value: 'all', label: `全部项目 (${totalOpen})` },
                ...workspaces.map((w) => {
                  const cnt = openCountsByWs[w.name] || 0;
                  return {
                    value: w.name,
                    label: cnt > 0 ? `${w.name} (${cnt})` : w.name,
                  };
                }),
              ]}
            />
            <Select
              size="middle"
              value={selectedSource}
              onChange={(v) => setSelectedSource(v as 'all' | 'manual' | 'remote')}
              style={{ width: 106, flexShrink: 0 }}
              options={[
                { value: 'all', label: '全部来源' },
                { value: 'manual', label: '手动任务' },
                { value: 'remote', label: '远端 Agent' },
              ]}
            />
          </div>

          {/* 5-column equal-width status grid (zero horizontal scrolling) */}
          <div className="mobile-status-grid" aria-label="按状态切换">
            {COLUMNS.map((c) => {
              const count = groupedByStatus[c.status].length;
              const active = mobileStatus === c.status;
              const shortLabel =
                c.status === 'in_progress'
                  ? '进行'
                  : c.status === 'in_review'
                    ? '验收'
                    : c.status === 'done'
                      ? '完成'
                      : c.label;
              return (
                <button
                  key={c.status}
                  type="button"
                  className={`mobile-grid-btn${active ? ' active' : ''}`}
                  onClick={() => setMobileStatus(c.status)}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                    <span
                      className="mobile-status-dot"
                      style={{ background: active ? '#ffffff' : c.dotColor }}
                    />
                    <span>{shortLabel}</span>
                  </span>
                  <span className="mobile-grid-btn-cnt">{count}</span>
                </button>
              );
            })}
          </div>

          {/* Compact search + group toggle + refresh row */}
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Input
              size="small"
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索任务标题或编号..."
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              style={{ flex: 1, borderRadius: 999 }}
            />
            {selectedWs === 'all' && (
              <Tooltip title={mobileGrouped ? '切换为平铺列表' : '按项目分组显示'}>
                <Button
                  size="small"
                  shape="circle"
                  type={mobileGrouped ? 'primary' : 'default'}
                  ghost={mobileGrouped}
                  icon={mobileGrouped ? <AppstoreOutlined /> : <UnorderedListOutlined />}
                  onClick={() => setMobileGrouped((g) => !g)}
                />
              </Tooltip>
            )}
            <Button
              size="small"
              shape="circle"
              icon={<ReloadOutlined />}
              loading={loading}
              onClick={loadAllTasks}
            />
          </div>
        </div>
      ) : (
        <div className="kanban-toolbar">
          <div className="kanban-filter-pills">
            <button
              type="button"
              className={`kanban-filter-pill${selectedWs === 'all' ? ' active' : ''}`}
              onClick={() => setSelectedWs('all')}
            >
              <span>全部项目</span>
              <span className="kanban-filter-pill-cnt">{totalOpen}</span>
            </button>
            {workspaces.map((w) => {
              const openCnt = openCountsByWs[w.name] || 0;
              const active = selectedWs === w.name;
              return (
                <button
                  key={w.name}
                  type="button"
                  className={`kanban-filter-pill${active ? ' active' : ''}`}
                  onClick={() => setSelectedWs(w.name)}
                >
                  <FolderOutlined style={{ fontSize: 12 }} />
                  <span>{w.name}</span>
                  {openCnt > 0 && <span className="kanban-filter-pill-cnt">{openCnt}</span>}
                </button>
              );
            })}
          </div>

          <Space size={8} wrap>
            <Tooltip title={showDone ? '点击隐藏「已完成」列' : '点击显示「已完成」列'}>
              <button
                type="button"
                className={`kanban-filter-pill${showDone ? ' active' : ''}`}
                style={{ padding: '4px 10px', fontSize: 12 }}
                onClick={() => {
                  const next = !showDone;
                  setShowDone(next);
                  try {
                    localStorage.setItem(SHOW_DONE_KEY, next ? 'true' : 'false');
                  } catch {}
                }}
              >
                <CheckOutlined style={{ fontSize: 11 }} />
                <span>已完成</span>
                <span className="kanban-filter-pill-cnt">{groupedByStatus.done.length}</span>
              </button>
            </Tooltip>
            <Select
              size="small"
              value={selectedSource}
              style={{ width: 108 }}
              onChange={(v) => setSelectedSource(v as 'all' | 'manual' | 'remote')}
              options={[
                { value: 'all', label: '全部来源' },
                { value: 'manual', label: '手动任务' },
                { value: 'remote', label: '远端 Agent' },
              ]}
            />
            <Select
              size="small"
              value={selectedPriority}
              style={{ width: 108 }}
              onChange={(v) => setSelectedPriority(v as 'all' | TaskPriority)}
              options={[
                { value: 'all', label: '全部优先级' },
                { value: 'urgent', label: '紧急' },
                { value: 'high', label: '高优先级' },
                { value: 'medium', label: '中优先级' },
                { value: 'low', label: '低优先级' },
              ]}
            />
            <Input
              size="small"
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索任务..."
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              style={{ width: 180, borderRadius: 999 }}
            />
            <Button
              size="small"
              icon={<ReloadOutlined />}
              loading={loading}
              onClick={loadAllTasks}
            >
              刷新
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<PlusOutlined />}
              onClick={() => openCreateModal('todo')}
            >
              新建任务
            </Button>
          </Space>
        </div>
      )}

      {loading && tasks.length === 0 ? (
        <Card>
          <Skeleton active paragraph={{ rows: 5 }} />
        </Card>
      ) : isMobile ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingBottom: 32 }}>
          {groupedByStatus[mobileStatus].length === 0 ? (
            <Card>
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description={`「${STATUS_LABELS[mobileStatus]}」下暂无任务`}
              >
                {mobileStatus === 'todo' && (
                  <Button
                    type="primary"
                    icon={<PlusOutlined />}
                    onClick={() => openCreateModal('todo')}
                  >
                    新建待办任务
                  </Button>
                )}
              </Empty>
            </Card>
          ) : selectedWs === 'all' && mobileGrouped ? (
            (() => {
              const byProject = new Map<string, KanbanTaskItem[]>();
              for (const t of groupedByStatus[mobileStatus]) {
                const arr = byProject.get(t.workspace) || [];
                arr.push(t);
                byProject.set(t.workspace, arr);
              }
              return Array.from(byProject.entries()).map(([wsName, items]) => (
                <div key={wsName} className="mobile-task-group">
                  <div
                    className="mobile-task-group-header"
                    onClick={() => {
                      const wsObj = wsMap[wsName];
                      if (wsObj && onOpenWorkspace) onOpenWorkspace(wsObj);
                    }}
                  >
                    <Space size={6}>
                      <FolderOutlined style={{ color: 'var(--color-primary)', fontSize: 13 }} />
                      <span className="text-13 fw-600 text-primary">{wsName}</span>
                    </Space>
                    <span className="text-12 text-tertiary">{items.length} 项</span>
                  </div>
                  <div className="mobile-task-group-body">
                    {items.map((item) => renderMobileTaskRow(item, false))}
                  </div>
                </div>
              ));
            })()
          ) : (
            <div className="mobile-task-group">
              <div className="mobile-task-group-body">
                {groupedByStatus[mobileStatus].map((item) =>
                  renderMobileTaskRow(item, selectedWs === 'all')
                )}
              </div>
            </div>
          )}
        </div>
      ) : (
        (() => {
          const visibleColumns = showDone
            ? COLUMNS
            : COLUMNS.filter((c) => c.status !== 'done');
          return (
            <div
              className="kanban-board-grid"
              style={{ ['--kanban-cols' as any]: visibleColumns.length }}
            >
              {visibleColumns.map((col) => {
                const colTasks = groupedByStatus[col.status];
                return (
                  <div key={col.status} className="kanban-col-v2">
                    <div
                      className="kanban-col-v2-accent"
                      style={{ background: col.dotColor }}
                    />
                    <div className="kanban-col-v2-head">
                      <Space size={8}>
                        <span
                          className="mobile-status-dot"
                          style={{ background: col.dotColor }}
                        />
                        <span className="text-13 fw-600 text-primary">{col.label}</span>
                        <span className="kanban-col-v2-count">{colTasks.length}</span>
                      </Space>
                      {col.status === 'todo' && (
                        <Tooltip title="快速新建待办任务">
                          <Button
                            size="small"
                            type="text"
                            icon={<PlusOutlined />}
                            onClick={() => openCreateModal('todo')}
                          />
                        </Tooltip>
                      )}
                    </div>

                    <div className="kanban-col-v2-body">
                      {colTasks.length === 0 ? (
                        <div className="kanban-col-v2-empty">暂无任务</div>
                      ) : (
                        colTasks.map(renderTaskCard)
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          );
        })()
      )}

      {/* Mobile Floating Action Button (Things 3 / Todoist Style) */}
      {isMobile && (
        <button
          type="button"
          className="mobile-task-fab"
          aria-label="新建任务"
          onClick={() => openCreateModal('todo')}
        >
          <PlusOutlined />
        </button>
      )}

      {/* Bottom Sheet on Phone, Modal on iPad/Desktop */}
      {isMobile ? (
        <Drawer
          open={modalOpen}
          placement="bottom"
          height="88vh"
          closable={false}
          rootClassName="mobile-sheet-drawer"
          onClose={() => setModalOpen(false)}
          styles={{
            body: {
              padding: '10px 16px 20px',
              display: 'flex',
              flexDirection: 'column',
            },
            footer: {
              padding: '10px 16px calc(10px + env(safe-area-inset-bottom, 0px))',
            },
          }}
          footer={
            <div style={{ display: 'flex', gap: 10 }}>
              <Button style={{ flex: 1 }} onClick={() => setModalOpen(false)}>
                取消
              </Button>
              <Button
                type="primary"
                style={{ flex: 2 }}
                loading={saving}
                onClick={handleSaveModal}
              >
                {editingTask ? '保存修改' : '创建任务'}
              </Button>
            </div>
          }
        >
          <div className="mobile-sheet-handle" />
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              marginBottom: 12,
            }}
          >
            <span className="text-16 fw-600 text-primary">
              {editingTask
                ? `编辑任务 ${editingTask.id}`
                : '新建项目任务'}
            </span>
            {editingTask && (
              <Tag color="geekblue" style={{ margin: 0 }}>
                {editingTask.workspace}
              </Tag>
            )}
          </div>
          <div style={{ flex: 1, overflowY: 'auto' }}>{taskFormContent}</div>
        </Drawer>
      ) : (
        <Modal
          open={modalOpen}
          title={
            editingTask
              ? `编辑任务 ${editingTask.id} — ${editingTask.workspace}`
              : '新建项目任务'
          }
          width={680}
          onCancel={() => setModalOpen(false)}
          footer={
            <Space>
              <Button onClick={() => setModalOpen(false)}>取消</Button>
              <Button type="primary" loading={saving} onClick={handleSaveModal}>
                保存为 Markdown
              </Button>
            </Space>
          }
        >
          {taskFormContent}
        </Modal>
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
