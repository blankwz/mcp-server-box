import { useCallback, useState } from 'react';
import { message } from 'antd';
import { SnapshotDiffResponse, SnapshotItem, apiFetch } from '../../api';
import type { TaskPriority, TaskStatus } from '../workspaces/taskTypes';

export function useBotTaskAndSnapshotDrawer() {
  const [taskDrawerOpen, setTaskDrawerOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<{ workspace: string; id: string } | null>(null);
  const [taskTitle, setTaskTitle] = useState('');
  const [taskStatus, setTaskStatus] = useState<TaskStatus>('todo');
  const [taskPriority, setTaskPriority] = useState<TaskPriority>('medium');
  const [taskBranch, setTaskBranch] = useState('');
  const [taskBody, setTaskBody] = useState('');
  const [taskNote, setTaskNote] = useState('');
  const [savingTask, setSavingTask] = useState(false);
  const [taskSnapshots, setTaskSnapshots] = useState<SnapshotItem[]>([]);
  const [taskSnapshotsLoading, setTaskSnapshotsLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const openTaskDrawer = useCallback(async (workspace: string, taskId: string) => {
    if (!workspace || !taskId) return;
    try {
      setTaskSnapshotsLoading(true);
      const [resp, snapRes] = await Promise.all([
        apiFetch<{
          task?: {
            id: string;
            title: string;
            status: string;
            priority: string;
            branch?: string;
            body?: string;
          };
          id?: string;
          title?: string;
          status?: string;
          priority?: string;
          branch?: string;
          body?: string;
        }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}`
        ),
        apiFetch<{ snapshots?: SnapshotItem[] }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}/snapshots`
        ).catch(() => ({ snapshots: [] as SnapshotItem[] })),
      ]);
      const detail = resp.task || resp;
      setEditingTask({ workspace, id: detail.id || taskId });
      setTaskTitle(detail.title || '');
      setTaskStatus((detail.status as TaskStatus) || 'todo');
      setTaskPriority((detail.priority as TaskPriority) || 'medium');
      setTaskBranch(detail.branch || '');
      setTaskBody(detail.body || '');
      setTaskNote('');
      setTaskSnapshots(Array.isArray(snapRes.snapshots) ? snapRes.snapshots : []);
      setTaskDrawerOpen(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : `读取任务 ${taskId} 失败`);
    } finally {
      setTaskSnapshotsLoading(false);
    }
  }, []);

  const handleOpenSnapshotDiff = useCallback(async (snapId: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      const res = await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${snapId}/diff`);
      setDiffData(res);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载文件 Diff 失败');
    } finally {
      setDiffLoading(false);
    }
  }, []);

  const handleSaveTaskDrawer = useCallback(async () => {
    if (!editingTask) return;
    setSavingTask(true);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(editingTask.workspace)}/tasks/${encodeURIComponent(editingTask.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({
            title: taskTitle,
            status: taskStatus,
            priority: taskPriority,
            branch: taskBranch,
            body: taskBody,
            progress_note: taskNote.trim() || undefined,
          }),
        }
      );
      message.success(`已保存任务 ${editingTask.id}`);
      setTaskNote('');
      setTaskDrawerOpen(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存任务失败');
    } finally {
      setSavingTask(false);
    }
  }, [editingTask, taskTitle, taskStatus, taskPriority, taskBranch, taskBody, taskNote]);

  return {
    taskDrawerOpen,
    setTaskDrawerOpen,
    editingTask,
    taskTitle,
    setTaskTitle,
    taskStatus,
    setTaskStatus,
    taskPriority,
    setTaskPriority,
    taskBranch,
    setTaskBranch,
    taskBody,
    setTaskBody,
    taskNote,
    setTaskNote,
    savingTask,
    taskSnapshots,
    taskSnapshotsLoading,
    diffOpen,
    setDiffOpen,
    diffLoading,
    diffData,
    openTaskDrawer,
    handleOpenSnapshotDiff,
    handleSaveTaskDrawer,
  };
}
