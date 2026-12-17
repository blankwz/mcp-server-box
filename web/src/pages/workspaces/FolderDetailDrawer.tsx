import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Skeleton,
  Space,
  Switch,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BookOutlined,
  CheckSquareOutlined,
  ClockCircleOutlined,
  EyeOutlined,
  FolderOutlined,
  ReloadOutlined,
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
import { EffectiveAccess, RelativeTime, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import type { HostSkillItem, SkillsOverviewResp } from '../tools/SkillsSection';
import { ProjectTasksTab } from './ProjectTasksTab';
import { ProjectTimelineTab } from './ProjectTimelineTab';

export type FolderDrawerTab = 'overview' | 'tasks' | 'timeline' | 'conversations' | 'skills';

export interface FolderDetailDrawerProps {
  folder: WorkspaceItem | null;
  initialTab?: FolderDrawerTab;
  connections: TokenItem[];
  policies: PolicyProfile[];
  onClose: () => void;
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

export const FolderDetailDrawer: React.FC<FolderDetailDrawerProps> = ({
  folder,
  initialTab = 'overview',
  connections,
  policies,
  onClose,
  onUpdated,
}) => {
  const { navigate } = useNavigation();
  const [activeTab, setActiveTab] = useState<FolderDrawerTab>(initialTab);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const [skillsData, setSkillsData] = useState<SkillsOverviewResp | null>(null);
  const [skillsLoading, setSkillsLoading] = useState(false);
  const [savingSkillCfg, setSavingSkillCfg] = useState(false);
  const [previewSkill, setPreviewSkill] = useState<{ name: string; content: string } | null>(null);

  const loadSnaps = useCallback(async (wsName: string) => {
    setLoading(true);
    try {
      const data = await apiFetch<SnapshotItem[]>(
        `/api/admin/snapshots?workspace=${encodeURIComponent(wsName)}&limit=10`
      );
      setSnapshots(data);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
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
    if (folder) {
      setActiveTab(initialTab === 'conversations' ? 'timeline' : initialTab);
      loadSnaps(folder.name);
      loadSkills();
    }
  }, [folder?.name, initialTab, loadSnaps, loadSkills]);

  const projectSkills = useMemo(() => {
    if (!folder || !skillsData) return [];
    return skillsData.skills.filter((s) => s.workspace === folder.name);
  }, [folder, skillsData]);

  const activeConnsForFolder = folder
    ? connections.filter(
        (c) =>
          !c.revoked &&
          (!c.allowed_workspaces ||
            c.allowed_workspaces.length === 0 ||
            c.allowed_workspaces.includes(folder.name))
      )
    : [];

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
      if (folder) loadSnaps(folder.name);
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

  return (
    <>
      <Drawer
        title={
          folder ? (
            <Space size={8}>
              <FolderOutlined />
              <span>{folder.name}</span>
              <Tag color={folder.permission === 'RW' ? 'orange' : 'green'} style={{ margin: 0 }}>
                {folder.permission === 'RW' ? '可修改' : '只读'}
              </Tag>
            </Space>
          ) : (
            '项目工作台'
          )
        }
        open={!!folder}
        onClose={onClose}
        width={720}
      >
        {folder && (
          <Tabs
            activeKey={activeTab}
            onChange={(key) => setActiveTab(key as FolderDrawerTab)}
            items={[
              {
                key: 'overview',
                label: '概览与权限',
                children: (
                  <Space direction="vertical" size={24} style={{ width: '100%' }}>
                    <Descriptions size="small" bordered column={1}>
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

                    <div>
                      <div className="text-14 fw-600 text-primary" style={{ marginBottom: 8 }}>
                        谁能访问及实际权限
                      </div>
                      <div className="surface-subtle">
                        <EffectiveAccess
                          mode="by-connection"
                          folders={[folder]}
                          connections={activeConnsForFolder}
                          policies={policies}
                          onUpdated={onUpdated}
                        />
                      </div>
                    </div>

                    <div>
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          marginBottom: 8,
                        }}
                      >
                        <span className="text-14 fw-600 text-primary">最近改动</span>
                        <Button
                          type="link"
                          size="small"
                          onClick={() => {
                            onClose();
                            navigate('activity', { folder: folder.name });
                          }}
                        >
                          查看全部活动 →
                        </Button>
                      </div>
                      {loading ? (
                        <Skeleton active paragraph={{ rows: 3 }} />
                      ) : snapshots.length === 0 ? (
                        <div className="surface-subtle text-12 text-secondary">
                          这个文件夹还没有被 AI 修改过。
                        </div>
                      ) : (
                        <div className="surface-subtle">
                          {snapshots.slice(0, 6).map((snap) => (
                            <div
                              key={snap.id}
                              style={{
                                display: 'flex',
                                alignItems: 'center',
                                justifyContent: 'space-between',
                                gap: 8,
                                padding: '8px 0',
                                borderBottom: '1px solid var(--border-secondary)',
                                flexWrap: 'wrap',
                              }}
                            >
                              <Space size={8} wrap>
                                <RelativeTime value={snap.timestamp} />
                                <code className="font-mono text-12 text-primary">
                                  {snap.rel_path}
                                </code>
                                {snap.rolled_back && (
                                  <StatusDot status="idle" label="已撤销" muted />
                                )}
                              </Space>
                              <Space size={4}>
                                <Button
                                  size="small"
                                  type="link"
                                  onClick={() => handleOpenDiff(snap.id)}
                                >
                                  查看改动
                                </Button>
                                {!snap.rolled_back && (
                                  <Popconfirm
                                    title={`确认撤销对 ${snap.rel_path} 的改动？`}
                                    description="撤销后将恢复该次修改前的内容，当前内容无法再通过界面还原。"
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
                    </div>
                  </Space>
                ),
              },
              {
                key: 'tasks',
                label: (
                  <Space size={6}>
                    <CheckSquareOutlined />
                    <span>待办任务</span>
                  </Space>
                ),
                children: (
                  <ProjectTasksTab workspaceName={folder.name} onChanged={onUpdated} />
                ),
              },
              {
                key: 'timeline',
                label: (
                  <Space size={6}>
                    <ClockCircleOutlined />
                    <span>时间线</span>
                  </Space>
                ),
                children: <ProjectTimelineTab workspaceName={folder.name} />,
              },
              {
                key: 'skills',
                label: (
                  <Space size={6}>
                    <BookOutlined />
                    <span>项目 Skills</span>
                    <Tag color={projectSkills.length > 0 ? 'purple' : 'default'} style={{ margin: 0 }}>
                      {projectSkills.length}
                    </Tag>
                  </Space>
                ),
                children: (
                  <Space direction="vertical" size={14} style={{ width: '100%' }}>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 10,
                        flexWrap: 'wrap',
                      }}
                    >
                      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        自动扫描本项目下的 <code>.mcp-server-box/skills</code>、
                        <code>.claude/skills</code>、<code>.agents/skills</code>，优先级高于全局 Skills。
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
                      <div
                        style={{
                          borderRadius: 8,
                          border: '1px solid var(--border-subtle)',
                          background: 'var(--bg-subtle)',
                          overflow: 'hidden',
                        }}
                      >
                        {projectSkills.map((item, idx) => (
                          <div
                            key={item.name}
                            style={{
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'space-between',
                              gap: 12,
                              padding: '10px 14px',
                              borderBottom:
                                idx < projectSkills.length - 1
                                  ? '1px solid var(--border-subtle)'
                                  : 'none',
                              opacity: item.enabled && (skillsData?.enabled ?? true) ? 1 : 0.55,
                            }}
                          >
                            <div style={{ minWidth: 0, flex: 1 }}>
                              <Space size={6} wrap>
                                <Typography.Text strong style={{ fontSize: 13.5 }}>
                                  {item.name}
                                </Typography.Text>
                                <Tag color="purple" style={{ margin: 0, fontSize: 11 }}>
                                  {relativeSkillSource(item.source_dir, folder.path)}
                                </Tag>
                                {item.files.length > 1 && (
                                  <Tooltip title={item.files.join(', ')}>
                                    <Tag style={{ margin: 0, fontSize: 11 }}>
                                      {item.files.length} 个文件
                                    </Tag>
                                  </Tooltip>
                                )}
                              </Space>
                              {item.description && (
                                <Typography.Paragraph
                                  type="secondary"
                                  ellipsis={{ rows: 2, tooltip: item.description }}
                                  style={{ margin: '4px 0 0', fontSize: 12, lineHeight: 1.5 }}
                                >
                                  {item.description}
                                </Typography.Paragraph>
                              )}
                            </div>

                            <Space size={6} style={{ flexShrink: 0 }}>
                              <Button
                                size="small"
                                type="text"
                                icon={<EyeOutlined />}
                                onClick={() => handlePreviewSkill(item)}
                              >
                                查看
                              </Button>
                              <Switch
                                size="small"
                                checked={item.enabled}
                                disabled={!(skillsData?.enabled ?? true) || savingSkillCfg}
                                onChange={(checked) => handleToggleProjectSkill(item, checked)}
                              />
                            </Space>
                          </div>
                        ))}
                      </div>
                    )}
                  </Space>
                ),
              },
            ]}
          />
        )}
      </Drawer>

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
    </>
  );
};
