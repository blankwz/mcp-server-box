import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Input,
  Modal,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CompassOutlined,
  CopyOutlined,
  EditOutlined,
  FileSearchOutlined,
  RobotOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';

const { Text } = Typography;
const { TextArea } = Input;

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

export const ProjectVisionCard: React.FC<ProjectVisionCardProps> = ({ workspaceName }) => {
  const [loading, setLoading] = useState(false);
  const [data, setData] = useState<VisionResp | null>(null);
  const [expanded, setExpanded] = useState(true);

  // Interview modal ("拷问用户" 4 questions)
  const [interviewOpen, setInterviewOpen] = useState(false);
  const [purpose, setPurpose] = useState('');
  const [problem, setProblem] = useState('');
  const [finalForm, setFinalForm] = useState('');
  const [todos, setTodos] = useState('');
  const [generating, setGenerating] = useState(false);

  // Manual Markdown editor modal
  const [editOpen, setEditOpen] = useState(false);
  const [editContent, setEditContent] = useState('');
  const [saving, setSaving] = useState(false);

  const loadVision = useCallback(async () => {
    setLoading(true);
    try {
      const resp = await apiFetch<VisionResp>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision`
      );
      setData(resp);
    } catch (e: unknown) {
      message.error(`加载愿景说明失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setLoading(false);
    }
  }, [workspaceName]);

  useEffect(() => {
    // Reset interview & edit modal state when switching projects
    setInterviewOpen(false);
    setEditOpen(false);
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
      const resp = await apiFetch<{ ok: boolean; used_ai: boolean; content: string }>(
        `/api/admin/workspaces/${encodeURIComponent(workspaceName)}/vision/generate`,
        {
          method: 'POST',
          body: JSON.stringify({ mode: 'auto_from_readme' }),
        }
      );
      message.success(
        resp.used_ai
          ? 'AI 已根据 README 与任务列表生成《愿景说明》并写入项目目录'
          : '已根据 README 与任务列表提炼《愿景说明》并写入项目目录'
      );
      await loadVision();
    } catch (e: unknown) {
      message.error(`生成失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setGenerating(false);
    }
  };

  const handleSubmitInterview = async () => {
    if (!purpose.trim() && !problem.trim() && !finalForm.trim() && !todos.trim()) {
      message.warning('请至少回答一个问题，或点击「忽略，直接根据 README 分析」');
      return;
    }
    setGenerating(true);
    try {
      const resp = await apiFetch<{ ok: boolean; used_ai: boolean; content: string }>(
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
      message.success(
        resp.used_ai
          ? 'AI 已整理润色并保存《愿景说明》至 .mcp-server-box/VISION.md'
          : '已生成并保存《愿景说明》至 .mcp-server-box/VISION.md'
      );
      setInterviewOpen(false);
      await loadVision();
    } catch (e: unknown) {
      message.error(`生成失败：${e instanceof Error ? e.message : String(e)}`);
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
      message.error(`保存失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  const copyInterviewPromptForRemoteAi = () => {
    const prompt = `请针对项目文件夹「${workspaceName}」帮我完善《愿景说明》（写入 .mcp-server-box/VISION.md）：请先向我追问（1. 为什么会出现/什么目的；2. 解决了什么问题；3. 最终形态会是什么；4. 还有哪些待做的任务），直到信息完整再写入文件；如果我说忽略，请直接分析项目 README 和任务列表帮我生成。`;
    navigator.clipboard?.writeText(prompt);
    message.success('已复制 AI 拷问提示词，可直接发给 Gemini / Claude');
  };

  return (
    <>
      <Card
        size="small"
        loading={loading && !data}
        title={
          <Space size={8}>
            <CompassOutlined style={{ color: 'var(--color-primary)' }} />
            <span>项目愿景说明</span>
            <Tag style={{ margin: 0, fontSize: 11 }}>.mcp-server-box/VISION.md</Tag>
            {data?.exists ? (
              <Tag color="success" style={{ margin: 0, fontSize: 11 }}>
                已建立
              </Tag>
            ) : (
              <Tag color="warning" style={{ margin: 0, fontSize: 11 }}>
                待建立
              </Tag>
            )}
          </Space>
        }
        extra={
          data?.exists ? (
            <Space size={6} wrap>
              <Button
                size="small"
                icon={<RobotOutlined />}
                onClick={() => setInterviewOpen(true)}
              >
                AI 追问完善
              </Button>
              <Button
                size="small"
                icon={<FileSearchOutlined />}
                loading={generating}
                onClick={handleGenerateFromReadme}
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
                {expanded ? '收起' : '展开'}
              </Button>
            </Space>
          ) : (
            <Tooltip title="复制提示词发给外部 AI 拷问完善">
              <Button size="small" icon={<CopyOutlined />} onClick={copyInterviewPromptForRemoteAi}>
                复制给 AI
              </Button>
            </Tooltip>
          )
        }
      >
        {!data?.exists ? (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            <Alert
              type="info"
              showIcon
              message="当前项目尚未建立《愿景说明》"
              description="记录项目为什么会出现（目的）、解决了什么问题、最终形态是什么，以及还有哪些待做任务。文件保存在项目目录 .mcp-server-box/VISION.md，方便你和 AI 随时对齐大方向。"
            />
            <Space size={8} wrap>
              <Button
                type="primary"
                icon={<RobotOutlined />}
                onClick={() => setInterviewOpen(true)}
              >
                开始 AI 追问（4 题建立愿景）
              </Button>
              <Button
                icon={<FileSearchOutlined />}
                loading={generating}
                onClick={handleGenerateFromReadme}
              >
                忽略追问，直接根据 README 自动分析
              </Button>
            </Space>
          </Space>
        ) : expanded ? (
          <pre
            style={{
              margin: 0,
              padding: '10px 12px',
              borderRadius: 6,
              background: 'var(--bg-subtle)',
              border: '1px solid var(--border-secondary)',
              whiteSpace: 'pre-wrap',
              wordBreak: 'break-word',
              fontFamily: 'inherit',
              fontSize: 13,
              lineHeight: 1.65,
              maxHeight: 360,
              overflow: 'auto',
            }}
          >
            {data.content}
          </pre>
        ) : (
          <Text type="secondary" style={{ fontSize: 12 }}>
            已折叠《愿景说明》（点击右上角「展开」查看全文）
          </Text>
        )}
      </Card>

      {/* AI 拷问引导弹窗 */}
      <Modal
        title={`AI 愿景追问 — ${workspaceName}`}
        open={interviewOpen}
        onCancel={() => setInterviewOpen(false)}
        width={640}
        footer={
          <Space style={{ width: '100%', justifyContent: 'space-between' }}>
            <Button
              icon={<FileSearchOutlined />}
              loading={generating}
              onClick={async () => {
                setInterviewOpen(false);
                await handleGenerateFromReadme();
              }}
            >
              忽略，直接根据 README 分析
            </Button>
            <Space>
              <Button onClick={() => setInterviewOpen(false)}>取消</Button>
              <Button
                type="primary"
                icon={<RobotOutlined />}
                loading={generating}
                onClick={handleSubmitInterview}
              >
                生成并写入《愿景说明》
              </Button>
            </Space>
          </Space>
        }
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <Text type="secondary" style={{ fontSize: 12 }}>
            回答以下 4 个核心问题（可只填几句关键词，AI 会自动整理并落盘到项目目录的{' '}
            <code>.mcp-server-box/VISION.md</code>）：
          </Text>
          <div>
            <Text strong style={{ fontSize: 13 }}>
              1. 为什么会出现这个项目？（最初目的 / 动机）
            </Text>
            <TextArea
              rows={2}
              style={{ marginTop: 4 }}
              placeholder="例如：为了把家里电脑的本地文件和工具安全暴露给云端 AI 使用..."
              value={purpose}
              onChange={(e) => setPurpose(e.target.value)}
            />
          </div>
          <div>
            <Text strong style={{ fontSize: 13 }}>
              2. 它解决了什么核心痛点 / 问题？
            </Text>
            <TextArea
              rows={2}
              style={{ marginTop: 4 }}
              placeholder="例如：解决远程 AI 无法读写本地代码、无法安全执行命令与审计回滚的问题..."
              value={problem}
              onChange={(e) => setProblem(e.target.value)}
            />
          </div>
          <div>
            <Text strong style={{ fontSize: 13 }}>
              3. 你心目中它的最终形态会是什么？
            </Text>
            <TextArea
              rows={2}
              style={{ marginTop: 4 }}
              placeholder="例如：单文件开箱即用的个人 AI 基础设施工作台，集成项目任务、多渠道机器人与自动化运维..."
              value={finalForm}
              onChange={(e) => setFinalForm(e.target.value)}
            />
          </div>
          <div>
            <Text strong style={{ fontSize: 13 }}>
              4. 还有哪些待做的关键任务？（留空将自动汇总项目当前未完成任务）
            </Text>
            <TextArea
              rows={2}
              style={{ marginTop: 4 }}
              placeholder="留空自动从当前任务列表提取，或手动补充未来里程碑..."
              value={todos}
              onChange={(e) => setTodos(e.target.value)}
            />
          </div>
        </Space>
      </Modal>

      {/* 手动编辑 Markdown 弹窗 */}
      <Modal
        title={`编辑《愿景说明》— ${workspaceName}`}
        open={editOpen}
        onCancel={() => setEditOpen(false)}
        onOk={handleSaveManual}
        confirmLoading={saving}
        okText="保存"
        cancelText="取消"
        okButtonProps={{ icon: <SaveOutlined /> }}
        width={720}
      >
        <TextArea
          rows={14}
          style={{ fontFamily: 'monospace', fontSize: 13 }}
          value={editContent}
          onChange={(e) => setEditContent(e.target.value)}
        />
      </Modal>
    </>
  );
};
