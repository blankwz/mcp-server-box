import { useCallback, useEffect, useState } from 'react';
import { Button, Input, Modal, message } from 'antd';
import {
  CompassOutlined,
  CopyOutlined,
  EditOutlined,
  FileSearchOutlined,
  RobotOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { MagpieRequiredBanner } from '../../components/MagpieRequiredBanner';
import { Banner, Section, StatusChip } from '../../components/ui';
import styles from './workspaces.module.css';

interface VisionResp {
  workspace: string;
  exists: boolean;
  rel_path: string;
  content: string;
  has_readme: boolean;
  magpie_enabled: boolean;
}

export interface ProjectVisionCardProps {
  workspaceName: string;
}

export function ProjectVisionCard({ workspaceName }: ProjectVisionCardProps) {
  const [data, setData] = useState<VisionResp | null>(null);
  const [expanded, setExpanded] = useState(false);

  const [interviewOpen, setInterviewOpen] = useState(false);
  const [purpose, setPurpose] = useState('');
  const [problem, setProblem] = useState('');
  const [finalForm, setFinalForm] = useState('');
  const [todos, setTodos] = useState('');
  const [generating, setGenerating] = useState(false);

  const [editOpen, setEditOpen] = useState(false);
  const [editContent, setEditContent] = useState('');
  const [saving, setSaving] = useState(false);

  const loadVision = useCallback(async () => {
    try {
      const resp = await apiFetch<VisionResp>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision`
      );
      setData(resp);
    } catch {
      // ignore if vision not initialized
    }
  }, [workspaceName]);

  useEffect(() => {
    setInterviewOpen(false);
    setEditOpen(false);
    setExpanded(false);
    setPurpose('');
    setProblem('');
    setFinalForm('');
    setTodos('');
    setEditContent('');
    void loadVision();
  }, [loadVision]);

  const handleGenerateFromReadme = async () => {
    setGenerating(true);
    try {
      const resp = await apiFetch<{ used_ai: boolean }>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision/generate`,
        {
          method: 'POST',
          body: JSON.stringify({ mode: 'auto_from_readme' }),
        }
      );
      message.success(
        resp.used_ai ? 'AI 已根据 README 生成《愿景说明》' : '已根据 README 提炼《愿景说明》'
      );
      await loadVision();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '生成失败');
    } finally {
      setGenerating(false);
    }
  };

  const handleSubmitInterview = async () => {
    if (!purpose.trim() && !problem.trim() && !finalForm.trim() && !todos.trim()) {
      message.warning('请至少填写一项，或选择根据 README 自动分析');
      return;
    }
    setGenerating(true);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision/generate`,
        {
          method: 'POST',
          body: JSON.stringify({
            mode: 'interview',
            purpose,
            problem,
            final_form: finalForm,
            todos,
          }),
        }
      );
      message.success('已保存《愿景说明》至 .mcp-server-box/VISION.md');
      setInterviewOpen(false);
      await loadVision();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '生成失败');
    } finally {
      setGenerating(false);
    }
  };

  const handleSaveManual = async () => {
    setSaving(true);
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision`, {
        method: 'PUT',
        body: JSON.stringify({ content: editContent }),
      });
      message.success('已保存《愿景说明》');
      setEditOpen(false);
      await loadVision();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  const copyPromptForAi = () => {
    const prompt = `请针对项目文件夹「${workspaceName}」帮我完善《愿景说明》（写入 .mcp-server-box/VISION.md）：先追问目的、解决的痛点、最终形态和关键待办，确认后再落盘。`;
    void navigator.clipboard?.writeText(prompt);
    message.success('已复制愿景追问提示词');
  };

  return (
    <>
      <Section
        title={
          <span className="mb-row">
            <CompassOutlined className="mb-accent" />
            <span>项目愿景 (.mcp-server-box/VISION.md)</span>
            <StatusChip tone={data?.exists ? 'success' : 'neutral'}>
              {data?.exists ? '已建立' : '未建立'}
            </StatusChip>
          </span>
        }
        actions={
          data?.exists ? (
            <>
              <Button size="small" icon={<RobotOutlined />} onClick={() => setInterviewOpen(true)}>
                AI 完善
              </Button>
              <Button
                size="small"
                icon={<FileSearchOutlined />}
                loading={generating}
                onClick={() => void handleGenerateFromReadme()}
              >
                从 README 更新
              </Button>
              <Button
                size="small"
                icon={<EditOutlined />}
                onClick={() => {
                  setEditContent(data.content || '');
                  setEditOpen(true);
                }}
              >
                编辑
              </Button>
              <Button size="small" type="text" onClick={() => setExpanded((v) => !v)}>
                {expanded ? '收起' : '展开全文'}
              </Button>
            </>
          ) : (
            <Button size="small" icon={<CopyOutlined />} onClick={copyPromptForAi}>
              复制提示词给 AI
            </Button>
          )
        }
      >
        {data && !data.magpie_enabled && (
          <div className="mb-mb-8">
            <MagpieRequiredBanner
              compact
              featureName="AI 愿景提炼"
              onEnabled={loadVision}
            />
          </div>
        )}
        {!data?.exists ? (
          <div className="mb-stack-8">
            <Banner tone="info">
              记录项目的初衷、核心问题与最终形态，保存在项目目录中方便 AI 对齐方向。
            </Banner>
            <div className="mb-row-wrap">
              <Button icon={<RobotOutlined />} onClick={() => setInterviewOpen(true)}>
                4 题问答建立愿景
              </Button>
              <Button
                icon={<FileSearchOutlined />}
                loading={generating}
                onClick={() => void handleGenerateFromReadme()}
              >
                根据 README 自动提炼
              </Button>
            </div>
          </div>
        ) : expanded ? (
          <pre className={styles.visionPre}>{data.content}</pre>
        ) : (
          <div className="mb-subtle-box mb-text-xs mb-muted">
            {data.content.slice(0, 180)}
            {data.content.length > 180 ? '…' : ''}
          </div>
        )}
      </Section>

      <Modal
        title={`AI 愿景问答 — ${workspaceName}`}
        open={interviewOpen}
        onCancel={() => setInterviewOpen(false)}
        width={640}
        footer={
          <div className="mb-row-between">
            <Button
              icon={<FileSearchOutlined />}
              loading={generating}
              onClick={async () => {
                setInterviewOpen(false);
                await handleGenerateFromReadme();
              }}
            >
              直接根据 README 分析
            </Button>
            <div className="mb-row">
              <Button onClick={() => setInterviewOpen(false)}>取消</Button>
              <Button
                type="primary"
                icon={<RobotOutlined />}
                loading={generating}
                onClick={() => void handleSubmitInterview()}
              >
                生成并保存
              </Button>
            </div>
          </div>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-fw-500">1. 为什么创建这个项目？</span>
            <Input.TextArea rows={2} value={purpose} onChange={(e) => setPurpose(e.target.value)} />
          </div>
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-fw-500">2. 它解决了什么核心问题？</span>
            <Input.TextArea rows={2} value={problem} onChange={(e) => setProblem(e.target.value)} />
          </div>
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-fw-500">3. 期望的最终形态是什么？</span>
            <Input.TextArea rows={2} value={finalForm} onChange={(e) => setFinalForm(e.target.value)} />
          </div>
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-fw-500">4. 还有哪些关键待办？（可留空自动汇总）</span>
            <Input.TextArea rows={2} value={todos} onChange={(e) => setTodos(e.target.value)} />
          </div>
        </div>
      </Modal>

      <Modal
        title={`编辑《愿景说明》— ${workspaceName}`}
        open={editOpen}
        onCancel={() => setEditOpen(false)}
        onOk={() => void handleSaveManual()}
        confirmLoading={saving}
        okText="保存"
        cancelText="取消"
        okButtonProps={{ icon: <SaveOutlined /> }}
        width={720}
      >
        <Input.TextArea
          rows={14}
          className={styles.monoTextarea}
          value={editContent}
          onChange={(e) => setEditContent(e.target.value)}
        />
      </Modal>
    </>
  );
}
