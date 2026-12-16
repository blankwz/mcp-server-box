import React, { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Card,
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
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';

interface HostSkillItem {
  name: string;
  description: string;
  path: string;
  source_dir: string;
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

const DEFAULT_SKILL_TEMPLATE = `---
name: my-workflow
description: 描述何时应自动触发此技能，例如排查本机服务、发版或项目规范。
---

# 使用说明

1. 明确列出 AI 需要遵循的步骤与检查清单。
2. 说明应优先调用哪些 HomeMcpBox 工具。
`;

export const SkillsSection: React.FC = () => {
  const [data, setData] = useState<SkillsOverviewResp | null>(null);
  const [loading, setLoading] = useState(false);
  const [savingCfg, setSavingCfg] = useState(false);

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

  const enabledCount = data?.skills.filter((s) => s.enabled).length ?? 0;

  return (
    <Card
      size="small"
      title={
        <Space size={8}>
          <BookOutlined />
          <span>本机 Skills 自动发现与注入（MCP Tools & Prompts）</span>
          {data && (
            <Tag color={data.enabled ? 'geekblue' : 'default'}>
              {data.enabled ? `已启用 ${enabledCount}/${data.skills.length}` : '全局已关闭'}
            </Tag>
          )}
        </Space>
      }
      extra={
        <Space size={8}>
          <Switch
            size="small"
            checked={data?.enabled ?? true}
            loading={savingCfg}
            onChange={(checked) => updateConfig({ enabled: checked })}
            checkedChildren="启用"
            unCheckedChildren="关闭"
          />
          <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={loadSkills}>
            重新扫描
          </Button>
          <Button size="small" type="primary" icon={<PlusOutlined />} onClick={openCreateModal}>
            新建 Skill
          </Button>
        </Space>
      }
    >
      <Space direction="vertical" size={12} style={{ width: '100%' }}>
        <Typography.Text type="secondary" style={{ fontSize: 12 }}>
          启用的本机 <code>SKILL.md</code> 会自动注入到 MCP 握手指令、<code>skill_read</code> 工具描述以及 MCP Prompts 中；当用户任务匹配时，AI 可自动调用 <code>skill_read</code> 读取完整指令与附带脚本/文档。
        </Typography.Text>

        {data && (
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              扫描目录（按优先级去重，首项为托管新建目录：<code>{data.managed_dir}</code>）
            </div>
            <Select
              mode="tags"
              size="small"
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
        )}

        {!data || data.skills.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂未在扫描目录中发现 SKILL.md，点击右上角「新建 Skill」或将已有技能放入 ~/.mcp-server-box/skills/<name>/SKILL.md"
          />
        ) : (
          <Space direction="vertical" size={8} style={{ width: '100%' }}>
            {data.skills.map((item) => (
              <div
                key={item.name}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid var(--border-subtle)',
                  background: 'var(--bg-subtle)',
                }}
              >
                <div style={{ minWidth: 0, flex: 1 }}>
                  <Space size={6} wrap>
                    <Typography.Text strong>{item.name}</Typography.Text>
                    <Tag color={item.managed ? 'blue' : 'default'} style={{ fontSize: 11 }}>
                      {item.managed ? '托管目录' : item.source_dir}
                    </Tag>
                    {item.files.length > 1 && (
                      <Tooltip title={item.files.join(', ')}>
                        <Tag style={{ fontSize: 11 }}>{item.files.length} 个文件</Tag>
                      </Tooltip>
                    )}
                  </Space>
                  {item.description && (
                    <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                      {item.description}
                    </div>
                  )}
                </div>

                <Space size={8}>
                  <Button size="small" icon={<EditOutlined />} onClick={() => openEditModal(item)}>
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
                      <Button size="small" danger icon={<DeleteOutlined />} />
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
          </Space>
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
