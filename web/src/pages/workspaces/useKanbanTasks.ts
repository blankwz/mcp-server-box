import { useCallback, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
import { SnapshotDiffResponse, SnapshotItem, WorkspaceItem, apiFetch } from '../../api';
import { copyTextToClipboard } from '../../utils/clipboard';
import {
  ProjectTask,
  ProjectTaskSummary,
  ProjectTasksResp,
  TaskPriority,
  TaskStatus,
  WorktreeDiffResp,
  WorktreeInfo,
  WorktreesResp,
  buildTaskAiPrompt,
} from './taskTypes';

export type TaskSortBy = 'updated' | 'priority' | 'id';

const PRIORITY_RANK: Record<TaskPriority, number> = {
  urgent: 0,
  high: 1,
  medium: 2,
  low: 3,
};

const LAST_TASK_WS_KEY = 'mcp_box_last_task_workspace';
export const SHOW_DONE_KEY = 'mcp_box_kanban_show_done';

export interface KanbanTaskItem extends ProjectTaskSummary {
  workspace: string;
}

export interface UseKanbanTasksOptions {
  workspaces: WorkspaceItem[];
  lockedWorkspace?: string;
  onTasksChanged?: () => void;
}

export function useKanbanTasks({
  workspaces,
  lockedWorkspace,
  onTasksChanged,
}: UseKanbanTasksOptions) {
  const [tasks, setTasks] = useState<KanbanTaskItem[]>([]);
  const [liveWorktrees, setLiveWorktrees] = useState<Record<string, WorktreeInfo>>({});
  const [loading, setLoading] = useState(true);

  const [selectedWs, setSelectedWs] = useState<string>(lockedWorkspace || 'all');
  const [selectedStatus, setSelectedStatus] = useState<'all' | TaskStatus>('all');
  const [selectedType, setSelectedType] = useState<string>('all');
  const [selectedSource, setSelectedSource] = useState<'all' | 'manual' | 'remote'>('all');
  const [sortBy, setSortBy] = useState<TaskSortBy>('updated');
  const [keyword, setKeyword] = useState('');
  const [showDone, setShowDone] = useState<boolean>(() => {
    try {
      return localStorage.getItem(SHOW_DONE_KEY) === 'true';
    } catch {
      return false;
    }
  });

  const [updatingKey, setUpdatingKey] = useState<string | null>(null);
  const [bulkBusy, setBulkBusy] = useState(false);

  const [drawerOpen, setDrawerOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<{ workspace: string; id: string } | null>(null);
  const [formWorkspace, setFormWorkspace] = useState('');
  const [formTitle, setFormTitle] = useState('');
  const [formStatus, setFormStatus] = useState<TaskStatus>('todo');
  const [formPriority, setFormPriority] = useState<TaskPriority>('medium');
  const [formBranch, setFormBranch] = useState('');
  const [formBody, setFormBody] = useState('');
  const [formNote, setFormNote] = useState('');
  const [initialForm, setInitialForm] = useState({
    title: '',
    status: 'todo' as TaskStatus,
    priority: 'medium' as TaskPriority,
    branch: '',
    body: '',
  });
  const [saving, setSaving] = useState(false);

  const [taskSnapshots, setTaskSnapshots] = useState<SnapshotItem[]>([]);
  const [taskSnapsLoading, setTaskSnapsLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const [wtDiffModal, setWtDiffModal] = useState<(WorktreeDiffResp & { workspace: string }) | null>(
    null
  );
  const [wtBusyId, setWtBusyId] = useState<string | null>(null);

  useEffect(() => {
    if (lockedWorkspace) {
      setSelectedWs(lockedWorkspace);
    }
  }, [lockedWorkspace]);

  const targetWorkspaces = useMemo(
    () => (lockedWorkspace ? workspaces.filter((w) => w.name === lockedWorkspace) : workspaces),
    [workspaces, lockedWorkspace]
  );

  const wsMap = useMemo(() => {
    const map: Record<string, WorkspaceItem> = {};
    for (const w of workspaces) map[w.name] = w;
    return map;
  }, [workspaces]);

  const loadAllTasks = useCallback(async () => {
    const wsNames = lockedWorkspace ? [lockedWorkspace] : workspaces.map((w) => w.name);
    if (wsNames.length === 0) {
      setTasks([]);
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const results = await Promise.all(
        wsNames.map(async (name) => {
          const [taskResp, wtResp] = await Promise.all([
            apiFetch<ProjectTasksResp>(
              `/api/admin/workspaces/${encodeURIComponent(name)}/tasks`
            ).catch(() => ({ workspace: name, dir: '', tasks: [] as ProjectTaskSummary[] })),
            lockedWorkspace
              ? apiFetch<WorktreesResp>(
                  `/api/admin/workspaces/${encodeURIComponent(name)}/worktrees`
                ).catch(() => ({
                  workspace: name,
                  is_git_repo: false,
                  worktrees: [] as WorktreeInfo[],
                }))
              : Promise.resolve({
                  workspace: name,
                  is_git_repo: false,
                  worktrees: [] as WorktreeInfo[],
                }),
          ]);
          const items = (taskResp.tasks || []).map((t) => ({ ...t, workspace: name }));
          return { name, items, worktrees: wtResp.worktrees || [] };
        })
      );
      setTasks(results.flatMap((r) => r.items));
      if (lockedWorkspace) {
        const wtMap: Record<string, WorktreeInfo> = {};
        for (const r of results) {
          for (const w of r.worktrees) {
            if (w.task_id) wtMap[`${r.name}:${w.task_id}`] = w;
          }
        }
        setLiveWorktrees(wtMap);
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载任务失败');
    } finally {
      setLoading(false);
    }
  }, [workspaces, lockedWorkspace]);

  useEffect(() => {
    void loadAllTasks();
  }, [loadAllTasks]);

  const filteredTasks = useMemo(() => {
    const kw = keyword.trim().toLowerCase();
    const matched = tasks.filter((t) => {
      if (!lockedWorkspace && selectedWs !== 'all' && t.workspace !== selectedWs) return false;
      if (selectedStatus !== 'all' && t.status !== selectedStatus) return false;
      if (selectedType !== 'all' && (t.task_type || 'feature') !== selectedType) return false;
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
    return [...matched].sort((a, b) => {
      if (sortBy === 'priority') {
        const diff = (PRIORITY_RANK[a.priority] ?? 2) - (PRIORITY_RANK[b.priority] ?? 2);
        if (diff !== 0) return diff;
      } else if (sortBy === 'id') {
        return b.id.localeCompare(a.id, undefined, { numeric: true });
      }
      return (b.updated_at || '').localeCompare(a.updated_at || '');
    });
  }, [tasks, lockedWorkspace, selectedWs, selectedStatus, selectedType, selectedSource, keyword, sortBy]);

  const statusCounts = useMemo(() => {
    const c: Record<'all' | TaskStatus, number> = {
      all: tasks.length,
      todo: 0,
      in_progress: 0,
      in_review: 0,
      blocked: 0,
      done: 0,
    };
    for (const t of tasks) {
      if (!lockedWorkspace && selectedWs !== 'all' && t.workspace !== selectedWs) continue;
      c[t.status] = (c[t.status] || 0) + 1;
    }
    c.all = c.todo + c.in_progress + c.in_review + c.blocked + c.done;
    return c;
  }, [tasks, lockedWorkspace, selectedWs]);

  const groupedByStatus = useMemo(() => {
    const groups: Record<TaskStatus, KanbanTaskItem[]> = {
      todo: [],
      in_progress: [],
      in_review: [],
      blocked: [],
      done: [],
    };
    for (const t of filteredTasks) {
      if (groups[t.status]) groups[t.status].push(t);
    }
    return groups;
  }, [filteredTasks]);

  const defaultCreateWs = () => {
    if (lockedWorkspace) return lockedWorkspace;
    if (selectedWs !== 'all') return selectedWs;
    try {
      const remembered = localStorage.getItem(LAST_TASK_WS_KEY);
      if (remembered && workspaces.some((w) => w.name === remembered)) return remembered;
    } catch {
      // ignore
    }
    return workspaces.find((w) => w.permission === 'RW')?.name || workspaces[0]?.name || '';
  };

  const openCreateDrawer = (initialStatus: TaskStatus = 'todo') => {
    const ws = defaultCreateWs();
    if (!ws) {
      message.warning('请先添加至少一个项目文件夹');
      return;
    }
    setEditingTask(null);
    setFormWorkspace(ws);
    setFormTitle('');
    setFormStatus(initialStatus);
    setFormPriority('medium');
    setFormBranch('');
    setFormBody('');
    setFormNote('');
    setInitialForm({
      title: '',
      status: initialStatus,
      priority: 'medium',
      branch: '',
      body: '',
    });
    setTaskSnapshots([]);
    setDrawerOpen(true);
  };

  const openEditDrawer = async (item: KanbanTaskItem) => {
    setDrawerOpen(true);
    setEditingTask({ workspace: item.workspace, id: item.id });
    setFormWorkspace(item.workspace);
    setFormTitle(item.title);
    setFormStatus(item.status);
    setFormPriority(item.priority);
    setFormBranch(item.branch || '');
    setFormBody('');
    setFormNote('');
    setInitialForm({
      title: item.title,
      status: item.status,
      priority: item.priority,
      branch: item.branch || '',
      body: '',
    });
    setTaskSnapsLoading(true);
    setTaskSnapshots([]);
    try {
      const [resp, snapsResp] = await Promise.all([
        apiFetch<{ task: ProjectTask }>(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`
        ),
        apiFetch<{ snapshots: SnapshotItem[] }>(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}/snapshots`
        ).catch(() => ({ snapshots: [] as SnapshotItem[] })),
      ]);
      const t = resp.task;
      setFormTitle(t.title);
      setFormStatus(t.status);
      setFormPriority(t.priority);
      setFormBranch(t.branch || '');
      setFormBody(t.body || '');
      setInitialForm({
        title: t.title,
        status: t.status,
        priority: t.priority,
        branch: t.branch || '',
        body: t.body || '',
      });
      setTaskSnapshots(snapsResp.snapshots || []);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取任务详情失败');
    } finally {
      setTaskSnapsLoading(false);
    }
  };

  const handleSaveTask = async () => {
    const title = formTitle.trim();
    if (!title) {
      message.warning('请填写任务标题');
      return;
    }
    const targetWs = editingTask ? editingTask.workspace : lockedWorkspace || formWorkspace;
    if (!targetWs) {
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
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(targetWs)}/tasks`, {
          method: 'POST',
          body: JSON.stringify({
            title,
            priority: formPriority,
            branch: formBranch,
            body: formBody,
          }),
        });
        try {
          localStorage.setItem(LAST_TASK_WS_KEY, targetWs);
        } catch {
          // ignore
        }
        message.success('已创建任务');
      }
      setDrawerOpen(false);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  const isFormDirty = useMemo(() => {
    if (!drawerOpen) return false;
    return (
      formTitle !== initialForm.title ||
      formStatus !== initialForm.status ||
      formPriority !== initialForm.priority ||
      formBranch !== initialForm.branch ||
      formBody !== initialForm.body ||
      formNote.trim().length > 0
    );
  }, [drawerOpen, formTitle, formStatus, formPriority, formBranch, formBody, formNote, initialForm]);

  const handleReviewDecision = async (
    nextStatus: 'done' | 'in_progress',
    nextItemToOpen?: KanbanTaskItem | null
  ) => {
    if (!editingTask) return;
    const title = formTitle.trim();
    if (!title) {
      message.warning('请填写任务标题');
      return;
    }
    setSaving(true);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(editingTask.workspace)}/tasks/${encodeURIComponent(editingTask.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({
            title,
            status: nextStatus,
            priority: formPriority,
            branch: formBranch,
            body: formBody,
            progress_note: formNote.trim() || undefined,
          }),
        }
      );
      message.success(
        nextStatus === 'done'
          ? `已验收通过 ${editingTask.id}`
          : `已将 ${editingTask.id} 退回至「进行中」`
      );
      await loadAllTasks();
      onTasksChanged?.();
      if (nextItemToOpen) {
        void openEditDrawer(nextItemToOpen);
      } else {
        setDrawerOpen(false);
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新状态失败');
    } finally {
      setSaving(false);
    }
  };

  const handleQuickPriority = async (item: KanbanTaskItem, nextPriority: TaskPriority) => {
    if (item.priority === nextPriority) return;
    const key = `${item.workspace}:${item.id}`;
    setUpdatingKey(key);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({ priority: nextPriority }),
        }
      );
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新优先级失败');
    } finally {
      setUpdatingKey(null);
    }
  };

  const handleQuickStatus = async (item: KanbanTaskItem, nextStatus: TaskStatus) => {
    if (item.status === nextStatus) return;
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
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新状态失败');
    } finally {
      setUpdatingKey(null);
    }
  };

  const runBatchRequests = async <T,>(
    items: T[],
    worker: (item: T) => Promise<void>,
    concurrency = 6
  ): Promise<{ ok: number; failed: number }> => {
    let ok = 0;
    let failed = 0;
    let idx = 0;
    const workers = Array.from({ length: Math.min(concurrency, items.length) }, async () => {
      while (idx < items.length) {
        const current = items[idx++];
        try {
          await worker(current);
          ok += 1;
        } catch {
          failed += 1;
        }
      }
    });
    await Promise.all(workers);
    return { ok, failed };
  };

  const handleBatchStatus = async (
    items: KanbanTaskItem[],
    nextStatus: TaskStatus,
    actionLabel = '更新状态'
  ): Promise<{ ok: number; failed: number }> => {
    const targets = items.filter((item) => item.status !== nextStatus);
    if (targets.length === 0) {
      message.info('所选任务均已处于目标状态');
      return { ok: 0, failed: 0 };
    }
    setBulkBusy(true);
    try {
      const res = await runBatchRequests(targets, async (item) => {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
          {
            method: 'PUT',
            body: JSON.stringify({ status: nextStatus }),
          }
        );
      });
      await loadAllTasks();
      onTasksChanged?.();
      if (res.failed === 0) {
        message.success(`已${actionLabel} ${res.ok} 个任务`);
      } else if (res.ok > 0) {
        message.warning(`已${actionLabel} ${res.ok} 个任务，${res.failed} 个失败`);
      } else {
        message.error(`批量${actionLabel}失败（${res.failed} 个任务）`);
      }
      return res;
    } finally {
      setBulkBusy(false);
    }
  };

  const handleBatchPriority = async (
    items: KanbanTaskItem[],
    nextPriority: TaskPriority
  ): Promise<{ ok: number; failed: number }> => {
    const targets = items.filter((item) => item.priority !== nextPriority);
    if (targets.length === 0) {
      message.info('所选任务均已处于该优先级');
      return { ok: 0, failed: 0 };
    }
    setBulkBusy(true);
    try {
      const res = await runBatchRequests(targets, async (item) => {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
          {
            method: 'PUT',
            body: JSON.stringify({ priority: nextPriority }),
          }
        );
      });
      await loadAllTasks();
      onTasksChanged?.();
      if (res.failed === 0) {
        message.success(`已调整 ${res.ok} 个任务的优先级`);
      } else if (res.ok > 0) {
        message.warning(`已调整 ${res.ok} 个任务的优先级，${res.failed} 个失败`);
      } else {
        message.error(`批量调整优先级失败（${res.failed} 个任务）`);
      }
      return res;
    } finally {
      setBulkBusy(false);
    }
  };

  const handleBatchDelete = async (
    items: KanbanTaskItem[]
  ): Promise<{ ok: number; failed: number }> => {
    if (items.length === 0) return { ok: 0, failed: 0 };
    setBulkBusy(true);
    try {
      const res = await runBatchRequests(items, async (item) => {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}`,
          { method: 'DELETE' }
        );
      });
      await loadAllTasks();
      onTasksChanged?.();
      if (res.failed === 0) {
        message.success(`已删除 ${res.ok} 个任务`);
      } else if (res.ok > 0) {
        message.warning(`已删除 ${res.ok} 个任务，${res.failed} 个失败`);
      } else {
        message.error(`批量删除失败（${res.failed} 个任务）`);
      }
      return res;
    } finally {
      setBulkBusy(false);
    }
  };

  const handleDelete = async (workspace: string, taskId: string) => {
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}`,
        { method: 'DELETE' }
      );
      message.success(`已删除任务 ${taskId}`);
      setDrawerOpen(false);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const handleOpenSnapshotDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      setDiffData(await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`));
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载改动差异失败');
    } finally {
      setDiffLoading(false);
    }
  };

  const handleOpenWorktreeDiff = async (item: KanbanTaskItem) => {
    try {
      const resp = await apiFetch<WorktreeDiffResp>(
        `/api/admin/workspaces/${encodeURIComponent(item.workspace)}/tasks/${encodeURIComponent(item.id)}/worktree/diff`
      );
      setWtDiffModal({ ...resp, workspace: item.workspace });
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取 Worktree 变更失败');
    }
  };

  const handleRemoveWorktree = async (workspace: string, taskId: string, force = false) => {
    setWtBusyId(taskId);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}/worktree?force=${force ? 'true' : 'false'}`,
        { method: 'DELETE' }
      );
      message.success(`已清理任务 ${taskId} 的 Worktree`);
      setWtDiffModal(null);
      await loadAllTasks();
      onTasksChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清理失败');
    } finally {
      setWtBusyId(null);
    }
  };

  const handleQuickCreate = async (
    rawTitle: string,
    status: TaskStatus = 'todo',
    wsOverride?: string
  ): Promise<boolean> => {
    const title = rawTitle.trim();
    if (!title) return false;
    const targetWs = wsOverride || defaultCreateWs();
    if (!targetWs) {
      message.warning('请先添加至少一个项目文件夹');
      return false;
    }
    setSaving(true);
    try {
      const created = await apiFetch<{ task?: ProjectTaskSummary }>(
        `/api/admin/workspaces/${encodeURIComponent(targetWs)}/tasks`,
        {
          method: 'POST',
          body: JSON.stringify({ title, priority: 'medium', branch: '', body: '' }),
        }
      );
      if (status !== 'todo' && created?.task?.id) {
        await apiFetch(
          `/api/admin/workspaces/${encodeURIComponent(targetWs)}/tasks/${encodeURIComponent(created.task.id)}`,
          {
            method: 'PUT',
            body: JSON.stringify({ status }),
          }
        );
      }
      try {
        localStorage.setItem(LAST_TASK_WS_KEY, targetWs);
      } catch {
        // ignore
      }
      message.success(`已创建任务${created?.task?.id ? ` ${created.task.id}` : ''}`);
      await loadAllTasks();
      onTasksChanged?.();
      return true;
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '快速创建任务失败');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const copyPrompt = (item: KanbanTaskItem) => {
    const hasWt = Boolean(item.worktree_path || liveWorktrees[`${item.workspace}:${item.id}`]);
    void copyTextToClipboard(buildTaskAiPrompt(item.workspace, item.id, item.title, hasWt)).then(
      (ok) => {
        if (ok) {
          message.success(`已复制 ${item.id} 的 AI 执行指令`);
        } else {
          message.error('复制失败，请手动复制');
        }
      }
    );
  };

  return {
    tasks,
    liveWorktrees,
    loading,
    targetWorkspaces,
    wsMap,
    selectedWs,
    setSelectedWs,
    selectedStatus,
    setSelectedStatus,
    selectedType,
    setSelectedType,
    selectedSource,
    setSelectedSource,
    sortBy,
    setSortBy,
    keyword,
    setKeyword,
    showDone,
    setShowDone,
    updatingKey,
    bulkBusy,
    filteredTasks,
    statusCounts,
    groupedByStatus,
    drawerOpen,
    setDrawerOpen,
    editingTask,
    formWorkspace,
    setFormWorkspace,
    formTitle,
    setFormTitle,
    formStatus,
    setFormStatus,
    formPriority,
    setFormPriority,
    formBranch,
    setFormBranch,
    formBody,
    setFormBody,
    formNote,
    setFormNote,
    isFormDirty,
    saving,
    taskSnapshots,
    taskSnapsLoading,
    diffOpen,
    setDiffOpen,
    diffLoading,
    diffData,
    wtDiffModal,
    setWtDiffModal,
    wtBusyId,
    openCreateDrawer,
    openEditDrawer,
    handleQuickCreate,
    defaultCreateWs,
    handleSaveTask,
    handleReviewDecision,
    handleQuickStatus,
    handleQuickPriority,
    handleBatchStatus,
    handleBatchPriority,
    handleBatchDelete,
    handleDelete,
    handleOpenSnapshotDiff,
    handleOpenWorktreeDiff,
    handleRemoveWorktree,
    copyPrompt,
  };
}
