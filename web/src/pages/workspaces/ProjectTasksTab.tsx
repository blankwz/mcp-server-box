import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Skeleton,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BranchesOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  EditOutlined,
  FileTextOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
} from '@ant-design/icons';
import { SnapshotDiffResponse, SnapshotItem, apiFetch } from '../../api';
import { RelativeTime } from '../../components/ui';
import { useResponsive } from '../../utils/responsive';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { PromptLibraryPicker, appendPromptToBody } from './PromptLibraryPicker';

export type TaskStatus = 'todo' | 'in_progress' | 'in_review' | 'blocked' | 'done';
export type TaskPriority = 'low' | 'medium' | 'high' | 'urgent';

export interface ProjectTaskSummary {
  id: string;
  title: string;
  status: TaskStatus;
  priority: TaskPriority;
  branch: string;
  worktree_path?: string;
  source?: string;
  session_key?: string;
  checklist_total?: number;
  checklist_done?: number;
  created_at: string;
  updated_at: string;
  rel_path: string;
}

export interface ProjectTask extends ProjectTaskSummary {
  body: string;
}

export interface ProjectTasksResp {
  workspace: string;
  dir: string;
  tasks: ProjectTaskSummary[];
}

interface WorktreeInfo {
  path: string;
  head: string;
  branch: string;
  is_main: boolean;
  is_detached: boolean;
  task_id?: string | null;
}

interface WorktreesResp {
  workspace: string;
  is_git_repo: boolean;
  worktrees: WorktreeInfo[];
}

interface WorktreeDiffResp {
  task_id: string;
  worktree_workspace: string;
  summary: {
    path: string;
    branch: string;
    status_short: string;
    diff_stat: string;
    recent_commits: string;
  };
}

const STATUS_META: Record<TaskStatus, { label: string; color: string }> = {
  todo: { label: '待办', color: 'default' },
  in_progress: { label: '进行中', color: 'processing' },
  in_review: { label: '待验收', color: 'purple' },
  blocked: { label: '阻塞', color: 'error' },
  done: { label: '已完成', color: 'success' },
};

const PRIORITY_META: Record<TaskPriority, { label: string; color: string }> = {
  urgent: { label: '紧急', color: 'red' },
  high: { label: '高', color: 'orange' },
  medium: { label: '中', color: 'blue' },
  low: { label: '低', color: 'default' },
};

const TASK_BODY_PLACEHOLDER = `描述需要实现的功能或修复的问题即可（可选）。
验收标准无需手动填写；如未提供，AI 会自动制定合理的验收标准并完成自测。`;

export interface ProjectTasksTabProps {
  workspaceName: string;
  onChanged?: () => void;
}

export const ProjectTasksTab: React.FC<ProjectTasksTabProps> = ({ workspaceName, onChanged }) => {
  const { isMobile } = useResponsive();
  const [tasks, setTasks] = useState<ProjectTaskSummary[]>([]);
  const [isGitRepo, setIsGitRepo] = useState(false);
  const [liveWorktrees, setLiveWorktrees] = useState<Record<string, WorktreeInfo>>({});
  const [loading, setLoading] = useState(false);
  const [filterStatus, setFilterStatus] = useState<'all' | TaskStatus>('all');
  const [updatingId, setUpdatingId] = useState<string | null>(null);
  const [wtBusyId, setWtBusyId] = useState<string | null>(null);

  const [diffModal, setDiffModal] = useState<WorktreeDiffResp | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [formTitle, setFormTitle] = useState('');
  const [formStatus, setFormStatus] = useState<TaskStatus>('todo');
  const [formPriority, setFormPriority] = useState<TaskPriority>('medium');
  const [formBranch, setFormBranch] = useState('');
  const [formBody, setFormBody] = useState('');
  const [formNote, setFormNote] = useState('');
  const [saving, setSaving] = useState(false);

  const [taskSnapshots, setTaskSnapshots] = useState<SnapshotItem[]>([]);
  const [taskSnapsLoading, setTaskSnapsLoading] = useState(false);
  const [snapDiffOpen, setSnapDiffOpen] = useState(false);
  const [snapDiffLoading, setSnapDiffLoading] = useState(false);
  const [snapDiffData, setSnapDiffData] = useState<SnapshotDiffResponse | null>(null);

  const loadTasks = useCallback(async () => {
    setLoading(true);
    try {
      const [tasksResp, wtResp] = await Promise.all([
        apiFetch<ProjectTasksResp>(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks`
        ),
        apiFetch<WorktreesResp>(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/worktrees`
        ).catch(() => ({ workspace: workspaceName, is_git_repo: false, worktrees: [] })),
      ]);
      setTasks(tasksResp.tasks || []);
      setIsGitRepo(Boolean(wtResp.is_git_repo));
      const wtMap: Record<string, WorktreeInfo> = {};
      for (const w of wtResp.worktrees || []) {
        if (w.task_id) {
          wtMap[w.task_id] = w;
        }
      }
      setLiveWorktrees(wtMap);
    } catch (e: any) {
      message.error(`加载待办任务失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, [workspaceName]);

  useEffect(() => {
    loadTasks();
  }, [loadTasks]);

  const counts = useMemo(() => {
    const c = { all: tasks.length, todo: 0, in_progress: 0, in_review: 0, blocked: 0, done: 0 };
    for (const t of tasks) {
      if (t.status in c) {
        c[t.status] += 1;
      }
    }
    return c;
  }, [tasks]);

  const filtered = useMemo(() => {
    if (filterStatus === 'all') return tasks;
    return tasks.filter((t) => t.status === filterStatus);
  }, [tasks, filterStatus]);

  const openCreateModal = () => {
    setEditingId(null);
    setFormTitle('');
    setFormStatus('todo');
    setFormPriority('medium');
    setFormBranch('');
    setFormBody('');
    setFormNote('');
    setTaskSnapshots([]);
    setModalOpen(true);
  };

  const openEditModal = async (item: ProjectTaskSummary) => {
    try {
      setTaskSnapsLoading(true);
      setTaskSnapshots([]);
      const [resp, snapsResp] = await Promise.all([
        apiFetch<{ task: ProjectTask }>(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}`
        ),
        apiFetch<{ snapshots: SnapshotItem[] }>(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}/snapshots`
        ).catch(() => ({ snapshots: [] as SnapshotItem[] })),
      ]);
      const t = resp.task;
      setEditingId(t.id);
      setFormTitle(t.title);
      setFormStatus(t.status);
      setFormPriority(t.priority);
      setFormBranch(t.branch || '');
      setFormBody(t.body || '');
      setTaskSnapshots(snapsResp.snapshots || []);
      setFormNote('');
      setModalOpen(true);
    } catch (e: any) {
      message.error(`读取任务详情失败：${e.message}`);
    } finally {
      setTaskSnapsLoading(false);
    }
  };

  const handleSaveModal = async () => {
    const title = formTitle.trim();
    if (!title) {
      message.warning('请填写任务标题');
      return;
    }
    setSaving(true);
    try {
      if (editingId) {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(editingId)}`,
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
        message.success(`已更新任务 ${editingId}`);
      } else {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks`, {
          method: 'POST',
          body: JSON.stringify({
            title,
            priority: formPriority,
            branch: formBranch,
            body: formBody,
          }),
        });
        message.success('已创建项目任务');
      }
      setModalOpen(false);
      await loadTasks();
      onChanged?.();
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSaving(false);
    }
  };

  const handleQuickStatus = async (item: ProjectTaskSummary, nextStatus: TaskStatus) => {
    setUpdatingId(item.id);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({ status: nextStatus }),
        }
      );
      message.success(`${item.id} 已切换为「${STATUS_META[nextStatus].label}」`);
      await loadTasks();
      onChanged?.();
    } catch (e: any) {
      message.error(`更新状态失败：${e.message}`);
    } finally {
      setUpdatingId(null);
    }
  };

  const handleDelete = async (item: ProjectTaskSummary) => {
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}`,
        { method: 'DELETE' }
      );
      message.success(`已删除任务 ${item.id}`);
      await loadTasks();
      onChanged?.();
    } catch (e: any) {
      message.error(`删除失败：${e.message}`);
    }
  };

  const handleCreateWorktree = async (item: ProjectTaskSummary) => {
    setWtBusyId(item.id);
    try {
      const resp = await apiFetch<{ branch: string; worktree_workspace: string }>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}/worktree`,
        {
          method: 'POST',
          body: JSON.stringify({ branch: item.branch || undefined }),
        }
      );
      message.success(`已创建隔离 Worktree（分支 ${resp.branch}，工作区 ${resp.worktree_workspace}）`);
      await loadTasks();
      onChanged?.();
    } catch (e: any) {
      message.error(`创建 Worktree 失败：${e.message}`);
    } finally {
      setWtBusyId(null);
    }
  };

  const handleOpenDiff = async (item: ProjectTaskSummary) => {
    setDiffLoading(true);
    try {
      const resp = await apiFetch<WorktreeDiffResp>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}/worktree/diff`
      );
      setDiffModal(resp);
    } catch (e: any) {
      message.error(`读取 Worktree 变更失败：${e.message}`);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleRemoveWorktree = async (taskId: string, force = false) => {
    setWtBusyId(taskId);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(taskId)}/worktree?force=${force ? 'true' : 'false'}`,
        { method: 'DELETE' }
      );
      message.success(`已清理任务 ${taskId} 的隔离 Worktree`);
      if (diffModal?.task_id === taskId) {
        setDiffModal(null);
      }
      await loadTasks();
      onChanged?.();
    } catch (e: any) {
      message.error(`清理失败：${e.message}`);
    } finally {
      setWtBusyId(null);
    }
  };

  const copyPromptForAi = (item: ProjectTaskSummary, hasWt: boolean) => {
    const wtPart = hasWt
      ? `请将文件读写与命令工具的 workspace 参数设为「${workspaceName}@${item.id}」（已在独立 Git Worktree 分支隔离，不会影响主目录）。`
      : '单 Agent 执行默认直接在主工作区修改，无需新建分支或 Worktree。';
    const prompt = `请使用 task_get 读取项目「${workspaceName}」的任务 ${item.id}（${item.title}），开始执行时先调用 task_update 将状态设为 in_progress；${wtPart}若任务包含多个需求请先拆分为「## 拆解子任务」检查清单（- [ ]）并通过 task_update 写入正文，每完成验证一项勾选 - [x]；若未填写验收标准请自行制定合理标准并完成自测，全部子任务确认通过后再调用 task_update 将状态设为 in_review 并写明 progress_note。`;
    navigator.clipboard?.writeText(prompt);
    message.success(`已复制任务 ${item.id} 的 AI 执行指令`);
  };

  return (
    <Space direction="vertical" size={14} style={{ width: '100%' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          flexWrap: 'wrap',
        }}
      >
        <Typography.Text type="secondary" style={{ fontSize: 12 }}>
          任务保存在 <code>.mcp-server-box/tasks/T-*.md</code>；单 Agent 默认直接在主目录执行，多 Agent 并行时可按需创建独立 <code>Worktree</code>。
        </Typography.Text>
        <Space size={6}>
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadTasks}>
            刷新
          </Button>
          <Button size="small" type="primary" icon={<PlusOutlined />} onClick={openCreateModal}>
            新建任务
          </Button>
        </Space>
      </div>

      {tasks.length > 0 &&
        (isMobile ? (
          <div className="mobile-status-grid-3">
            {(
              [
                { value: 'all', label: '全部', cnt: counts.all },
                { value: 'todo', label: '待办', cnt: counts.todo },
                { value: 'in_progress', label: '进行中', cnt: counts.in_progress },
                { value: 'in_review', label: '待验收', cnt: counts.in_review },
                { value: 'blocked', label: '阻塞', cnt: counts.blocked },
                { value: 'done', label: '已完成', cnt: counts.done },
              ] as const
            ).map((opt) => (
              <button
                key={opt.value}
                type="button"
                className={`mobile-grid-btn inline${filterStatus === opt.value ? ' active' : ''}`}
                onClick={() => setFilterStatus(opt.value)}
              >
                <span>{opt.label}</span>
                <span className="mobile-grid-btn-cnt">{opt.cnt}</span>
              </button>
            ))}
          </div>
        ) : (
          <Segmented
            size="small"
            value={filterStatus}
            onChange={(v) => setFilterStatus(v as 'all' | TaskStatus)}
            options={[
              { label: `全部 (${counts.all})`, value: 'all' },
              { label: `待办 (${counts.todo})`, value: 'todo' },
              { label: `进行中 (${counts.in_progress})`, value: 'in_progress' },
              { label: `待验收 (${counts.in_review})`, value: 'in_review' },
              { label: `阻塞 (${counts.blocked})`, value: 'blocked' },
              { label: `已完成 (${counts.done})`, value: 'done' },
            ]}
          />
        ))}

      {loading && tasks.length === 0 ? (
        <Skeleton active paragraph={{ rows: 3 }} />
      ) : tasks.length === 0 ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description="当前项目还没有待办任务，点击右上角「新建任务」或让 AI 调用 task_create 添加"
        />
      ) : filtered.length === 0 ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="该状态下暂无任务" />
      ) : (
        <div
          style={{
            borderRadius: 8,
            border: '1px solid var(--border-subtle)',
            background: 'var(--bg-subtle)',
            overflow: 'hidden',
          }}
        >
          {filtered.map((item, idx) => {
            const wt = liveWorktrees[item.id];
            const hasWt = Boolean(wt);
            return (
              <div
                key={item.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 10,
                  padding: '10px 12px',
                  borderBottom:
                    idx < filtered.length - 1 ? '1px solid var(--border-subtle)' : 'none',
                  opacity: item.status === 'done' ? 0.65 : 1,
                }}
              >
                <div style={{ minWidth: 0, flex: 1 }}>
                  <Space size={6} wrap>
                    <Tag className="font-mono" style={{ margin: 0, fontSize: 11 }}>
                      {item.id}
                    </Tag>
                    <Tag
                      color={PRIORITY_META[item.priority]?.color}
                      style={{ margin: 0, fontSize: 11 }}
                    >
                      {PRIORITY_META[item.priority]?.label ?? item.priority}
                    </Tag>
                    {item.source && (
                      <Tag
                        color="purple"
                        icon={<RobotOutlined />}
                        style={{ margin: 0, fontSize: 11 }}
                      >
                        {item.source}
                      </Tag>
                    )}
                    <Typography.Text
                      strong
                      delete={item.status === 'done'}
                      style={{ fontSize: 13.5, cursor: 'pointer' }}
                      onClick={() => openEditModal(item)}
                    >
                      {item.title}
                    </Typography.Text>
                    {hasWt ? (
                      <Tooltip title={`隔离目录：${wt.path}（工作区：${workspaceName}@${item.id}）`}>
                        <Tag
                          color="cyan"
                          icon={<BranchesOutlined />}
                          style={{ margin: 0, fontSize: 11, cursor: 'pointer' }}
                          onClick={() => handleOpenDiff(item)}
                        >
                          Worktree: {wt.branch || item.branch}
                        </Tag>
                      </Tooltip>
                    ) : (
                      item.branch && (
                        <Tag icon={<BranchesOutlined />} style={{ margin: 0, fontSize: 11 }}>
                          {item.branch}
                        </Tag>
                      )
                    )}
                  </Space>
                </div>

                <Space size={4} style={{ flexShrink: 0 }}>
                  <Select
                    size="small"
                    value={item.status}
                    loading={updatingId === item.id}
                    style={{ width: 88 }}
                    onChange={(val) => handleQuickStatus(item, val as TaskStatus)}
                    options={(Object.keys(STATUS_META) as TaskStatus[]).map((st) => ({
                      value: st,
                      label: STATUS_META[st].label,
                    }))}
                  />
                  {isGitRepo && !hasWt && (
                    <Tooltip title="为此任务创建独立 Git Worktree 隔离目录">
                      <Button
                        size="small"
                        type="text"
                        icon={<BranchesOutlined />}
                        loading={wtBusyId === item.id}
                        onClick={() => handleCreateWorktree(item)}
                      />
                    </Tooltip>
                  )}
                  {hasWt && (
                    <Tooltip title="查看 Worktree 变更与清理">
                      <Button
                        size="small"
                        type="text"
                        icon={<DiffOutlined />}
                        loading={diffLoading}
                        onClick={() => handleOpenDiff(item)}
                      />
                    </Tooltip>
                  )}
                  <Tooltip title="复制给 AI 执行指令">
                    <Button
                      size="small"
                      type="text"
                      icon={<CopyOutlined />}
                      onClick={() => copyPromptForAi(item, hasWt)}
                    />
                  </Tooltip>
                  <Tooltip title="编辑任务详情">
                    <Button
                      size="small"
                      type="text"
                      icon={<EditOutlined />}
                      onClick={() => openEditModal(item)}
                    />
                  </Tooltip>
                  <Popconfirm
                    title={`确认删除任务 ${item.id}？`}
                    description={`将删除项目中的 ${item.rel_path} 文件，无法撤销。`}
                    okText="确认删除"
                    cancelText="取消"
                    okButtonProps={{ danger: true }}
                    onConfirm={() => handleDelete(item)}
                  >
                    <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              </div>
            );
          })}
        </div>
      )}

      <Modal
        open={!!diffModal}
        title={diffModal ? `Worktree 隔离环境 — ${diffModal.task_id}` : ''}
        width={700}
        onCancel={() => setDiffModal(null)}
        footer={
          diffModal ? (
            <Space>
              <Popconfirm
                title={`清理 ${diffModal.task_id} 的隔离 Worktree？`}
                description="将移除独立工作目录（保留分支），若存在未提交改动请使用强制清理。"
                okText="确认清理"
                cancelText="取消"
                onConfirm={() => handleRemoveWorktree(diffModal.task_id, false)}
              >
                <Button loading={wtBusyId === diffModal.task_id}>清理 Worktree</Button>
              </Popconfirm>
              <Popconfirm
                title={`强制清理 ${diffModal.task_id} 的 Worktree？`}
                description="将丢弃该隔离目录中尚未提交的改动并移除目录，无法撤销。"
                okText="强制清理"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => handleRemoveWorktree(diffModal.task_id, true)}
              >
                <Button danger loading={wtBusyId === diffModal.task_id}>
                  强制清理
                </Button>
              </Popconfirm>
              <Button type="primary" onClick={() => setDiffModal(null)}>
                关闭
              </Button>
            </Space>
          ) : null
        }
      >
        {diffModal && (
          <Space direction="vertical" size={14} style={{ width: '100%' }}>
            <Descriptions size="small" bordered column={1}>
              <Descriptions.Item label="MCP 工作区标识">
                <Typography.Text code copyable>
                  {diffModal.worktree_workspace}
                </Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="分支">
                <Tag color="cyan" icon={<BranchesOutlined />} style={{ margin: 0 }}>
                  {diffModal.summary.branch}
                </Tag>
              </Descriptions.Item>
              <Descriptions.Item label="本机路径">
                <Typography.Text code copyable className="font-mono text-12">
                  {diffModal.summary.path}
                </Typography.Text>
              </Descriptions.Item>
            </Descriptions>

            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                未提交改动（git status --short）
              </div>
              <pre
                style={{
                  margin: 0,
                  padding: '8px 10px',
                  borderRadius: 6,
                  background: 'var(--bg-subtle)',
                  border: '1px solid var(--border-subtle)',
                  fontSize: 12,
                  maxHeight: 140,
                  overflow: 'auto',
                }}
              >
                {diffModal.summary.status_short || '（工作区干净，无未提交改动）'}
              </pre>
            </div>

            {diffModal.summary.diff_stat && (
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  改动统计（git diff --stat）
                </div>
                <pre
                  style={{
                    margin: 0,
                    padding: '8px 10px',
                    borderRadius: 6,
                    background: 'var(--bg-subtle)',
                    border: '1px solid var(--border-subtle)',
                    fontSize: 12,
                    maxHeight: 140,
                    overflow: 'auto',
                  }}
                >
                  {diffModal.summary.diff_stat}
                </pre>
              </div>
            )}

            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                最近提交（git log -n 5）
              </div>
              <pre
                style={{
                  margin: 0,
                  padding: '8px 10px',
                  borderRadius: 6,
                  background: 'var(--bg-subtle)',
                  border: '1px solid var(--border-subtle)',
                  fontSize: 12,
                  maxHeight: 120,
                  overflow: 'auto',
                }}
              >
                {diffModal.summary.recent_commits || '（暂无提交）'}
              </pre>
            </div>
          </Space>
        )}
      </Modal>

      {isMobile ? (
        <Drawer
          open={modalOpen}
          placement="bottom"
          height="86vh"
          closable={false}
          rootClassName="mobile-sheet-drawer"
          onClose={() => setModalOpen(false)}
          styles={{
            body: { padding: '10px 16px 20px', display: 'flex', flexDirection: 'column' },
            footer: { padding: '10px 16px calc(10px + env(safe-area-inset-bottom, 0px))' },
          }}
          footer={
            <div style={{ display: 'flex', gap: 10 }}>
              <Button style={{ flex: 1 }} onClick={() => setModalOpen(false)}>
                取消
              </Button>
              <Button type="primary" style={{ flex: 2 }} loading={saving} onClick={handleSaveModal}>
                保存为 Markdown
              </Button>
            </div>
          }
        >
          <div className="mobile-sheet-handle" />
          <div className="text-16 fw-600 text-primary" style={{ marginBottom: 12 }}>
            {editingId ? `编辑任务 ${editingId}` : `新建项目任务 — ${workspaceName}`}
          </div>
          <div style={{ flex: 1, overflowY: 'auto' }}>
            <Space direction="vertical" size={12} style={{ width: '100%' }}>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  任务标题
                </div>
                <Input
                  size="large"
                  value={formTitle}
                  onChange={(e) => setFormTitle(e.target.value)}
                  placeholder="例如：给登录接口增加 IP 限流"
                />
              </div>

              <Space size={12} wrap style={{ width: '100%' }}>
                {editingId && (
                  <div>
                    <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                      状态
                    </div>
                    <Select
                      value={formStatus}
                      style={{ width: 120 }}
                      onChange={(v) => setFormStatus(v as TaskStatus)}
                      options={(Object.keys(STATUS_META) as TaskStatus[]).map((st) => ({
                        value: st,
                        label: STATUS_META[st].label,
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
                  rows={6}
                  value={formBody}
                  onChange={(e) => setFormBody(e.target.value)}
                  placeholder={TASK_BODY_PLACEHOLDER}
                  style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 14 }}
                />
              </div>

              {editingId && (
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                    追加进展备注（可选）
                  </div>
                  <Input
                    value={formNote}
                    onChange={(e) => setFormNote(e.target.value)}
                    placeholder="例如：已验收通过，准备合并"
                  />
                </div>
              )}

              {editingId && (
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
                    <FileTextOutlined style={{ marginRight: 4 }} />
                    关联文件改动（{taskSnapshots.length}）
                  </div>
                  {taskSnapsLoading ? (
                    <Skeleton active paragraph={{ rows: 2 }} title={false} />
                  ) : taskSnapshots.length === 0 ? (
                    <div className="text-12 text-tertiary">暂无归属到此任务的文件改动。</div>
                  ) : (
                    <div className="task-snap-list">
                      {taskSnapshots.map((s) => (
                        <div key={s.id} className="task-snap-row">
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <Space size={6} wrap>
                              <Tag color={s.operation === 'delete' ? 'red' : 'cyan'} style={{ margin: 0, fontSize: 11 }}>
                                {s.operation}
                              </Tag>
                              <span className="font-mono text-12" style={{ wordBreak: 'break-all' }}>
                                {s.rel_path}
                              </span>
                            </Space>
                            <div className="text-11 text-tertiary" style={{ marginTop: 2 }}>
                              <RelativeTime value={s.timestamp} />
                            </div>
                          </div>
                          <Button
                            size="small"
                            icon={<DiffOutlined />}
                            onClick={async () => {
                              setSnapDiffOpen(true);
                              setSnapDiffLoading(true);
                              setSnapDiffData(null);
                              try {
                                setSnapDiffData(
                                  await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${s.id}/diff`)
                                );
                              } catch (e: any) {
                                message.error(e.message);
                              } finally {
                                setSnapDiffLoading(false);
                              }
                            }}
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
          </div>
        </Drawer>
      ) : (
        <Modal
          open={modalOpen}
          title={editingId ? `编辑任务 ${editingId}` : `新建项目任务 — ${workspaceName}`}
          width={720}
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
          <Space direction="vertical" size={12} style={{ width: '100%' }}>
            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                任务标题
              </div>
              <Input
                value={formTitle}
                onChange={(e) => setFormTitle(e.target.value)}
                placeholder="例如：给登录接口增加 IP 限流"
              />
            </div>

            <Space size={12} wrap style={{ width: '100%' }}>
              {editingId && (
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                    状态
                  </div>
                  <Select
                    value={formStatus}
                    style={{ width: 120 }}
                    onChange={(v) => setFormStatus(v as TaskStatus)}
                    options={(Object.keys(STATUS_META) as TaskStatus[]).map((st) => ({
                      value: st,
                      label: STATUS_META[st].label,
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
              <div style={{ flex: 1, minWidth: 200 }}>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  多 Agent 隔离分支（可选，单 Agent 默认无需分支）
                </div>
                <Input
                  value={formBranch}
                  onChange={(e) => setFormBranch(e.target.value)}
                  placeholder="留空则直接在当前分支执行"
                />
              </div>
            </Space>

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
                rows={9}
                value={formBody}
                onChange={(e) => setFormBody(e.target.value)}
                placeholder={TASK_BODY_PLACEHOLDER}
                style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 12 }}
              />
            </div>

            {editingId && (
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

            {editingId && (
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
                  <FileTextOutlined style={{ marginRight: 4 }} />
                  关联文件改动（{taskSnapshots.length}）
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
                            <Tag color={s.operation === 'delete' ? 'red' : 'cyan'} style={{ margin: 0, fontSize: 11 }}>
                              {s.operation}
                            </Tag>
                            <span className="font-mono text-12" style={{ wordBreak: 'break-all' }}>
                              {s.rel_path}
                            </span>
                          </Space>
                          <div className="text-11 text-tertiary" style={{ marginTop: 2 }}>
                            <RelativeTime value={s.timestamp} />
                          </div>
                        </div>
                        <Button
                          size="small"
                          icon={<DiffOutlined />}
                          onClick={async () => {
                            setSnapDiffOpen(true);
                            setSnapDiffLoading(true);
                            setSnapDiffData(null);
                            try {
                              setSnapDiffData(
                                await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${s.id}/diff`)
                              );
                            } catch (e: any) {
                              message.error(e.message);
                            } finally {
                              setSnapDiffLoading(false);
                            }
                          }}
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
        </Modal>
      )}

      <SnapshotDiffDrawer
        open={snapDiffOpen}
        loading={snapDiffLoading}
        data={snapDiffData}
        onClose={() => setSnapDiffOpen(false)}
      />
    </Space>
  );
};
