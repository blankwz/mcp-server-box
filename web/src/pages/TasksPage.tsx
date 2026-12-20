import { useCallback, useEffect, useState } from 'react';
import { WorkspaceItem, apiFetch } from '../api';
import { EmptyState, ListSkeleton, PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { ProjectKanbanBoard } from './workspaces/ProjectKanbanBoard';

export function TasksPage() {
  const { isMobile } = useResponsive();
  const { navigate } = useNavigation();
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const wsList = await apiFetch<WorkspaceItem[]>('/api/admin/workspaces');
      setWorkspaces(wsList);
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载任务工作台失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="mb-stack-16">
      {!isMobile && (
        <PageHeader
          title="任务"
          description="跨项目统一查看、筛选与拖拽推进所有 Markdown 任务。"
        />
      )}

      {loadError ? (
        <div className="mb-surface">
          <EmptyState
            error
            title="加载任务列表失败"
            description={loadError}
            onRetry={() => void load()}
          />
        </div>
      ) : loading && workspaces.length === 0 ? (
        <ListSkeleton rows={4} />
      ) : (
        <ProjectKanbanBoard
          workspaces={workspaces}
          onTasksChanged={() => void load()}
          onOpenWorkspace={(ws) => navigate('folders', { folder: ws.name, tab: 'kanban' })}
        />
      )}
    </div>
  );
}
