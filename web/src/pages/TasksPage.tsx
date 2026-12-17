import React, { useCallback, useEffect, useState } from 'react';
import { Skeleton, Space, message } from 'antd';
import { WorkspaceItem, apiFetch } from '../api';
import { PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { ProjectKanbanBoard } from './workspaces/ProjectKanbanBoard';

export const TasksPage: React.FC = () => {
  const { isMobile } = useResponsive();
  const { navigate } = useNavigation();
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const wsList = await apiFetch<WorkspaceItem[]>('/api/admin/workspaces');
      setWorkspaces(wsList);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  return (
    <Space direction="vertical" size={isMobile ? 8 : 16} style={{ width: '100%' }}>
      {!isMobile && (
        <PageHeader
          title="项目任务"
          description="跨项目统一查看、筛选与推进所有 Markdown 待办任务。"
        />
      )}

      {loading && workspaces.length === 0 ? (
        <Skeleton active paragraph={{ rows: 5 }} />
      ) : (
        <ProjectKanbanBoard
          workspaces={workspaces}
          onTasksChanged={load}
          onOpenWorkspace={(ws) => navigate('folders', { folder: ws.name, tab: 'tasks' })}
        />
      )}
    </Space>
  );
};
