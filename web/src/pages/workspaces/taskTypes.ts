export type TaskStatus = 'todo' | 'in_progress' | 'in_review' | 'blocked' | 'done';
export type TaskPriority = 'low' | 'medium' | 'high' | 'urgent';
export type TaskType = 'feature' | 'bug' | 'optimize' | 'research' | 'chore';

export interface ProjectTaskSummary {
  id: string;
  title: string;
  status: TaskStatus;
  priority: TaskPriority;
  task_type?: TaskType | string;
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

export interface WorktreeInfo {
  path: string;
  head: string;
  branch: string;
  is_main: boolean;
  is_detached: boolean;
  task_id?: string | null;
}

export interface WorktreesResp {
  workspace: string;
  is_git_repo: boolean;
  worktrees: WorktreeInfo[];
}

export interface WorktreeDiffResp {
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

export const TASK_TYPE_META: Record<TaskType, { label: string }> = {
  feature: { label: '需求' },
  bug: { label: '修复' },
  optimize: { label: '优化' },
  research: { label: '调研' },
  chore: { label: '维护' },
};

export const TASK_STATUS_LABELS: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  in_review: '待验收',
  blocked: '阻塞',
  done: '已完成',
};

export const TASK_PRIORITY_LABELS: Record<TaskPriority, string> = {
  urgent: '紧急',
  high: '高',
  medium: '中',
  low: '低',
};

export const KANBAN_COLUMNS: Array<{
  status: TaskStatus;
  label: string;
}> = [
  { status: 'todo', label: '待办' },
  { status: 'in_progress', label: '进行中' },
  { status: 'in_review', label: '待验收' },
  { status: 'blocked', label: '阻塞' },
  { status: 'done', label: '已完成' },
];

export const TASK_BODY_PLACEHOLDER = `描述需要实现的功能或修复的问题即可（可选）。
如未提供验收标准，AI 会自动制定并完成自测。`;

export function buildTaskAiPrompt(
  workspaceName: string,
  taskId: string,
  title: string,
  hasWorktree: boolean
): string {
  const wtPart = hasWorktree
    ? `请将文件读写与命令工具的 workspace 参数设为「${workspaceName}@${taskId}」（已在独立 Git Worktree 分支隔离），完工并通过验证后调用 worktree_finish 自动安全合并并清理分支。`
    : '开工前请检查 task_list(status="in_progress") 与 worktree_list：若无并发冲突直接在主目录修改；若存在并发运行或未提交冲突改动，请调用 worktree_create 开启隔离分支，完工后调用 worktree_finish 合并清理。';
  return `请使用 task_get 读取项目「${workspaceName}」的任务 ${taskId}（${title}）：1) 先复述理解（有歧义先追问）；2) 拆解子任务（- [ ]）并通过 task_update 写入正文且将状态设为 in_progress；3) ${wtPart} 4) 逐项验证勾选 - [x]，全部完成后设为 in_review 并写明 progress_note。`;
}
