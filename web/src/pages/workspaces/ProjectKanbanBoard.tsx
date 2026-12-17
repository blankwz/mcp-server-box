import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Badge,
  Button,
  Card,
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
  FolderOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import { RelativeTime } from '../../components/ui';
import { useResponsive } from '../../utils/responsive';
import { PromptLibraryPicker, appendPromptToBody } from './PromptLibraryPicker';
import type {
  ProjectTask,
  ProjectTaskSummary,
  ProjectTasksResp,
  TaskPriority,
  TaskStatus,
} from './ProjectTasksTab';

const LAST_TASK_WS_KEY = 'mcp_box_last_task_workspace';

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

const PRIORITY_META: Record<TaskPriority, { label: string; color: string }> = {
  urgent: { label: '紧急', color: 'red' },
  high: { label: '高', color: 'orange' },
  medium: { label: '中', color: 'blue' },
  low: { label: '低', color: 'default' },
};

const STATUS_LABELS: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  in_review: '待验收',
  blocked: '阻塞',
  done: '已完成',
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
  const [mobileStatus, setMobileStatus] = useState<TaskStatus>('todo');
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
      if (!kw) return true;
      return (
        t.id.toLowerCase().includes(kw) ||
        t.title.toLowerCase().includes(kw) ||
        t.workspace.toLowerCase().includes(kw)
      );
    });
  }, [tasks, selectedWs, keyword]);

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
    setModalOpen(true);
  };

  const openEditModal = async (item: KanbanTaskItem) => {
    try {
      const resp = await apiFetch<{ task: ProjectTask }>(
        `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`
      );
      const t = resp.task;
      setEditingTask({ workspace: item.workspace, id: t.id });
      setFormWorkspace(item.workspace);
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
      ? `请将文件读写与命令工具的 workspace 参数设为「${item.workspace}@${item.id}」（已在独立 Git Worktree 分支隔离）。`
      : '单 Agent 执行默认直接在主工作区修改，无需新建分支或 Worktree。';
    const prompt = `请使用 task_get 读取项目「${item.workspace}」的任务 ${item.id}（${item.title}），开始执行时先调用 task_update 将状态设为 in_progress；${wtPart}若任务未填写验收标准请自行制定合理标准并完成自测，完成后调用 task_update 将状态设为 in_review 并通过 progress_note 写明变更摘要与验证结果。`;
    navigator.clipboard?.writeText(prompt);
    message.success(`已复制 ${item.workspace} / ${item.id} 的 AI 执行指令`);
  };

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

  return (
    <Space direction="vertical" size={14} style={{ width: '100%' }}>
      <Card size="small" styles={{ body: { padding: '12px 14px' } }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
            flexWrap: 'wrap',
          }}
        >
          <Space size={8} wrap>
            <Button
              size="small"
              type={selectedWs === 'all' ? 'primary' : 'default'}
              onClick={() => setSelectedWs('all')}
            >
              全部项目 ({tasks.filter((t) => t.status !== 'done').length})
            </Button>
            {workspaces.map((w) => {
              const openCnt = openCountsByWs[w.name] || 0;
              const active = selectedWs === w.name;
              return (
                <Button
                  key={w.name}
                  size="small"
                  type={active ? 'primary' : 'default'}
                  icon={<FolderOutlined />}
                  onClick={() => setSelectedWs(w.name)}
                >
                  {w.name}
                  {openCnt > 0 ? ` (${openCnt})` : ''}
                </Button>
              );
            })}
          </Space>

          <Space size={8} wrap>
            <Input
              size="small"
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索任务标题或编号"
              value={keyword}
              onChange={(e) => setKeyword(e.target.value)}
              style={{ width: 190 }}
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
      </Card>

      {loading && tasks.length === 0 ? (
        <Card>
          <Skeleton active paragraph={{ rows: 5 }} />
        </Card>
      ) : (
        <>
          {isMobile && (
            <Segmented
              block
              size="small"
              value={mobileStatus}
              onChange={(v) => setMobileStatus(v as TaskStatus)}
              options={COLUMNS.map((c) => ({
                value: c.status,
                label: `${c.label} ${groupedByStatus[c.status].length}`,
              }))}
            />
          )}
          <div
            className={isMobile ? undefined : 'kanban-board-grid'}
            style={
              isMobile
                ? { display: 'flex', flexDirection: 'column', gap: 10 }
                : undefined
            }
          >
            {(isMobile ? COLUMNS.filter((c) => c.status === mobileStatus) : COLUMNS).map((col) => {
              const colTasks = groupedByStatus[col.status];
              return (
                <div
                  key={col.status}
                  className="kanban-board-col"
                  style={{
                    background: 'var(--bg-subtle)',
                    border: '1px solid var(--border-subtle)',
                    borderRadius: 10,
                    padding: 10,
                    minHeight: isMobile ? 220 : 340,
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 8,
                  }}
                >
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '2px 4px 6px',
                    borderBottom: '1px solid var(--border-subtle)',
                  }}
                >
                  <Space size={8}>
                    <span
                      style={{
                        width: 8,
                        height: 8,
                        borderRadius: '50%',
                        background: col.dotColor,
                        display: 'inline-block',
                      }}
                    />
                    <span className="text-13 fw-600 text-primary">{col.label}</span>
                    <Badge
                      count={colTasks.length}
                      showZero
                      style={{
                        backgroundColor: 'var(--bg-elevated)',
                        color: 'var(--text-secondary)',
                        boxShadow: 'none',
                        border: '1px solid var(--border-subtle)',
                      }}
                    />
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

                {colTasks.length === 0 ? (
                  <div
                    className="text-12 text-tertiary"
                    style={{
                      textAlign: 'center',
                      padding: '28px 8px',
                    }}
                  >
                    暂无任务
                  </div>
                ) : (
                  colTasks.map((item) => {
                    const pMeta = PRIORITY_META[item.priority] || PRIORITY_META.medium;
                    const cardKey = `${item.workspace}:${item.id}`;
                    const wsObj = wsMap[item.workspace];
                    return (
                      <div
                        key={cardKey}
                        style={{
                          background: 'var(--bg-elevated)',
                          border: '1px solid var(--border-subtle)',
                          borderRadius: 8,
                          padding: '10px 10px 8px',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 8,
                        }}
                      >
                        <div
                          style={{
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: 4,
                            flexWrap: 'wrap',
                          }}
                        >
                          <Space size={4} wrap>
                            <Typography.Text
                              code
                              style={{ fontSize: 11, margin: 0 }}
                            >
                              {item.id}
                            </Typography.Text>
                            <Tag
                              color={pMeta.color}
                              style={{ margin: 0, fontSize: 11, lineHeight: '18px' }}
                            >
                              {pMeta.label}
                            </Tag>
                          </Space>
                          <Tooltip title={`点击查看项目「${item.workspace}」详情`}>
                            <Tag
                              color="geekblue"
                              style={{
                                margin: 0,
                                fontSize: 11,
                                lineHeight: '18px',
                                cursor: wsObj && onOpenWorkspace ? 'pointer' : 'default',
                                maxWidth: 110,
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                              }}
                              onClick={() => wsObj && onOpenWorkspace?.(wsObj)}
                            >
                              {item.workspace}
                            </Tag>
                          </Tooltip>
                        </div>

                        <div
                          className="text-13 fw-600 text-primary"
                          style={{
                            cursor: 'pointer',
                            lineHeight: 1.4,
                            wordBreak: 'break-word',
                          }}
                          onClick={() => openEditModal(item)}
                        >
                          {item.title}
                        </div>

                        {(item.branch || item.worktree_path || item.updated_at) && (
                          <div
                            style={{
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'space-between',
                              gap: 6,
                              flexWrap: 'wrap',
                            }}
                          >
                            {item.branch || item.worktree_path ? (
                              <Tag
                                color="cyan"
                                icon={<BranchesOutlined />}
                                style={{ margin: 0, fontSize: 11, lineHeight: '18px' }}
                              >
                                {item.branch || 'worktree'}
                              </Tag>
                            ) : (
                              <span />
                            )}
                            {item.updated_at && (
                              <span className="text-12 text-tertiary">
                                <RelativeTime value={item.updated_at} />
                              </span>
                            )}
                          </div>
                        )}

                        <div
                          style={{
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: 4,
                            paddingTop: 6,
                            borderTop: '1px solid var(--border-subtle)',
                          }}
                        >
                          <Select
                            size="small"
                            value={item.status}
                            loading={updatingKey === cardKey}
                            style={{ width: 92 }}
                            onChange={(v) => handleQuickStatus(item, v as TaskStatus)}
                            options={COLUMNS.map((c) => ({
                              value: c.status,
                              label: c.label,
                            }))}
                          />
                          <Space size={2}>
                            <Tooltip title="复制给 AI 执行的指令">
                              <Button
                                size="small"
                                type="text"
                                icon={<CopyOutlined />}
                                onClick={() => copyPromptForAi(item)}
                              />
                            </Tooltip>
                            <Tooltip title="查看 / 编辑任务">
                              <Button
                                size="small"
                                type="text"
                                icon={<EditOutlined />}
                                onClick={() => openEditModal(item)}
                              />
                            </Tooltip>
                            <Popconfirm
                              title={`删除任务 ${item.id}？`}
                              description={`将删除 ${item.workspace} 中的 ${item.rel_path}，无法撤销。`}
                              okText="确认删除"
                              cancelText="取消"
                              okButtonProps={{ danger: true }}
                              onConfirm={() => handleDelete(item)}
                            >
                              <Button
                                size="small"
                                type="text"
                                danger
                                icon={<DeleteOutlined />}
                              />
                            </Popconfirm>
                          </Space>
                        </div>
                      </div>
                    );
                  })
                )}
              </div>
              );
            })}
          </div>
        </>
      )}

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
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          {!editingTask && (
            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                所属项目
              </div>
              <Select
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
              value={formTitle}
              onChange={(e) => setFormTitle(e.target.value)}
              placeholder="例如：给登录接口增加 IP 限流"
            />
          </div>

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
              rows={8}
              value={formBody}
              onChange={(e) => setFormBody(e.target.value)}
              placeholder={TASK_BODY_PLACEHOLDER}
              style={{
                fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                fontSize: 12,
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
        </Space>
      </Modal>
    </Space>
  );
};
