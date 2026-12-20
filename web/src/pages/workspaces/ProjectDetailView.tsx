import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Select, Tabs, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  PlusOutlined,
  RollbackOutlined,
} from '@ant-design/icons';
import {
  PolicyProfile,
  SnapshotDiffResponse,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import {
  ActionMenu,
  CopyText,
  EffectiveAccess,
  EmptyState,
  KeyValueList,
  ListSkeleton,
  RelativeTime,
  Section,
  StatusChip,
} from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import type { SkillsOverviewResp } from '../tools/SkillsSection';
import { ProjectKanbanBoard } from './ProjectKanbanBoard';
import { ProjectSettingsTab } from './ProjectSettingsTab';
import { ProjectTasksTab } from './ProjectTasksTab';
import { ProjectTimelineTab } from './ProjectTimelineTab';
import { ProjectVisionCard } from './ProjectVisionCard';
import styles from './workspaces.module.css';

export type ProjectWorkbenchTab = 'overview' | 'kanban' | 'tasks' | 'timeline' | 'settings';

export interface ProjectDetailViewProps {
  folder: WorkspaceItem;
  allFolders: WorkspaceItem[];
  initialTab?: ProjectWorkbenchTab;
  openTaskCount: number;
  connections: TokenItem[];
  policies: PolicyProfile[];
  onBack: () => void;
  onSelectFolder: (ws: WorkspaceItem, tab?: ProjectWorkbenchTab) => void;
  onTabChange?: (tab: ProjectWorkbenchTab) => void;
  onTogglePerm: (ws: WorkspaceItem, checked: boolean) => void;
  onEditFolder: (ws: WorkspaceItem) => void;
  onOpenIgnore: (wsName: string) => void;
  onDeleteFolder: (wsName: string) => void;
  onUpdated: () => void;
}

export function ProjectDetailView({
  folder,
  allFolders,
  initialTab = 'overview',
  openTaskCount,
  connections,
  policies,
  onBack,
  onSelectFolder,
  onTabChange,
  onTogglePerm,
  onEditFolder,
  onOpenIgnore,
  onDeleteFolder,
  onUpdated,
}: ProjectDetailViewProps) {
  const { navigate, status } = useNavigation();
  const [activeTab, setActiveTab] = useState<ProjectWorkbenchTab>(initialTab);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loadingSnaps, setLoadingSnaps] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const [skillsData, setSkillsData] = useState<SkillsOverviewResp | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab, folder.name]);

  const switchTab = (next: string) => {
    const tab = next as ProjectWorkbenchTab;
    setActiveTab(tab);
    onTabChange?.(tab);
  };

  const loadSnaps = useCallback(async (wsName: string) => {
    setLoadingSnaps(true);
    try {
      const data = await apiFetch<SnapshotItem[]>(
        `/api/admin/snapshots?workspace=${encodeURIComponent(wsName)}&limit=12`
      );
      setSnapshots(data);
    } catch {
      // ignore
    } finally {
      setLoadingSnaps(false);
    }
  }, []);

  const loadSkills = useCallback(async () => {
    setSkillsLoading(true);
    try {
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills');
      setSkillsData(resp);
    } catch {
      // ignore
    } finally {
      setSkillsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSnaps(folder.name);
    void loadSkills();
  }, [folder.name, loadSnaps, loadSkills]);

  const projectSkills = useMemo(
    () => (skillsData ? skillsData.skills.filter((s) => s.workspace === folder.name) : []),
    [folder.name, skillsData]
  );

  const activeConnsForFolder = useMemo(
    () =>
      connections.filter(
        (c) =>
          !c.revoked &&
          (!c.allowed_workspaces ||
            c.allowed_workspaces.length === 0 ||
            c.allowed_workspaces.includes(folder.name))
      ),
    [connections, folder.name]
  );

  const handleOpenDiff = async (id: number) => {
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

  const handleUndo = async (snap: SnapshotItem) => {
    try {
      await apiFetch(`/api/admin/snapshots/${snap.id}/rollback`, { method: 'POST' });
      message.success(`已撤销对 ${snap.rel_path} 的改动`);
      await loadSnaps(folder.name);
      onUpdated();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '撤销失败');
    }
  };

  const copyPromptForFolder = () => {
    const aliasText = folder.aliases?.length ? `（别名：${folder.aliases.join(' / ')}）` : '';
    void navigator.clipboard?.writeText(
      `请在项目文件夹「${folder.name}」${aliasText}中帮我处理以下任务：`
    );
    message.success('已复制项目定位提示语');
  };

  const isRw = folder.permission === 'RW';
  const effectiveRw = isRw && status?.mode === 'readwrite';

  return (
    <div className={styles.wbRoot}>
      <div className={styles.wbHeader}>
        <nav className={styles.wbBreadcrumb} aria-label="项目面包屑">
          <button type="button" className={styles.wbCrumbBtn} onClick={onBack}>
            项目
          </button>
          <span>/</span>
          <Select
            size="small"
            showSearch
            optionFilterProp="label"
            value={folder.name}
            onChange={(nextName) => {
              const found = allFolders.find((w) => w.name === nextName);
              if (found) onSelectFolder(found, activeTab);
            }}
            options={allFolders.map((w) => ({
              value: w.name,
              label: `${w.name} (${w.permission === 'RW' ? '可修改' : '只读'})`,
            }))}
          />
        </nav>

        <div className={styles.wbTitleRow}>
          <div className={styles.wbTitleMain}>
            <div className={styles.wbTitleTop}>
              <h1 className="mb-title">{folder.name}</h1>
              <StatusChip tone={effectiveRw ? 'accent' : 'neutral'} dot>
                {isRw
                  ? status?.mode === 'readwrite'
                    ? '可修改'
                    : '可修改（总开关只读）'
                  : '只读'}
              </StatusChip>
            </div>
            <CopyText text={folder.path} />
          </div>

          <div className={styles.wbTitleActions}>
            {activeTab !== 'kanban' && activeTab !== 'tasks' && (
              <Button
                type="primary"
                icon={<PlusOutlined />}
                onClick={() => switchTab('kanban')}
              >
                打开任务看板
              </Button>
            )}
            <ActionMenu
              size="middle"
              items={[
                {
                  key: 'copy',
                  label: '复制给 AI 的提示语',
                  icon: <CopyOutlined />,
                  onClick: copyPromptForFolder,
                },
                {
                  key: 'ignore',
                  label: '对 AI 隐藏的文件 (.mcpignore)',
                  icon: <FileTextOutlined />,
                  onClick: () => onOpenIgnore(folder.name),
                },
                {
                  key: 'edit',
                  label: '编辑项目信息',
                  icon: <EditOutlined />,
                  onClick: () => onEditFolder(folder),
                },
                {
                  key: 'delete',
                  label: '移除项目文件夹',
                  icon: <DeleteOutlined />,
                  danger: true,
                  onClick: () => onDeleteFolder(folder.name),
                },
              ]}
            />
          </div>
        </div>
      </div>

      <Tabs
        activeKey={activeTab}
        onChange={switchTab}
        items={[
          { key: 'overview', label: '概览' },
          {
            key: 'kanban',
            label: openTaskCount > 0 ? `看板 (${openTaskCount})` : '看板',
          },
          { key: 'tasks', label: '任务' },
          { key: 'timeline', label: '时间线' },
          {
            key: 'settings',
            label: projectSkills.length > 0 ? `设置与 Skills (${projectSkills.length})` : '设置',
          },
        ]}
      />

      {activeTab === 'overview' && (
        <div className="mb-stack-24">
          <div className={styles.overviewGrid}>
            <div className="mb-stack-24">
              <Section
                title="谁能访问及实际权限"
                description="综合总开关、文件夹开关与连接权限方案计算得到的最终结果。"
              >
                <div className="mb-surface">
                  <EffectiveAccess
                    mode="by-connection"
                    folders={[folder]}
                    connections={activeConnsForFolder}
                    policies={policies}
                    onUpdated={onUpdated}
                  />
                </div>
              </Section>

              <Section
                title="最近文件改动"
                actions={
                  <Button
                    type="link"
                    size="small"
                    onClick={() => navigate('activity', { folder: folder.name })}
                  >
                    查看全部活动 →
                  </Button>
                }
              >
                {loadingSnaps ? (
                  <ListSkeleton rows={3} />
                ) : snapshots.length === 0 ? (
                  <div className="mb-surface">
                    <EmptyState
                      title="暂无文件改动记录"
                      description="AI 修改此目录内的文件后，改动记录与一键撤销按钮会出现在这里。"
                    />
                  </div>
                ) : (
                  <div className={styles.snapList}>
                    {snapshots.slice(0, 8).map((snap) => (
                      <div key={snap.id} className={styles.snapRow}>
                        <div className="mb-stack-4">
                          <div className="mb-row-wrap">
                            <code className="mb-mono mb-text-xs">{snap.rel_path}</code>
                            {snap.rolled_back && <StatusChip tone="neutral">已撤销</StatusChip>}
                          </div>
                          <span className="mb-text-xs mb-tertiary">
                            <RelativeTime value={snap.timestamp} /> · {snap.token_name}
                          </span>
                        </div>
                        <div className="mb-row">
                          <Button
                            size="small"
                            type="link"
                            onClick={() => void handleOpenDiff(snap.id)}
                          >
                            查看改动
                          </Button>
                          {!snap.rolled_back && (
                            <Button
                              size="small"
                              icon={<RollbackOutlined />}
                              onClick={() => void handleUndo(snap)}
                            >
                              撤销
                            </Button>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </Section>
            </div>

            <div className="mb-stack-24">
              <Section title="项目信息">
                <div className="mb-subtle-box">
                  <KeyValueList
                    columns={1}
                    items={[
                      { key: 'name', label: '项目名称', value: folder.name, copyText: folder.name },
                      { key: 'path', label: '本机路径', value: folder.path, copyText: folder.path },
                      {
                        key: 'aliases',
                        label: 'AI 别名',
                        value:
                          folder.aliases && folder.aliases.length > 0
                            ? folder.aliases.join(' / ')
                            : '未设置',
                      },
                      {
                        key: 'desc',
                        label: '项目说明',
                        value: folder.description || '未填写',
                      },
                    ]}
                  />
                </div>
              </Section>

              <ProjectVisionCard workspaceName={folder.name} />
            </div>
          </div>
        </div>
      )}

      {activeTab === 'kanban' && (
        <ProjectKanbanBoard
          workspaces={[folder]}
          lockedWorkspace={folder.name}
          defaultDisplayMode="kanban"
          hideModeSwitch
          onTasksChanged={onUpdated}
        />
      )}

      {activeTab === 'tasks' && (
        <ProjectTasksTab
          workspaceName={folder.name}
          folder={folder}
          defaultDisplayMode="list"
          hideModeSwitch
          onChanged={onUpdated}
        />
      )}

      {activeTab === 'timeline' && <ProjectTimelineTab workspaceName={folder.name} />}

      {activeTab === 'settings' && (
        <ProjectSettingsTab
          folder={folder}
          skillsData={skillsData}
          skillsLoading={skillsLoading}
          projectSkills={projectSkills}
          onReloadSkills={() => void loadSkills()}
          onSkillsUpdated={(resp) => {
            setSkillsData(resp);
            onUpdated();
          }}
          onTogglePerm={onTogglePerm}
          onEditFolder={onEditFolder}
          onOpenIgnore={onOpenIgnore}
          onDeleteFolder={onDeleteFolder}
        />
      )}

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
        onRollback={(id) => {
          const target = snapshots.find((s) => s.id === id);
          if (target) void handleUndo(target);
        }}
      />
    </div>
  );
}
