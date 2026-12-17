import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Card,
  Collapse,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BookOutlined,
  CloseCircleOutlined,
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FolderOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { useNavigation } from '../../utils/navigation';

export interface HostSkillItem {
  name: string;
  description: string;
  path: string;
  source_dir: string;
  workspace?: string | null;
  files: string[];
  enabled: boolean;
  managed: boolean;
}

export interface SkillsOverviewResp {
  enabled: boolean;
  paths: string[];
  disabled_skills: string[];
  managed_dir: string;
  skills: HostSkillItem[];
}

interface SkillGroup {
  sourceDir: string;
  managed: boolean;
  items: HostSkillItem[];
  enabledCount: number;
}

const DEFAULT_SKILL_TEMPLATE = `---
name: my-workflow
description: 描述何时应自动触发此技能，例如排查本机服务、发版或项目规范。
---

# 使用说明

1. 明确列出 AI 需要遵循的步骤与检查清单。
2. 说明应优先调用哪些 HomeMcpBox 工具。
`;

function formatSourceLabel(sourceDir: string): string {
  const normalized = sourceDir.replace(/\\/g, '/').replace(/\/+$/, '');
  const parts = normalized.split('/').filter(Boolean);
  if (parts.length >= 2) {
    return `~/${parts.slice(-2).join('/')}`;
  }
  return sourceDir;
}

export const SkillsSection: React.FC = () => {
  const { navigate } = useNavigation();
  const [data, setData] = useState<SkillsOverviewResp | null>(null);
  const [loading, setLoading] = useState(false);
  const [savingCfg, setSavingCfg] = useState(false);

  const [showSettings, setShowSettings] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<'' | 'enabled' | 'disabled'>('');
  const [openKeys, setOpenKeys] = useState<string[]>([]);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingReadOnly, setEditingReadOnly] = useState(false);
  const [skillName, setSkillName] = useState('');
  const [skillContent, setSkillContent] = useState('');
  const [savingSkill, setSavingSkill] = useState(false);

  const loadSkills = useCallback(async () => {
    setLoading(true);
    try {
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills');
      setData(resp);
    } catch (e: any) {
      message.error(`加载本机 Skills 失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadSkills();
  }, [loadSkills]);

  const updateConfig = async (patch: {
    enabled?: boolean;
    paths?: string[];
    disabled_skills?: string[];
  }) => {
    setSavingCfg(true);
    try {
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills/config', {
        method: 'PUT',
        body: JSON.stringify(patch),
      });
      setData((prev) =>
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
      message.success('Skills 配置已保存，AI 下次拉取工具列表即可生效');
    } catch (e: any) {
      message.error(`保存配置失败：${e.message}`);
    } finally {
      setSavingCfg(false);
    }
  };

  const toggleSingleSkill = async (item: HostSkillItem, nextEnabled: boolean) => {
    if (!data) return;
    const key = item.name.toLowerCase();
    const set = new Set((data.disabled_skills || []).map((s) => s.toLowerCase()));
    if (nextEnabled) {
      set.delete(key);
    } else {
      set.add(key);
    }
    await updateConfig({ disabled_skills: Array.from(set) });
  };

  const toggleGroupSkills = async (group: SkillGroup, nextEnabled: boolean) => {
    if (!data) return;
    const set = new Set((data.disabled_skills || []).map((s) => s.toLowerCase()));
    for (const item of group.items) {
      const key = item.name.toLowerCase();
      if (nextEnabled) {
        set.delete(key);
      } else {
        set.add(key);
      }
    }
    await updateConfig({ disabled_skills: Array.from(set) });
  };

  const openCreateModal = () => {
    setEditingReadOnly(false);
    setSkillName('');
    setSkillContent(DEFAULT_SKILL_TEMPLATE);
    setModalOpen(true);
  };

  const openEditModal = async (item: HostSkillItem) => {
    try {
      const resp = await apiFetch<{ skill: HostSkillItem; content: string }>(
        `/api/admin/skills/${encodeURIComponent(item.name)}`
      );
      setSkillName(resp.skill.name);
      setSkillContent(resp.content);
      setEditingReadOnly(!resp.skill.managed);
      setModalOpen(true);
    } catch (e: any) {
      message.error(`读取 SKILL.md 失败：${e.message}`);
    }
  };

  const handleSaveSkill = async () => {
    const trimmed = skillName.trim();
    if (!trimmed) {
      message.warning('请填写 Skill 名称（仅支持字母、数字、-、_）');
      return;
    }
    setSavingSkill(true);
    try {
      await apiFetch('/api/admin/skills', {
        method: 'POST',
        body: JSON.stringify({ name: trimmed, content: skillContent }),
      });
      message.success(`已保存 Skill「${trimmed}」`);
      setModalOpen(false);
      await loadSkills();
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSavingSkill(false);
    }
  };

  const handleDeleteSkill = async (name: string) => {
    try {
      await apiFetch(`/api/admin/skills/${encodeURIComponent(name)}`, { method: 'DELETE' });
      message.success(`已删除 Skill「${name}」`);
      await loadSkills();
    } catch (e: any) {
      message.error(`删除失败：${e.message}`);
    }
  };

  const { globalSkills, projectCount, globalEnabledCount } = useMemo(() => {
    const all = data?.skills ?? [];
    const global = all.filter((s) => !s.workspace);
    const project = all.length - global.length;
    return {
      globalSkills: global,
      projectCount: project,
      globalEnabledCount: global.filter((s) => s.enabled).length,
    };
  }, [data]);

  const groups = useMemo<SkillGroup[]>(() => {
    const q = searchQuery.trim().toLowerCase();
    const map = new Map<string, SkillGroup>();
    for (const item of globalSkills) {
      if (statusFilter === 'enabled' && !item.enabled) continue;
      if (statusFilter === 'disabled' && item.enabled) continue;
      if (
        q &&
        !item.name.toLowerCase().includes(q) &&
        !(item.description || '').toLowerCase().includes(q) &&
        !item.source_dir.toLowerCase().includes(q)
      ) {
        continue;
      }
      let g = map.get(item.source_dir);
      if (!g) {
        g = {
          sourceDir: item.source_dir,
          managed: item.managed,
          items: [],
          enabledCount: 0,
        };
        map.set(item.source_dir, g);
      }
      g.items.push(item);
      if (item.enabled) g.enabledCount += 1;
    }
    return Array.from(map.values()).sort((a, b) => {
      if (a.managed !== b.managed) return a.managed ? -1 : 1;
      return a.sourceDir.localeCompare(b.sourceDir);
    });
  }, [globalSkills, searchQuery, statusFilter]);

  const activeCollapseKeys = useMemo(() => {
    if (searchQuery.trim() || statusFilter) {
      return groups.map((g) => g.sourceDir);
    }
    return openKeys;
  }, [searchQuery, statusFilter, groups, openKeys]);

  return (
    <Card
      title={
        <Space size={8} wrap>
          <BookOutlined />
          <span>本机全局 Skills</span>
          {data && (
            <Tag color={data.enabled ? 'geekblue' : 'default'} style={{ margin: 0 }}>
              {data.enabled
                ? `已启用 ${globalEnabledCount} / ${globalSkills.length}`
                : '全局已关闭'}
            </Tag>
          )}
          {projectCount > 0 && (
            <Tag
              color="blue"
              style={{ margin: 0, cursor: 'pointer' }}
              onClick={() => navigate('folders')}
            >
              另有 {projectCount} 个项目级 → 项目文件夹
            </Tag>
          )}
        </Space>
      }
      extra={
        <Space size={8} wrap>
          <Switch
            size="small"
            checked={data?.enabled ?? true}
            loading={savingCfg}
            onChange={(checked) => updateConfig({ enabled: checked })}
            checkedChildren="启用"
            unCheckedChildren="关闭"
          />
          <Button
            size="small"
            type={showSettings ? 'default' : 'text'}
            icon={<SettingOutlined />}
            onClick={() => setShowSettings((v) => !v)}
          >
            目录设置
          </Button>
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadSkills}>
            重新扫描
          </Button>
          <Button size="small" type="primary" icon={<PlusOutlined />} onClick={openCreateModal}>
            新建 Skill
          </Button>
        </Space>
      }
    >
      <Space direction="vertical" size={14} style={{ width: '100%' }}>
        {showSettings && data && (
          <div
            style={{
              padding: '12px 14px',
              borderRadius: 8,
              border: '1px solid var(--border-subtle)',
              background: 'var(--bg-subtle)',
            }}
          >
            <Space direction="vertical" size={8} style={{ width: '100%' }}>
              <Typography.Text type="secondary" style={{ fontSize: 12, lineHeight: 1.6 }}>
                按目录折叠管理全局 <code>SKILL.md</code>，支持整目录一键启停。项目专属 Skills 已归入「项目文件夹」详情页管理。
              </Typography.Text>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
                  全局扫描目录（首项为托管新建目录：<code>{data.managed_dir}</code>）
                </div>
                <Select
                  mode="tags"
                  style={{ width: '100%' }}
                  value={data.paths}
                  disabled={savingCfg}
                  onChange={(vals) => {
                    if (vals.length > 0) {
                      updateConfig({ paths: vals });
                    }
                  }}
                  placeholder="例如 ~/.mcp-server-box/skills"
                />
              </div>
            </Space>
          </div>
        )}

        {globalSkills.length > 0 && (
          <div
            style={{
              display: 'flex',
              flexWrap: 'wrap',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 10,
            }}
          >
            <Space size={8} wrap style={{ flex: '1 1 280px' }}>
              <Input
                allowClear
                prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
                placeholder="搜索全局 Skill 名称、描述或目录..."
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                style={{ width: 280, maxWidth: '100%', borderRadius: 9999 }}
              />
              <Select
                allowClear
                placeholder="全部状态"
                value={statusFilter || undefined}
                onChange={(v) => setStatusFilter((v || '') as '' | 'enabled' | 'disabled')}
                style={{ width: 120 }}
                options={[
                  { value: 'enabled', label: '已启用' },
                  { value: 'disabled', label: '已停用' },
                ]}
              />
              {(searchQuery.trim() || statusFilter) && (
                <Button
                  type="text"
                  size="small"
                  icon={<CloseCircleOutlined />}
                  onClick={() => {
                    setSearchQuery('');
                    setStatusFilter('');
                  }}
                  style={{ color: 'var(--color-primary)' }}
                >
                  重置筛选
                </Button>
              )}
            </Space>
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
              共 {groups.length} 个来源目录，默认折叠；点击目录右侧开关可批量启停
            </Typography.Text>
          </div>
        )}

        {!data || globalSkills.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂未在全局目录中发现 SKILL.md，点击右上角「新建 Skill」或前往「项目文件夹」查看项目级 Skills"
          />
        ) : groups.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="当前筛选条件下没有匹配的全局 Skill"
          >
            <Button
              onClick={() => {
                setSearchQuery('');
                setStatusFilter('');
              }}
            >
              重置筛选
            </Button>
          </Empty>
        ) : (
          <Collapse
            size="small"
            activeKey={activeCollapseKeys}
            onChange={(keys) => {
              if (!searchQuery.trim()) {
                setOpenKeys(Array.isArray(keys) ? keys.map(String) : [String(keys)]);
              }
            }}
            items={groups.map((group) => {
              const allEnabled = group.enabledCount === group.items.length;
              const someEnabled = group.enabledCount > 0;
              return {
                key: group.sourceDir,
                label: (
                  <Space size={8} wrap>
                    <FolderOutlined style={{ color: 'var(--text-secondary)' }} />
                    {group.managed ? (
                      <Tag color="blue" style={{ margin: 0 }}>
                        托管目录
                      </Tag>
                    ) : (
                      <Tooltip title={group.sourceDir}>
                        <Typography.Text strong style={{ fontSize: 13 }}>
                          {formatSourceLabel(group.sourceDir)}
                        </Typography.Text>
                      </Tooltip>
                    )}
                    <Tag style={{ margin: 0, fontSize: 11 }}>
                      已启用 {group.enabledCount} / {group.items.length}
                    </Tag>
                  </Space>
                ),
                extra: (
                  <div onClick={(e) => e.stopPropagation()}>
                    <Space size={6}>
                      <Tooltip
                        title={
                          allEnabled
                            ? '一键禁用该目录下全部 Skill'
                            : '一键启用该目录下全部 Skill'
                        }
                      >
                        <Switch
                          size="small"
                          checked={someEnabled}
                          disabled={!data.enabled || savingCfg}
                          onChange={(checked) => toggleGroupSkills(group, checked)}
                        />
                      </Tooltip>
                    </Space>
                  </div>
                ),
                children: (
                  <div style={{ display: 'flex', flexDirection: 'column' }}>
                    {group.items.map((item, idx) => (
                      <div
                        key={item.name}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 10,
                          padding: '7px 6px',
                          borderBottom:
                            idx < group.items.length - 1
                              ? '1px solid var(--border-subtle)'
                              : 'none',
                          opacity: item.enabled && data.enabled ? 1 : 0.55,
                        }}
                      >
                        <Typography.Text
                          strong
                          ellipsis={{ tooltip: item.name }}
                          style={{ width: 170, flexShrink: 0, fontSize: 13 }}
                        >
                          {item.name}
                        </Typography.Text>

                        <Typography.Text
                          type="secondary"
                          ellipsis={{ tooltip: item.description || undefined }}
                          style={{ flex: 1, minWidth: 0, fontSize: 12 }}
                        >
                          {item.description || '（无描述）'}
                        </Typography.Text>

                        {item.files.length > 1 && (
                          <Tooltip
                            title={
                              item.files.slice(0, 10).join(', ') +
                              (item.files.length > 10 ? ' …' : '')
                            }
                          >
                            <Tag style={{ margin: 0, fontSize: 11, flexShrink: 0 }}>
                              {item.files.length} 文件
                            </Tag>
                          </Tooltip>
                        )}

                        <Space size={4} style={{ flexShrink: 0 }}>
                          <Tooltip title={item.managed ? '编辑 SKILL.md' : '查看 SKILL.md'}>
                            <Button
                              size="small"
                              type="text"
                              icon={item.managed ? <EditOutlined /> : <EyeOutlined />}
                              onClick={() => openEditModal(item)}
                            />
                          </Tooltip>
                          {item.managed && (
                            <Popconfirm
                              title={`确认删除 Skill「${item.name}」？`}
                              description="将删除托管目录下该 Skill 的整个文件夹，无法撤销。"
                              okText="确认删除"
                              cancelText="取消"
                              okButtonProps={{ danger: true }}
                              onConfirm={() => handleDeleteSkill(item.name)}
                            >
                              <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                            </Popconfirm>
                          )}
                          <Switch
                            size="small"
                            checked={item.enabled}
                            disabled={!data.enabled || savingCfg}
                            onChange={(checked) => toggleSingleSkill(item, checked)}
                          />
                        </Space>
                      </div>
                    ))}
                  </div>
                ),
              };
            })}
          />
        )}
      </Space>

      <Modal
        open={modalOpen}
        title={
          editingReadOnly
            ? `查看外部 Skill：${skillName}`
            : skillName
              ? `编辑 Skill：${skillName}`
              : '新建本机 Skill'
        }
        width={720}
        onCancel={() => setModalOpen(false)}
        footer={
          editingReadOnly ? (
            <Button onClick={() => setModalOpen(false)}>关闭</Button>
          ) : (
            <Space>
              <Button onClick={() => setModalOpen(false)}>取消</Button>
              <Button type="primary" loading={savingSkill} onClick={handleSaveSkill}>
                保存到托管目录
              </Button>
            </Space>
          )
        }
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              Skill 名称（目录名，支持字母/数字/<code>-</code>/<code>_</code>）
            </div>
            <Input
              value={skillName}
              disabled={editingReadOnly}
              onChange={(e) => setSkillName(e.target.value)}
              placeholder="例如 deploy-helper"
            />
          </div>
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              SKILL.md 内容（需包含 <code>---</code> YAML Frontmatter 与 <code>name:</code> / <code>description:</code>）
            </div>
            <Input.TextArea
              rows={14}
              value={skillContent}
              readOnly={editingReadOnly}
              onChange={(e) => setSkillContent(e.target.value)}
              style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 12 }}
            />
          </div>
        </Space>
      </Modal>
    </Card>
  );
};
