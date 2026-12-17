import React, { useCallback, useEffect, useState } from 'react';
import { Skeleton, Space, message } from 'antd';
import { PoliciesOverview, PolicyProfile, TokenItem, WorkspaceItem, apiFetch } from '../api';
import { PageHeader } from '../components/ui';
import { useResponsive } from '../utils/responsive';
import { FolderDetailDrawer } from './workspaces/FolderDetailDrawer';
import { ProjectKanbanBoard } from './workspaces/ProjectKanbanBoard';

export const TasksPage: React.FC = () => {
  const { isMobile } = useResponsive();
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [loading, setLoading] = useState(true);
  const [detailFolder, setDetailFolder] = useState<WorkspaceItem | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [wsList, tokList, polOverview] = await Promise.all([
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<TokenItem[]>('/api/admin/tokens').catch(() => [] as TokenItem[]),
        apiFetch<PoliciesOverview>('/api/admin/policies').catch(() => ({
          policies: [] as PolicyProfile[],
          max_output_bytes: 32768,
          shell_timeout_secs: 30,
        })),
      ]);
      setWorkspaces(wsList);
      setTokens(tokList);
      setPolicies(polOverview.policies);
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
          onOpenWorkspace={(ws) => setDetailFolder(ws)}
        />
      )}

      <FolderDetailDrawer
        folder={detailFolder}
        initialTab="tasks"
        connections={tokens}
        policies={policies}
        onClose={() => setDetailFolder(null)}
        onUpdated={load}
      />
    </Space>
  );
};
