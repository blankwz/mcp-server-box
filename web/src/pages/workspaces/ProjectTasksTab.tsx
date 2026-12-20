import { WorkspaceItem } from '../../api';
import { ProjectKanbanBoard } from './ProjectKanbanBoard';

export type {
  ProjectTask,
  ProjectTaskSummary,
  ProjectTasksResp,
  TaskPriority,
  TaskStatus,
  TaskType,
} from './taskTypes';
export { TASK_TYPE_META } from './taskTypes';

export interface ProjectTasksTabProps {
  workspaceName: string;
  folder?: WorkspaceItem;
  defaultDisplayMode?: 'kanban' | 'list';
  hideModeSwitch?: boolean;
  onChanged?: () => void;
}

/**
 * Thin wrapper delegating to the single shared `ProjectKanbanBoard` implementation
 * (Section 7.4: project-scoped tasks and global `#/tasks` must share one implementation).
 */
export function ProjectTasksTab({
  workspaceName,
  folder,
  defaultDisplayMode = 'list',
  hideModeSwitch = false,
  onChanged,
}: ProjectTasksTabProps) {
  const workspaces: WorkspaceItem[] = folder
    ? [folder]
    : [{ name: workspaceName, path: '', permission: 'RW' }];

  return (
    <ProjectKanbanBoard
      workspaces={workspaces}
      lockedWorkspace={workspaceName}
      defaultDisplayMode={defaultDisplayMode}
      hideModeSwitch={hideModeSwitch}
      onTasksChanged={onChanged}
    />
  );
}
