import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Card,
  Descriptions,
  Dropdown,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  ArrowLeftOutlined,
  BookOutlined,
  CheckSquareOutlined,
  ClockCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FileTextOutlined,
  FolderOutlined,
  LinkOutlined,
  MoreOutlined,
  ReloadOutlined,
  RollbackOutlined,
  SafetyCertificateOutlined,
} from '@ant-design/icons';
import {
  PolicyProfile,
  SnapshotDiffResponse,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import { EffectiveAccess, RelativeTime, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { useResponsive } from '../../utils/responsive';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import type { HostSkillItem, SkillsOverviewResp } from '../tools/SkillsSection';
import { ProjectTasksTab } from './ProjectTasksTab';
import { ProjectTimelineTab } from './ProjectTimelineTab';
import { ProjectVisionCard } from './ProjectVisionCard';

export type ProjectWorkbenchTab = 'tasks' | 'timeline' | 'skills' | 'overview';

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

function relativeSkillSource(sourceDir: string, folderPath: string): string {
  const s = sourceDir.replace(/\\/g, '/').replace(/\/+$/, '');
  const f = folderPath.replace(/\\/g, '/').replace(/\/+$/, '');
  if (s.toLowerCase().startsWith(f.toLowerCase() + '/')) {
    return s.slice(f.length + 1);
  }
  const parts = s.split('/').filter(Boolean);
  return parts.length >= 2 ? parts.slice(-2).join('/') : sourceDir;
}

export const ProjectDetailView: React.FC<ProjectDetailViewProps> = ({
  folder,
  allFolders,
  initialTab = 'tasks',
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
}) => {
  const { navigate } = useNavigation();
  const { isMobile } = useResponsive();
  const [activeTab, setActiveTab] = useState<ProjectWorkbenchTab>(initialTab);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loadingSnaps, setLoadingSnaps] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const [skillsData, setSkillsData] = useState<SkillsOverviewResp | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);
  const [savingSkillCfg, setSavingSkillCfg] = useState(false);
  const [previewSkill, setPreviewSkill] = useState<{ name: string; content: string } | null>(null);
  const [deleteModalOpen, setDeleteModalOpen] = useState(false);

  const switchTab = (next: ProjectWorkbenchTab) => {
    setActiveTab(next);
    onTabChange?.(next);
  };

  const loadSnaps = useCallback(async (wsName: string) => {
    setLoadingSnaps(true);
    try {
      const data = await apiFetch<SnapshotItem[]>(
        `/api/admin/snapshots?workspace=${encodeURIComponent(wsName)}&limit=20`
      );
      setSnapshots(data);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoadingSnaps(false);
    }
  }, []);

  const loadSkills = useCallback(async () => {
    setSkillsLoading(true);
    try {
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills');
      setSkillsData(resp);
    } catch (e: any) {
      message.error(`加载项目 Skills 失败：${e.message}`);
    } finally {
      setSkillsLoading(false);
    }
  }, []);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab, folder.name]);

  useEffect(() => {
    loadSnaps(folder.name);
    loadSkills();
  }, [folder.name, loadSnaps, loadSkills]);

  const projectSkills = useMemo(() => {
    if (!skillsData) return [];
    return skillsData.skills.filter((s) => s.workspace === folder.name);
  }, [folder.name, skillsData]);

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
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleUndo = async (snap: SnapshotItem) => {
    try {
      await apiFetch(`/api/admin/snapshots/${snap.id}/rollback`, { method: 'POST' });
      message.success(`已撤销对 ${snap.rel_path} 的改动`);
      loadSnaps(folder.name);
      onUpdated();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleToggleProjectSkill = async (item: HostSkillItem, nextEnabled: boolean) => {
    if (!skillsData) return;
    setSavingSkillCfg(true);
    try {
      const key = item.name.toLowerCase();
      const set = new Set((skillsData.disabled_skills || []).map((s) => s.toLowerCase()));
      if (nextEnabled) {
        set.delete(key);
      } else {
        set.add(key);
      }
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills/config', {
        method: 'PUT',
        body: JSON.stringify({ disabled_skills: Array.from(set) }),
      });
      setSkillsData((prev) =>
        prev
          ? {
              ...prev,
              enabled: resp.enabled,
              paths: resp.paths,
              disabled_skills: resp.disabled_skills,
              skills: resp.skills,
            }
          : resp
      );
      message.success(`已${nextEnabled ? '启用' : '禁用'}项目 Skill「${item.name}」`);
      onUpdated();
    } catch (e: any) {
      message.error(`更新失败：${e.message}`);
    } finally {
      setSavingSkillCfg(false);
    }
  };

  const handlePreviewSkill = async (item: HostSkillItem) => {
    try {
      const resp = await apiFetch<{ skill: HostSkillItem; content: string }>(
        `/api/admin/skills/${encodeURIComponent(item.name)}`
      );
      setPreviewSkill({ name: resp.skill.name, content: resp.content });
    } catch (e: any) {
      message.error(`读取 SKILL.md 失败：${e.message}`);
    }
  };

  const copyPromptForFolder = () => {
    const aliasText = folder.aliases?.length ? `（别名：${folder.aliases.join(' / ')}）` : '';
    navigator.clipboard?.writeText(
      `请在项目文件夹「${folder.name}」${aliasText}中帮我处理以下任务：`
    );
    message.success('已复制项目定位提示语');
  };

  const isRw = folder.permission === 'RW';

  const moreMenuItems: MenuProps['items'] = [
    {
      key: 'copy-prompt',
      icon: <CopyOutlined />,
      label: '复制给 AI 的提示语',
      onClick: copyPromptForFolder,
    },
    {
      key: 'ignore',
      icon: <FileTextOutlined />,
      label: '对 AI 隐藏的文件 (.mcpignore)',
      onClick: () => onOpenIgnore(folder.name),
    },
    {
      key: 'edit',
      icon: <EditOutlined />,
      label: '编辑项目信息',
      onClick: () => onEditFolder(folder),
    },
    { type: 'divider' },
    {
      key: 'delete',
      danger: true,
      icon: <DeleteOutlined />,
      label: '移除项目文件夹',
      onClick: () => setDeleteModalOpen(true),
    },
  ];

  const navTabs: Array<{
    key: ProjectWorkbenchTab;
    label: string;
    shortLabel: string;
    icon: React.ReactNode;
    badge?: number;
  }> = [
    {
      key: 'tasks',
      label: '待办任务',
      shortLabel: '任务',
      icon: <CheckSquareOutlined />,
      badge: openTaskCount > 0 ? openTaskCount : undefined,
    },
    {
      key: 'timeline',
      label: '项目时间线',
      shortLabel: '时间线',
      icon: <ClockCircleOutlined />,
    },
    {
      key: 'skills',
      label: '项目 Skills',
      shortLabel: 'Skills',
      icon: <BookOutlined />,
      badge: projectSkills.length > 0 ? projectSkills.length : undefined,
    },
    {
      key: 'overview',
      label: '概览与权限',
      shortLabel: '概览',
      icon: <SafetyCertificateOutlined />,
    },
  ];

  return (
    <div className="proj-wb-root">
      {/* Top Breadcrumb + Quick Switcher + Actions */}
      <div className="proj-wb-topbar">
        <div className="proj-wb-breadcrumb">
          <Button
            size={isMobile ? 'middle' : 'small'}
            icon={<ArrowLeftOutlined />}
            onClick={onBack}
          >
            {isMobile ? '返回' : '全部项目'}
          </Button>
          {!isMobile && <span className="text-tertiary">/</span>}
          <Select
            size={isMobile ? 'middle' : 'small'}
            showSearch
            optionFilterProp="label"
            value={folder.name}
            style={{ minWidth: isMobile ? 160 : 200, flex: isMobile ? 1 : undefined }}
            onChange={(nextName) => {
              const found = allFolders.find((w) => w.name === nextName);
              if (found) onSelectFolder(found, activeTab);
            }}
            options={allFolders.map((w) => ({
              value: w.name,
              label: `${w.name} (${w.permission === 'RW' ? '可修改' : '只读'})`,
            }))}
          />
        </div>

        <Space size={8} wrap>
          <Tooltip title={isRw ? '当前允许 AI 修改，点击切换为只读' : '当前只读，点击允许 AI 修改'}>
            <div className="proj-wb-perm-pill">
              <Switch
                size="small"
                checked={isRw}
                onChange={(checked) => onTogglePerm(folder, checked)}
              />
              <span className="text-12 fw-500">{isRw ? '可修改' : '只读'}</span>
            </div>
          </Tooltip>

          {!isMobile && (
            <>
              <Button size="small" icon={<FileTextOutlined />} onClick={() => onOpenIgnore(folder.name)}>
                隐藏文件
              </Button>
              <Button size="small" icon={<EditOutlined />} onClick={() => onEditFolder(folder)}>
                编辑
              </Button>
            </>
          )}

          <Dropdown menu={{ items: moreMenuItems }} trigger={['click']} placement="bottomRight">
            <Button
              size={isMobile ? 'middle' : 'small'}
              aria-label={`项目更多操作：${folder.name}`}
              icon={<MoreOutlined />}
            />
          </Dropdown>
        </Space>
      </div>

      {/* Hero Summary Card */}
      <div className="proj-wb-hero">
        <div className="proj-wb-hero-main">
          <div className={`pc-ws-avatar${isRw ? '' : ' ro'}`} style={{ width: 44, height: 44, fontSize: 20 }}>
            <FolderOutlined />
          </div>
          <div style={{ minWidth: 0, flex: 1 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <h2 className="proj-wb-title">{folder.name}</h2>
              <Tooltip title={`复制项目名称「${folder.name}」给 AI 使用`}>
                <Button
                  size="small"
                  type="text"
                  icon={<CopyOutlined />}
                  onClick={() => {
                    navigator.clipboard?.writeText(folder.name);
                    message.success(`已复制项目名称「${folder.name}」`);
                  }}
                />
              </Tooltip>
              <Tag color={isRw ? 'orange' : 'green'} style={{ margin: 0 }}>
                {isRw ? 'RW 可修改' : 'RO 只读'}
              </Tag>
              {folder.aliases?.map((al) => (
                <Tag key={al} style={{ margin: 0, fontSize: 11 }}>
                  {al}
                </Tag>
              ))}
            </div>
            {folder.description && (
              <div className="text-13 text-secondary" style={{ marginTop: 4 }}>
                {folder.description}
              </div>
            )}
            <div style={{ marginTop: 8, display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
              <Tooltip title="点击复制本机路径">
                <code
                  className="proj-wb-path-chip font-mono"
                  onClick={() => {
                    navigator.clipboard?.writeText(folder.path);
                    message.success('已复制目录路径');
                  }}
                >
                  {folder.path}
                </code>
              </Tooltip>
            </div>
          </div>
        </div>

        {/* Compact Interactive KPI Metrics */}
        <div className="proj-wb-metrics">
          <button
            type="button"
            className={`proj-wb-metric${activeTab === 'tasks' ? ' active' : ''}`}
            onClick={() => switchTab('tasks')}
          >
            <span className="proj-wb-metric-label">进行中 / 待办</span>
            <span className="proj-wb-metric-val">{openTaskCount}</span>
          </button>
          <button
            type="button"
            className={`proj-wb-metric${activeTab === 'timeline' ? ' active' : ''}`}
            onClick={() => switchTab('timeline')}
          >
            <span className="proj-wb-metric-label">近期文件改动</span>
            <span className="proj-wb-metric-val">{snapshots.length}</span>
          </button>
          <button
            type="button"
            className={`proj-wb-metric${activeTab === 'skills' ? ' active' : ''}`}
            onClick={() => switchTab('skills')}
          >
            <span className="proj-wb-metric-label">项目 Skills</span>
            <span className="proj-wb-metric-val">{projectSkills.length}</span>
          </button>
          <button
            type="button"
            className={`proj-wb-metric${activeTab === 'overview' ? ' active' : ''}`}
            onClick={() => switchTab('overview')}
          >
            <span className="proj-wb-metric-label">可访问连接</span>
            <span className="proj-wb-metric-val">{activeConnsForFolder.length}</span>
          </button>
        </div>
      </div>

      {/* Project Vision Card (`.mcp-server-box/VISION.md`) */}
      <ProjectVisionCard workspaceName={folder.name} />

      {/* Full-Width Section Navigation */}
      {isMobile ? (
        <div className="mobile-prio-grid" aria-label="项目工作台导航">
          {navTabs.map((t) => {
            const active = activeTab === t.key;
            return (
              <button
                key={t.key}
                type="button"
                className={`mobile-grid-btn inline${active ? ' active' : ''}`}
                onClick={() => switchTab(t.key)}
              >
                <span>{t.shortLabel}</span>
                {t.badge !== undefined && <span className="mobile-grid-btn-cnt">{t.badge}</span>}
              </button>
            );
          })}
        </div>
      ) : (
        <div className="proj-wb-tabs" role="tablist">
          {navTabs.map((t) => {
            const active = activeTab === t.key;
            return (
              <button
                key={t.key}
                type="button"
                role="tab"
                aria-selected={active}
                className={`proj-wb-tab${active ? ' active' : ''}`}
                onClick={() => switchTab(t.key)}
              >
                {t.icon}
                <span>{t.label}</span>
                {t.badge !== undefined && <span className="proj-wb-tab-badge">{t.badge}</span>}
              </button>
            );
          })}
        </div>
      )}

      {/* Main Content Surface */}
      <div className="proj-wb-body">
        {activeTab === 'tasks' && (
          <Card>
            <ProjectTasksTab workspaceName={folder.name} onChanged={onUpdated} />
          </Card>
        )}

        {activeTab === 'timeline' && (
          <Card>
            <ProjectTimelineTab workspaceName={folder.name} />
          </Card>
        )}

        {activeTab === 'skills' && (
          <Card>
            <Space direction="vertical" size={16} style={{ width: '100%' }}>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 10,
                  flexWrap: 'wrap',
                }}
              >
                <Typography.Text type="secondary" style={{ fontSize: 12.5 }}>
                  自动扫描本项目下的 <code>.mcp-server-box/skills</code>、<code>.claude/skills</code>、<code>.agents/skills</code>，优先级高于全局 Skills。
                </Typography.Text>
                <Button
                  size="small"
                  icon={<ReloadOutlined />}
                  loading={skillsLoading}
                  onClick={loadSkills}
                >
                  重新扫描
                </Button>
              </div>

              {skillsData && !skillsData.enabled && (
                <Tag color="warning" style={{ margin: 0 }}>
                  全局 Skills 注入当前已关闭，请前往「权限方案」开启后再使用
                </Tag>
              )}

              {skillsLoading && !skillsData ? (
                <Skeleton active paragraph={{ rows: 3 }} />
              ) : projectSkills.length === 0 ? (
                <Empty
                  image={Empty.PRESENTED_IMAGE_SIMPLE}
                  description="当前项目暂未发现项目级 Skill，可将 SKILL.md 放入 .claude/skills/<name>/SKILL.md 或 .mcp-server-box/skills/<name>/SKILL.md"
                />
              ) : (
                <div className="proj-wb-skills-grid">
                  {projectSkills.map((item) => (
                    <div
                      key={item.name}
                      className="proj-wb-skill-card"
                      style={{
                        opacity: item.enabled && (skillsData?.enabled ?? true) ? 1 : 0.55,
                      }}
                    >
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'flex-start',
                          justifyContent: 'space-between',
                          gap: 8,
                        }}
                      >
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <Space size={6} wrap>
                            <Typography.Text strong style={{ fontSize: 14 }}>
                              {item.name}
                            </Typography.Text>
                            <Tag color="purple" style={{ margin: 0, fontSize: 11 }}>
                              {relativeSkillSource(item.source_dir, folder.path)}
                            </Tag>
                          </Space>
                        </div>
                        <Switch
                          size="small"
                          checked={item.enabled}
                          disabled={!(skillsData?.enabled ?? true) || savingSkillCfg}
                          onChange={(checked) => handleToggleProjectSkill(item, checked)}
                        />
                      </div>

                      {item.description && (
                        <Typography.Paragraph
                          type="secondary"
                          ellipsis={{ rows: 2, tooltip: item.description }}
                          style={{ margin: '8px 0 0', fontSize: 12.5, lineHeight: 1.55 }}
                        >
                          {item.description}
                        </Typography.Paragraph>
                      )}

                      <div
                        style={{
                          marginTop: 'auto',
                          paddingTop: 10,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 8,
                        }}
                      >
                        <span className="text-12 text-tertiary">
                          {item.files.length > 1 ? `${item.files.length} 个文件` : 'SKILL.md'}
                        </span>
                        <Button
                          size="small"
                          type="link"
                          style={{ padding: 0, height: 'auto' }}
                          icon={<EyeOutlined />}
                          onClick={() => handlePreviewSkill(item)}
                        >
                          查看内容
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </Space>
          </Card>
        )}

        {activeTab === 'overview' && (
          <div className="proj-wb-overview-grid">
            <Space direction="vertical" size={16} style={{ width: '100%' }}>
              <Card
                title={
                  <Space size={6}>
                    <LinkOutlined />
                    <span>谁能访问及实际权限</span>
                  </Space>
                }
              >
                <EffectiveAccess
                  mode="by-connection"
                  folders={[folder]}
                  connections={activeConnsForFolder}
                  policies={policies}
                  onUpdated={onUpdated}
                />
              </Card>

              <Card
                title="最近文件改动"
                extra={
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
                  <Skeleton active paragraph={{ rows: 3 }} />
                ) : snapshots.length === 0 ? (
                  <Empty
                    image={Empty.PRESENTED_IMAGE_SIMPLE}
                    description="这个文件夹还没有被 AI 修改过"
                  />
                ) : (
                  <div className="task-snap-list">
                    {snapshots.slice(0, 10).map((snap) => (
                      <div key={snap.id} className="task-snap-row">
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <Space size={6} wrap>
                            <code className="font-mono text-12 text-primary" style={{ wordBreak: 'break-all' }}>
                              {snap.rel_path}
                            </code>
                            {snap.task_id && (
                              <Tag color="purple" style={{ margin: 0, fontSize: 11 }}>
                                {snap.task_id}
                              </Tag>
                            )}
                            {snap.rolled_back && <StatusDot status="idle" label="已撤销" muted />}
                          </Space>
                          <div className="text-11 text-tertiary" style={{ marginTop: 2 }}>
                            <RelativeTime value={snap.timestamp} /> · {snap.token_name}
                          </div>
                        </div>
                        <Space size={4}>
                          <Button size="small" type="link" onClick={() => handleOpenDiff(snap.id)}>
                            查看 Diff
                          </Button>
                          {!snap.rolled_back && (
                            <Popconfirm
                              title={`确认撤销对 ${snap.rel_path} 的改动？`}
                              description="撤销后将恢复该次修改前的内容。"
                              okText="确认撤销"
                              okButtonProps={{ danger: true }}
                              cancelText="取消"
                              onConfirm={() => handleUndo(snap)}
                            >
                              <Button size="small" icon={<RollbackOutlined />}>
                                撤销
                              </Button>
                            </Popconfirm>
                          )}
                        </Space>
                      </div>
                    ))}
                  </div>
                )}
              </Card>
            </Space>

            <Space direction="vertical" size={16} style={{ width: '100%' }}>
              <Card title="目录信息">
                <Descriptions size="small" bordered column={1}>
                  <Descriptions.Item label="项目名称">{folder.name}</Descriptions.Item>
                  <Descriptions.Item label="本机路径">
                    <Typography.Text code copyable className="font-mono text-12">
                      {folder.path}
                    </Typography.Text>
                  </Descriptions.Item>
                  <Descriptions.Item label="AI 代称">
                    {folder.aliases && folder.aliases.length > 0 ? (
                      folder.aliases.join(' / ')
                    ) : (
                      <span className="text-secondary">未设置</span>
                    )}
                  </Descriptions.Item>
                  <Descriptions.Item label="项目说明">
                    {folder.description || <span className="text-secondary">未填写</span>}
                  </Descriptions.Item>
                </Descriptions>
              </Card>

              <Card title="快捷操作">
                <Space direction="vertical" size={8} style={{ width: '100%' }}>
                  <Button block icon={<CopyOutlined />} onClick={copyPromptForFolder}>
                    复制给 AI 的项目定位提示语
                  </Button>
                  <Button block icon={<FileTextOutlined />} onClick={() => onOpenIgnore(folder.name)}>
                    管理对 AI 隐藏的文件 (.mcpignore)
                  </Button>
                  <Button block icon={<EditOutlined />} onClick={() => onEditFolder(folder)}>
                    编辑项目名称、别名与说明
                  </Button>
                </Space>
              </Card>
            </Space>
          </div>
        )}
      </div>

      <Modal
        open={!!previewSkill}
        title={previewSkill ? `项目 Skill：${previewSkill.name}` : ''}
        width={720}
        onCancel={() => setPreviewSkill(null)}
        footer={<Button onClick={() => setPreviewSkill(null)}>关闭</Button>}
      >
        <Input.TextArea
          rows={16}
          readOnly
          value={previewSkill?.content ?? ''}
          style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 12 }}
        />
      </Modal>

      <Modal
        open={deleteModalOpen}
        title={`移除项目文件夹「${folder.name}」？`}
        okText="确认移除"
        okButtonProps={{ danger: true }}
        cancelText="取消"
        onCancel={() => setDeleteModalOpen(false)}
        onOk={() => {
          setDeleteModalOpen(false);
          onDeleteFolder(folder.name);
        }}
      >
        <div className="text-14 text-secondary">
          移除后 AI 将无法再访问此目录，但<strong className="text-primary">不会删除本机上的任何文件</strong>。
        </div>
      </Modal>

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
        onRollback={(id) => {
          const target = snapshots.find((s) => s.id === id);
          if (target) handleUndo(target);
        }}
      />
    </div>
  );
};
