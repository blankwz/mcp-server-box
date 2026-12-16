import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Card,
  Col,
  Empty,
  Input,
  Modal,
  Pagination,
  Popconfirm,
  Row,
  Segmented,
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

interface HostSkillItem {
  name: string;
  description: string;
  path: string;
  source_dir: string;
  workspace?: string | null;
  files: string[];
  enabled: boolean;
  managed: boolean;
}

interface SkillsOverviewResp {
  enabled: boolean;
  paths: string[];
  disabled_skills: string[];
  managed_dir: string;
  skills: HostSkillItem[];
}

type FilterTab = 'all' | 'project' | 'managed' | 'enabled' | 'disabled';

const PAGE_SIZE = 8;

const DEFAULT_SKILL_TEMPLATE = `---
name: my-workflow
description: 描述何时应自动触发此技能，例如排查本机服务、发版或项目规范。
---

# 使用说明

1. 明确列出 AI 需要遵循的步骤与检查清单。
2. 说明应优先调用哪些 HomeMcpBox 工具。
`;

function formatSourceBadge(sourceDir: string): string {
  const normalized = sourceDir.replace(/\\/g, '/').replace(/\/+$/, '');
  const parts = normalized.split('/').filter(Boolean);
  if (parts.length >= 2) {
    return `…/${parts.slice(-2).join('/')}`;
  }
  return sourceDir;
}

export const SkillsSection: React.FC = () => {
  const [data, setData] = useState<SkillsOverviewResp | null>(null);
  const [loading, setLoading] = useState(false);
  const [savingCfg, setSavingCfg] = useState(false);

  const [showSettings, setShowSettings] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [filterTab, setFilterTab] = useState<FilterTab>('all');
  const [page, setPage] = useState(1);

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

  useEffect(() => {
    setPage(1);
  }, [searchQuery, filterTab]);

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

  const counts = useMemo(() => {
    const skills = data?.skills ?? [];
    return {
      total: skills.length,
      project: skills.filter((s) => Boolean(s.workspace)).length,
      managed: skills.filter((s) => s.managed).length,
      enabled: skills.filter((s) => s.enabled).length,
      disabled: skills.filter((s) => !s.enabled).length,
    };
  }, [data]);

  const filteredSkills = useMemo(() => {
    const skills = data?.skills ?? [];
    const q = searchQuery.trim().toLowerCase();
    return skills.filter((item) => {
      if (filterTab === 'project' && !item.workspace) return false;
      if (filterTab === 'managed' && !item.managed) return false;
      if (filterTab === 'enabled' && !item.enabled) return false;
      if (filterTab === 'disabled' && item.enabled) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        (item.description || '').toLowerCase().includes(q) ||
        (item.workspace || '').toLowerCase().includes(q) ||
        item.source_dir.toLowerCase().includes(q)
      );
    });
  }, [data, searchQuery, filterTab]);

  const pagedSkills = useMemo(() => {
    const start = (page - 1) * PAGE_SIZE;
    return filteredSkills.slice(start, start + PAGE_SIZE);
  }, [filteredSkills, page]);

  return (
    <Card
      title={
        <Space size={8} wrap>
          <BookOutlined />
          <span>本机与项目 Skills 自动发现与注入</span>
          {data && (
            <Tag color={data.enabled ? 'geekblue' : 'default'} style={{ margin: 0 }}>
              {data.enabled ? `已启用 ${counts.enabled} / ${counts.total}` : '全局已关闭'}
            </Tag>
          )}
          {counts.project > 0 && (
            <Tag color="purple" style={{ margin: 0 }}>
              含 {counts.project} 个项目级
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
      <Space direction="vertical" size={16} style={{ width: '100%' }}>
        {showSettings && data && (
          <div
            style={{
              padding: '14px 16px',
              borderRadius: 10,
              border: '1px solid var(--border-subtle)',
              background: 'var(--bg-subtle)',
            }}
          >
            <Space direction="vertical" size={10} style={{ width: '100%' }}>
              <Typography.Text type="secondary" style={{ fontSize: 12, lineHeight: 1.6 }}>
                启用的 <code>SKILL.md</code> 会自动注入到 MCP 握手指令、<code>skill_read</code> 工具描述与 MCP Prompts。系统会自动优先扫描已授权工作区下的{' '}
                <code>.mcp-server-box/skills</code>、<code>.claude/skills</code>、<code>.agents/skills</code>，再扫描下方全局目录。
              </Typography.Text>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 6 }}>
                  全局扫描目录（按优先级去重，首项为托管新建目录：<code>{data.managed_dir}</code>）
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

        {data && data.skills.length > 0 && (
          <div
            style={{
              display: 'flex',
              flexWrap: 'wrap',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 12,
            }}
          >
            <Input
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索 Skill 名称、描述或项目..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              style={{ maxWidth: 320, flex: '1 1 220px' }}
            />
            <Segmented
              size="small"
              value={filterTab}
              onChange={(val) => setFilterTab(val as FilterTab)}
              options={[
                { label: `全部 (${counts.total})`, value: 'all' },
                { label: `项目级 (${counts.project})`, value: 'project' },
                { label: `托管 (${counts.managed})`, value: 'managed' },
                { label: `已启用 (${counts.enabled})`, value: 'enabled' },
                { label: `已禁用 (${counts.disabled})`, value: 'disabled' },
              ]}
            />
          </div>
        )}

        {!data || data.skills.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂未在工作区或全局目录中发现 SKILL.md，点击右上角「新建 Skill」或将技能放入 ~/.mcp-server-box/skills/<name>/SKILL.md"
          />
        ) : filteredSkills.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="没有匹配的 Skill，试试调整搜索词或筛选条件"
          />
        ) : (
          <>
            <Row gutter={[14, 14]}>
              {pagedSkills.map((item) => (
                <Col key={`${item.workspace ?? 'global'}:${item.name}`} xs={24} md={12}>
                  <div
                    style={{
                      height: '100%',
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'space-between',
                      gap: 12,
                      padding: '14px 16px',
                      borderRadius: 10,
                      border: '1px solid var(--border-subtle)',
                      background: 'var(--bg-subtle)',
                      opacity: item.enabled && data.enabled ? 1 : 0.65,
                      transition: 'opacity 0.15s ease',
                    }}
                  >
                    <div>
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 10,
                        }}
                      >
                        <Typography.Text
                          strong
                          ellipsis={{ tooltip: item.name }}
                          style={{ fontSize: 14, minWidth: 0, flex: 1 }}
                        >
                          {item.name}
                        </Typography.Text>
                        <Switch
                          size="small"
                          checked={item.enabled}
                          disabled={!data.enabled || savingCfg}
                          onChange={(checked) => toggleSingleSkill(item, checked)}
                        />
                      </div>

                      <div
                        style={{
                          display: 'flex',
                          flexWrap: 'wrap',
                          gap: 6,
                          marginTop: 8,
                        }}
                      >
                        {item.workspace ? (
                          <Tooltip title={`项目目录：${item.source_dir}`}>
                            <Tag
                              color="purple"
                              icon={<FolderOutlined />}
                              style={{ margin: 0, fontSize: 11 }}
                            >
                              项目: {item.workspace}
                            </Tag>
                          </Tooltip>
                        ) : item.managed ? (
                          <Tag color="blue" style={{ margin: 0, fontSize: 11 }}>
                            托管目录
                          </Tag>
                        ) : (
                          <Tooltip title={item.source_dir}>
                            <Tag style={{ margin: 0, fontSize: 11 }}>
                              {formatSourceBadge(item.source_dir)}
                            </Tag>
                          </Tooltip>
                        )}
                        {item.files.length > 1 && (
                          <Tooltip title={item.files.slice(0, 12).join(', ') + (item.files.length > 12 ? ' …' : '')}>
                            <Tag style={{ margin: 0, fontSize: 11 }}>{item.files.length} 个文件</Tag>
                          </Tooltip>
                        )}
                      </div>

                      <Typography.Paragraph
                        type="secondary"
                        ellipsis={{ rows: 2, tooltip: item.description || undefined }}
                        style={{
                          marginTop: 10,
                          marginBottom: 0,
                          fontSize: 12.5,
                          lineHeight: 1.55,
                          minHeight: 38,
                        }}
                      >
                        {item.description || '（未在 YAML Frontmatter 中填写 description）'}
                      </Typography.Paragraph>
                    </div>

                    <div
                      style={{
                        paddingTop: 10,
                        borderTop: '1px solid var(--border-subtle)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 8,
                      }}
                    >
                      <Typography.Text
                        type="secondary"
                        style={{ fontSize: 11 }}
                      >
                        {item.enabled ? '已注入 AI 索引' : '已暂停注入'}
                      </Typography.Text>

                      <Space size={4}>
                        <Button
                          size="small"
                          type="text"
                          icon={item.managed ? <EditOutlined /> : <EyeOutlined />}
                          onClick={() => openEditModal(item)}
                        >
                          {item.managed ? '编辑' : '查看'}
                        </Button>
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
                      </Space>
                    </div>
                  </div>
                </Col>
              ))}
            </Row>

            <div style={{ display: 'flex', justifyContent: 'flex-end', paddingTop: 4 }}>
              <Pagination
                size="small"
                current={page}
                pageSize={PAGE_SIZE}
                total={filteredSkills.length}
                onChange={setPage}
                showSizeChanger={false}
                hideOnSinglePage
                showTotal={(total, range) => `第 ${range[0]}-${range[1]} 项，共 ${total} 个`}
              />
            </div>
          </>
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
