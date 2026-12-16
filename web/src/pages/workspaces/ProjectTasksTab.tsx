import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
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
  EditOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';

export type TaskStatus = 'todo' | 'in_progress' | 'in_review' | 'blocked' | 'done';
export type TaskPriority = 'low' | 'medium' | 'high' | 'urgent';

export interface ProjectTaskSummary {
  id: string;
  title: string;
  status: TaskStatus;
  priority: TaskPriority;
  branch: string;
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

const DEFAULT_TASK_BODY = `## 需求说明

描述需要实现的功能或修复的问题。

## 验收标准

- [ ] 完成代码修改并通过测试
`;

export interface ProjectTasksTabProps {
  workspaceName: string;
  onChanged?: () => void;
}

export const ProjectTasksTab: React.FC<ProjectTasksTabProps> = ({ workspaceName, onChanged }) => {
  const [tasks, setTasks] = useState<ProjectTaskSummary[]>([]);
  const [loading, setLoading] = useState(false);
  const [filterStatus, setFilterStatus] = useState<'all' | TaskStatus>('all');
  const [updatingId, setUpdatingId] = useState<string | null>(null);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [formTitle, setFormTitle] = useState('');
  const [formStatus, setFormStatus] = useState<TaskStatus>('todo');
  const [formPriority, setFormPriority] = useState<TaskPriority>('medium');
  const [formBranch, setFormBranch] = useState('');
  const [formBody, setFormBody] = useState('');
  const [formNote, setFormNote] = useState('');
  const [saving, setSaving] = useState(false);

  const loadTasks = useCallback(async () => {
    setLoading(true);
    try {
      const resp = await apiFetch<ProjectTasksResp>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks`
      );
      setTasks(resp.tasks || []);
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
    setFormBody(DEFAULT_TASK_BODY);
    setFormNote('');
    setModalOpen(true);
  };

  const openEditModal = async (item: ProjectTaskSummary) => {
    try {
      const resp = await apiFetch<{ task: ProjectTask }>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/tasks/${encodeURIComponent(item.id)}`
      );
      const t = resp.task;
      setEditingId(t.id);
      setFormTitle(t.title);
      setFormStatus(t.status);
      setFormPriority(t.priority);
      setFormBranch(t.branch || '');
      setFormBody(t.body || '');
      setFormNote('');
      setModalOpen(true);
    } catch (e: any) {
      message.error(`读取任务详情失败：${e.message}`);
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

  const copyPromptForAi = (item: ProjectTaskSummary) => {
    const prompt = `请使用 task_get 读取项目「${workspaceName}」的任务 ${item.id}（${item.title}），开始执行时先调用 task_update 将状态设为 in_progress；完成后调用 task_update 将状态设为 in_review 并通过 progress_note 写明变更摘要与验证结果。`;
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
          任务以 Markdown 文件存放在 <code>.mcp-server-box/tasks/T-*.md</code>，AI 可通过{' '}
          <code>task_list</code> / <code>task_get</code> / <code>task_update</code> 自动读取与回写状态。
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

      {tasks.length > 0 && (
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
      )}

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
          {filtered.map((item, idx) => (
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
                  <Tag color={PRIORITY_META[item.priority]?.color} style={{ margin: 0, fontSize: 11 }}>
                    {PRIORITY_META[item.priority]?.label ?? item.priority}
                  </Tag>
                  <Typography.Text
                    strong
                    delete={item.status === 'done'}
                    style={{ fontSize: 13.5, cursor: 'pointer' }}
                    onClick={() => openEditModal(item)}
                  >
                    {item.title}
                  </Typography.Text>
                  {item.branch && (
                    <Tag icon={<BranchesOutlined />} style={{ margin: 0, fontSize: 11 }}>
                      {item.branch}
                    </Tag>
                  )}
                </Space>
              </div>

              <Space size={6} style={{ flexShrink: 0 }}>
                <Select
                  size="small"
                  value={item.status}
                  loading={updatingId === item.id}
                  style={{ width: 92 }}
                  onChange={(val) => handleQuickStatus(item, val as TaskStatus)}
                  options={(Object.keys(STATUS_META) as TaskStatus[]).map((st) => ({
                    value: st,
                    label: STATUS_META[st].label,
                  }))}
                />
                <Tooltip title="复制给 AI 执行指令">
                  <Button
                    size="small"
                    type="text"
                    icon={<CopyOutlined />}
                    onClick={() => copyPromptForAi(item)}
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
          ))}
        </div>
      )}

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
                关联分支（可选，预留 Worktree 支持）
              </div>
              <Input
                value={formBranch}
                onChange={(e) => setFormBranch(e.target.value)}
                placeholder="例如：feat/rate-limit"
              />
            </div>
          </Space>

          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              任务正文（Markdown）
            </div>
            <Input.TextArea
              rows={11}
              value={formBody}
              onChange={(e) => setFormBody(e.target.value)}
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
        </Space>
      </Modal>
    </Space>
  );
};
