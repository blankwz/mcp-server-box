import { useState } from 'react';
import { Button, Input, Modal, Popconfirm, Switch, message } from 'antd';
import {
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FileTextOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import { Banner, EmptyState, ListSkeleton, Section } from '../../components/ui';
import type { HostSkillItem, SkillsOverviewResp } from '../tools/SkillsSection';
import styles from './workspaces.module.css';

function relativeSkillSource(sourceDir: string, folderPath: string): string {
  const s = sourceDir.replace(/\\/g, '/').replace(/\/+$/, '');
  const f = folderPath.replace(/\\/g, '/').replace(/\/+$/, '');
  if (s.toLowerCase().startsWith(`${f.toLowerCase()}/`)) {
    return s.slice(f.length + 1);
  }
  const parts = s.split('/').filter(Boolean);
  return parts.length >= 2 ? parts.slice(-2).join('/') : sourceDir;
}

export interface ProjectSettingsTabProps {
  folder: WorkspaceItem;
  skillsData: SkillsOverviewResp | null;
  skillsLoading: boolean;
  projectSkills: HostSkillItem[];
  onReloadSkills: () => void;
  onSkillsUpdated: (next: SkillsOverviewResp) => void;
  onTogglePerm: (ws: WorkspaceItem, checked: boolean) => void;
  onEditFolder: (ws: WorkspaceItem) => void;
  onOpenIgnore: (wsName: string) => void;
  onDeleteFolder: (wsName: string) => void;
}

export function ProjectSettingsTab({
  folder,
  skillsData,
  skillsLoading,
  projectSkills,
  onReloadSkills,
  onSkillsUpdated,
  onTogglePerm,
  onEditFolder,
  onOpenIgnore,
  onDeleteFolder,
}: ProjectSettingsTabProps) {
  const [savingSkillCfg, setSavingSkillCfg] = useState(false);
  const [previewSkill, setPreviewSkill] = useState<{ name: string; content: string } | null>(null);
  const isRw = folder.permission === 'RW';

  const handleToggleProjectSkill = async (item: HostSkillItem, nextEnabled: boolean) => {
    if (!skillsData) return;
    setSavingSkillCfg(true);
    try {
      const key = item.name.toLowerCase();
      const set = new Set((skillsData.disabled_skills || []).map((s) => s.toLowerCase()));
      if (nextEnabled) set.delete(key);
      else set.add(key);
      const resp = await apiFetch<SkillsOverviewResp>('/api/admin/skills/config', {
        method: 'PUT',
        body: JSON.stringify({ disabled_skills: Array.from(set) }),
      });
      onSkillsUpdated(resp);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新 Skill 失败');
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取 SKILL.md 失败');
    }
  };

  return (
    <div className="mb-stack-24">
      <Section
        title="访问与保护设置"
        description="控制此文件夹的写入权限以及对 AI 隐藏的敏感文件。"
      >
        <div className="mb-subtle-box mb-stack-12">
          <div className="mb-row-between">
            <div className="mb-stack-4">
              <span className="mb-text-sm mb-fw-500">允许 AI 修改此文件夹</span>
              <span className="mb-text-xs mb-muted">
                关闭后该目录强制为只读；开启后每次文件写入均可一键撤销。
              </span>
            </div>
            <Switch checked={isRw} onChange={(checked) => onTogglePerm(folder, checked)} />
          </div>

          <div className="mb-row-wrap">
            <Button icon={<FileTextOutlined />} onClick={() => onOpenIgnore(folder.name)}>
              对 AI 隐藏的文件 (.mcpignore)
            </Button>
            <Button icon={<EditOutlined />} onClick={() => onEditFolder(folder)}>
              编辑名称、别名与说明
            </Button>
            <Popconfirm
              title={`移除项目文件夹「${folder.name}」？`}
              description="移除后 AI 将无法访问此目录（不会删除本机任何文件）。"
              okText="移除，AI 将无法访问"
              cancelText="取消"
              okButtonProps={{ danger: true }}
              onConfirm={() => onDeleteFolder(folder.name)}
            >
              <Button danger icon={<DeleteOutlined />}>
                移除文件夹
              </Button>
            </Popconfirm>
          </div>
        </div>
      </Section>

      <Section
        title="项目专属 Skills"
        description="自动扫描本项目下的 .mcp-server-box/skills、.claude/skills、.agents/skills。"
        actions={
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={skillsLoading}
            onClick={onReloadSkills}
          >
            重新扫描
          </Button>
        }
      >
        {skillsData && !skillsData.enabled && (
          <Banner tone="warning">
            全局 Skills 注入当前已关闭，请前往「权限方案」开启后再使用。
          </Banner>
        )}
        {skillsLoading && !skillsData ? (
          <ListSkeleton rows={2} />
        ) : projectSkills.length === 0 ? (
          <div className="mb-surface">
            <EmptyState
              title="当前项目暂无专属 Skill"
              description="可将 SKILL.md 放入 .claude/skills/<name>/SKILL.md 或 .mcp-server-box/skills/<name>/SKILL.md。"
            />
          </div>
        ) : (
          <div className={styles.skillsGrid}>
            {projectSkills.map((item) => {
              const enabled = item.enabled && (skillsData?.enabled ?? true);
              return (
                <div
                  key={item.name}
                  className={
                    enabled ? styles.skillCard : `${styles.skillCard} ${styles.skillCardDisabled}`
                  }
                >
                  <div className="mb-row-between">
                    <span className="mb-text-sm mb-fw-600">{item.name}</span>
                    <Switch
                      size="small"
                      checked={item.enabled}
                      disabled={!(skillsData?.enabled ?? true) || savingSkillCfg}
                      onChange={(checked) => void handleToggleProjectSkill(item, checked)}
                    />
                  </div>
                  <span className="mb-mono mb-text-xs mb-tertiary">
                    {relativeSkillSource(item.source_dir, folder.path)}
                  </span>
                  {item.description && (
                    <span className="mb-text-xs mb-muted">{item.description}</span>
                  )}
                  <div className="mb-row-between">
                    <span className="mb-text-xs mb-tertiary">
                      {item.files.length > 1 ? `${item.files.length} 个文件` : 'SKILL.md'}
                    </span>
                    <Button
                      size="small"
                      type="link"
                      icon={<EyeOutlined />}
                      onClick={() => void handlePreviewSkill(item)}
                    >
                      查看内容
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Section>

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
          className={styles.monoTextarea}
          value={previewSkill?.content ?? ''}
        />
      </Modal>
    </div>
  );
}
