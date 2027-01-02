import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Collapse,
  Input,
  Modal,
  Popconfirm,
  Select,
  Switch,
  Tooltip,
  message,
} from 'antd';
import {
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FolderOutlined,
  PlusOutlined,
  ReloadOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { EmptyState, FilterBar, Section, StatusChip } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { sliceWithThreshold } from '../../utils/magpieUx';
import styles from './tools.module.css';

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

export function SkillsSection() {
  const { navigate } = useNavigation();
  const [data, setData] = useState<SkillsOverviewResp | null>(null);
  const [loading, setLoading] = useState(false);
  const [savingCfg, setSavingCfg] = useState(false);

  const [showSettings, setShowSettings] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<'all' | 'enabled' | 'disabled'>('all');
  const [openKeys, setOpenKeys] = useState<string[]>([]);
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});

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
      setOpenKeys((prev) => {
        if (prev.length > 0) return prev;
        const firstDir = resp.skills.find((s) => !s.workspace)?.source_dir;
        return firstDir ? [firstDir] : [];
      });
    } catch (e: unknown) {
      message.error(`加载本机 Skills 失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSkills();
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
    } catch (e: unknown) {
      message.error(`保存配置失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setSavingCfg(false);
    }
  };

  const toggleSingleSkill = async (item: HostSkillItem, nextEnabled: boolean) => {
    if (!data) return;
    const key = item.name.toLowerCase();
    const set = new Set((data.disabled_skills || []).map((s) => s.toLowerCase()));
    if (nextEnabled) set.delete(key);
    else set.add(key);
    await updateConfig({ disabled_skills: Array.from(set) });
  };

  const toggleGroupSkills = async (group: SkillGroup, nextEnabled: boolean) => {
    if (!data) return;
    const set = new Set((data.disabled_skills || []).map((s) => s.toLowerCase()));
    for (const item of group.items) {
      const key = item.name.toLowerCase();
      if (nextEnabled) set.delete(key);
      else set.add(key);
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
    } catch (e: unknown) {
      message.error(`读取 SKILL.md 失败：${e instanceof Error ? e.message : '未知错误'}`);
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
    } catch (e: unknown) {
      message.error(`保存失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setSavingSkill(false);
    }
  };

  const handleDeleteSkill = async (name: string) => {
    try {
      await apiFetch(`/api/admin/skills/${encodeURIComponent(name)}`, { method: 'DELETE' });
      message.success(`已删除 Skill「${name}」`);
      await loadSkills();
    } catch (e: unknown) {
      message.error(`删除失败：${e instanceof Error ? e.message : '未知错误'}`);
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
    return Array.from(map.values())
      .map((g) => ({
        ...g,
        items: [...g.items].sort((a, b) => {
          if (a.enabled !== b.enabled) return a.enabled ? -1 : 1;
          return a.name.localeCompare(b.name);
        }),
      }))
      .sort((a, b) => {
        if (a.managed !== b.managed) return a.managed ? -1 : 1;
        return a.sourceDir.localeCompare(b.sourceDir);
      });
  }, [globalSkills, searchQuery, statusFilter]);

  const activeCollapseKeys = useMemo(() => {
    if (searchQuery.trim() || statusFilter !== 'all') {
      return groups.map((g) => g.sourceDir);
    }
    return openKeys;
  }, [searchQuery, statusFilter, groups, openKeys]);

  return (
    <Section
      title="本机全局 Skills（AI 作业手册）"
      description="Skills 是写给 AI 看的标准操作指南（SKILL.md），开启后 AI 会按手册步骤规范干活，且不会突破你的权限方案边界。项目专属 Skills 请在「项目」中管理。"
      actions={
        <div className="mb-row-wrap">
          {data && (
            <StatusChip tone={data.enabled ? 'accent' : 'neutral'}>
              {data.enabled
                ? `已启用 ${globalEnabledCount}/${globalSkills.length}`
                : '全局已关闭'}
            </StatusChip>
          )}
          {projectCount > 0 && (
            <Button size="small" type="link" onClick={() => navigate('folders')}>
              另有 {projectCount} 个项目级 →
            </Button>
          )}
          <Switch
            size="small"
            checked={data?.enabled ?? true}
            loading={savingCfg}
            onChange={(checked) => void updateConfig({ enabled: checked })}
          />
          <Button
            size="small"
            type={showSettings ? 'default' : 'text'}
            icon={<SettingOutlined />}
            onClick={() => setShowSettings((v) => !v)}
          >
            目录设置
          </Button>
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => void loadSkills()}
          >
            重新扫描
          </Button>
          <Button size="small" icon={<PlusOutlined />} onClick={openCreateModal}>
            新建 Skill
          </Button>
        </div>
      }
    >
      <div className={styles.guardPanel}>
        {showSettings && data && (
          <div className="mb-subtle-box mb-stack-8">
            <div className="mb-text-xs mb-muted">
              全局扫描目录（首项为托管新建目录：<code className="mb-mono">{data.managed_dir}</code>）
            </div>
            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              value={data.paths}
              disabled={savingCfg}
              onChange={(vals) => {
                if (vals.length > 0) void updateConfig({ paths: vals });
              }}
              placeholder="例如 ~/.mcp-server-box/skills"
            />
          </div>
        )}

        {globalSkills.length > 0 && (
          <FilterBar
            searchValue={searchQuery}
            searchPlaceholder="搜索 Skill 名称或描述…"
            onSearchChange={setSearchQuery}
            chips={[
              { key: 'all', label: '全部', count: globalSkills.length },
              { key: 'enabled', label: '已启用', count: globalEnabledCount },
              {
                key: 'disabled',
                label: '已停用',
                count: globalSkills.length - globalEnabledCount,
              },
            ]}
            activeChip={statusFilter}
            onChipChange={(k) => setStatusFilter(k as 'all' | 'enabled' | 'disabled')}
            hasActiveFilter={Boolean(searchQuery.trim()) || statusFilter !== 'all'}
            onClear={() => {
              setSearchQuery('');
              setStatusFilter('all');
            }}
            resultCount={groups.length}
            resultUnit="个目录"
          />
        )}

        {!data || globalSkills.length === 0 ? (
          <EmptyState
            title="暂未在全局目录中发现 SKILL.md"
            description="点击右上角「新建 Skill」，或前往「项目」查看项目级 Skills。"
            action={<Button onClick={openCreateModal}>新建 Skill</Button>}
          />
        ) : groups.length === 0 ? (
          <EmptyState
            title="当前筛选条件下没有匹配的全局 Skill"
            action={
              <Button
                onClick={() => {
                  setSearchQuery('');
                  setStatusFilter('all');
                }}
              >
                清空筛选
              </Button>
            }
          />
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
                  <div className="mb-row-wrap">
                    <FolderOutlined className="mb-muted" />
                    {group.managed ? (
                      <StatusChip tone="accent">托管目录</StatusChip>
                    ) : (
                      <Tooltip title={group.sourceDir}>
                        <span className="mb-text-sm mb-fw-500">
                          {formatSourceLabel(group.sourceDir)}
                        </span>
                      </Tooltip>
                    )}
                    <StatusChip tone="neutral">
                      已启用 {group.enabledCount}/{group.items.length}
                    </StatusChip>
                  </div>
                ),
                extra: (
                  <div onClick={(e) => e.stopPropagation()}>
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
                        onChange={(checked) => void toggleGroupSkills(group, checked)}
                      />
                    </Tooltip>
                  </div>
                ),
                children: (() => {
                  const isGroupExpanded =
                    Boolean(searchQuery.trim()) || Boolean(expandedGroups[group.sourceDir]);
                  const { visible, hiddenCount, isTruncated } = sliceWithThreshold(
                    group.items,
                    isGroupExpanded
                  );
                  return (
                    <div>
                      {visible.map((item) => (
                        <div
                          key={item.name}
                          className={
                            item.enabled && data.enabled
                              ? styles.skillRow
                              : `${styles.skillRow} ${styles.skillRowDim}`
                          }
                        >
                          <span className={styles.skillName} title={item.name}>
                            {item.name}
                          </span>
                          <span className={styles.skillDesc} title={item.description || undefined}>
                            {item.description || '（无描述）'}
                          </span>
                          <div className="mb-row">
                            {item.files.length > 1 && (
                              <StatusChip tone="neutral">{item.files.length} 文件</StatusChip>
                            )}
                            <Tooltip title={item.managed ? '编辑 SKILL.md' : '查看 SKILL.md'}>
                              <Button
                                size="small"
                                type="text"
                                icon={item.managed ? <EditOutlined /> : <EyeOutlined />}
                                onClick={() => void openEditModal(item)}
                              />
                            </Tooltip>
                            {item.managed && (
                              <Popconfirm
                                title={`确认删除 Skill「${item.name}」？`}
                                description="将删除托管目录下该 Skill 的整个文件夹，无法撤销。"
                                okText="确认删除"
                                cancelText="取消"
                                okButtonProps={{ danger: true }}
                                onConfirm={() => void handleDeleteSkill(item.name)}
                              >
                                <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                              </Popconfirm>
                            )}
                            <Switch
                              size="small"
                              checked={item.enabled}
                              disabled={!data.enabled || savingCfg}
                              onChange={(checked) => void toggleSingleSkill(item, checked)}
                            />
                          </div>
                        </div>
                      ))}
                      {!searchQuery.trim() && group.items.length > 7 && (
                        <div className="mb-row-wrap">
                          <Button
                            size="small"
                            type="link"
                            onClick={() =>
                              setExpandedGroups((prev) => ({
                                ...prev,
                                [group.sourceDir]: !prev[group.sourceDir],
                              }))
                            }
                          >
                            {isTruncated ? `展开其余 ${hiddenCount} 个 Skill` : '收起列表'}
                          </Button>
                        </div>
                      )}
                    </div>
                  );
                })(),
              };
            })}
          />
        )}
      </div>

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
            <div className="mb-row">
              <Button onClick={() => setModalOpen(false)}>取消</Button>
              <Button type="primary" loading={savingSkill} onClick={() => void handleSaveSkill()}>
                保存到托管目录
              </Button>
            </div>
          )
        }
      >
        <div className="mb-stack-12">
          <div>
            <div className={styles.fieldLabel}>
              Skill 名称（目录名，支持字母 / 数字 / - / _）
            </div>
            <Input
              value={skillName}
              disabled={editingReadOnly}
              onChange={(e) => setSkillName(e.target.value)}
              placeholder="例如 deploy-helper"
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>
              SKILL.md 内容（需包含 --- YAML Frontmatter 与 name / description）
            </div>
            <Input.TextArea
              rows={14}
              value={skillContent}
              readOnly={editingReadOnly}
              onChange={(e) => setSkillContent(e.target.value)}
              className={styles.monoArea}
            />
          </div>
        </div>
      </Modal>
    </Section>
  );
}
