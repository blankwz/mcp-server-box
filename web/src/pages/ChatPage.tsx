import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Empty,
  Input,
  Modal,
  Popover,
  Segmented,
  Select,
  Space,
  Spin,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CheckCircleOutlined,
  CloseCircleOutlined,
  CloudServerOutlined,
  EditOutlined,
  FileTextOutlined,
  FolderOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SendOutlined,
  SettingOutlined,
  ThunderboltOutlined,
  ToolOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../api';
import { PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { ProjectTaskSummary, ProjectTasksResp } from './workspaces/ProjectTasksTab';

interface MagpieModelItem {
  id: string;
  display_name?: string;
  magpie_label?: string;
}

interface CliProviderItem {
  id: string;
  bin: string;
  label: string;
  installed: boolean;
  path?: string | null;
  login_command: string;
}

interface ChatProvidersResp {
  magpie_enabled: boolean;
  magpie_ok: boolean;
  magpie_error?: string | null;
  base_url: string;
  default_model: string;
  custom_instructions: string;
  models: MagpieModelItem[];
  cli_providers: CliProviderItem[];
}

interface ExecutedToolItem {
  tool_name: string;
  arguments: string;
  preview: string;
  auto_approved?: boolean;
}

interface PendingApproval {
  tool_call_id: string;
  tool_name: string;
  arguments: string;
  risk_note: string;
}

interface ChatTurnMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  reasoning?: string;
  mode?: 'ask' | 'agent';
  model?: string;
  mentions?: { files: string[]; task_ids: string[] };
  executed_tools?: ExecutedToolItem[];
  pending_mode_upgrade?: { reason: string; original_prompt: string };
  pending_approval?: PendingApproval;
  usage?: {
    all_tokens?: number;
    hit_rate?: number | null;
    cost_usd?: number;
    duration_ms?: number;
  };
}

function fmtTokens(n?: number): string {
  if (!n || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export const ChatPage: React.FC = () => {
  const { navigate } = useNavigation();
  const [mode, setMode] = useState<'ask' | 'agent'>('ask');
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [workspace, setWorkspace] = useState<string>('');
  const [models, setModels] = useState<MagpieModelItem[]>([]);
  const [cliProviders, setCliProviders] = useState<CliProviderItem[]>([]);
  const [selectedModel, setSelectedModel] = useState<string>('');
  const [magpieOk, setMagpieOk] = useState<boolean>(true);
  const [magpieError, setMagpieError] = useState<string | null>(null);
  const [refreshingModels, setRefreshingModels] = useState(false);

  const [customInstructions, setCustomInstructions] = useState('');
  const [instModalOpen, setInstModalOpen] = useState(false);
  const [instDraft, setInstDraft] = useState('');
  const [savingInst, setSavingInst] = useState(false);

  const [sessionKey, setSessionKey] = useState<string>('');
  const [threadId, setThreadId] = useState<string>('');
  const [messages, setMessages] = useState<ChatTurnMessage[]>([]);
  const [inputText, setInputText] = useState('');
  const [sending, setSending] = useState(false);

  const [mentionFiles, setMentionFiles] = useState<string[]>([]);
  const [mentionTasks, setMentionTasks] = useState<string[]>([]);
  const [fileInput, setFileInput] = useState('');
  const [wsTasks, setWsTasks] = useState<ProjectTaskSummary[]>([]);

  const bottomRef = useRef<HTMLDivElement | null>(null);

  const loadProviders = useCallback(async () => {
    setRefreshingModels(true);
    try {
      const res = await apiFetch<ChatProvidersResp>('/api/admin/chat/providers');
      setMagpieOk(res.magpie_ok);
      setMagpieError(res.magpie_error || null);
      setCliProviders(res.cli_providers || []);
      setCustomInstructions(res.custom_instructions || '');
      // Motty rule: keep existing model list on failure, and never overwrite an explicitly selected model
      if (res.models && res.models.length > 0) {
        setModels(res.models);
      }
      setSelectedModel((prev) => {
        if (prev) return prev;
        if (res.default_model) return res.default_model;
        return res.models?.[0]?.id || '';
      });
    } catch (e: any) {
      setMagpieOk(false);
      setMagpieError(e.message);
    } finally {
      setRefreshingModels(false);
    }
  }, []);

  useEffect(() => {
    loadProviders();
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => {
        setWorkspaces(list || []);
        if (list && list.length > 0) {
          setWorkspace((prev) => prev || list[0].name);
        }
      })
      .catch(() => {});
  }, [loadProviders]);

  useEffect(() => {
    if (!workspace) {
      setWsTasks([]);
      return;
    }
    apiFetch<ProjectTasksResp>(`/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks`)
      .then((r) => setWsTasks(r.tasks || []))
      .catch(() => setWsTasks([]));
  }, [workspace]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages, sending]);

  const startNewChat = () => {
    setSessionKey('');
    setThreadId('');
    setMessages([]);
    setMentionFiles([]);
    setMentionTasks([]);
  };

  const handleSaveInstructions = async () => {
    setSavingInst(true);
    try {
      const res = await apiFetch<{ saved: boolean; custom_instructions: string }>(
        '/api/admin/chat/instructions',
        {
          method: 'PUT',
          body: JSON.stringify({ custom_instructions: instDraft }),
        }
      );
      setCustomInstructions(res.custom_instructions || '');
      setInstModalOpen(false);
      message.success('自定义指令已保存到本机');
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSavingInst(false);
    }
  };

  const sendMessage = async (overridePrompt?: string, overrideMode?: 'ask' | 'agent') => {
    const prompt = (overridePrompt ?? inputText).trim();
    if (!prompt || sending) return;
    if (!selectedModel) {
      message.warning('请先选择一个 Magpie 模型');
      return;
    }
    const activeMode = overrideMode ?? mode;
    const filesCopy = [...mentionFiles];
    const tasksCopy = [...mentionTasks];

    if (!overridePrompt) {
      setInputText('');
      setMentionFiles([]);
      setMentionTasks([]);
      setMessages((prev) => [
        ...prev,
        {
          id: `u_${Date.now()}`,
          role: 'user',
          content: prompt,
          mode: activeMode,
          mentions: { files: filesCopy, task_ids: tasksCopy },
        },
      ]);
    }

    setSending(true);
    try {
      const res = await apiFetch<any>('/api/admin/chat/send', {
        method: 'POST',
        body: JSON.stringify({
          session_key: sessionKey,
          thread_id: threadId,
          mode: activeMode,
          model: selectedModel,
          workspace,
          prompt,
          mentions: { files: filesCopy, task_ids: tasksCopy },
        }),
      });
      if (res.session_key) setSessionKey(res.session_key);
      if (res.thread_id) setThreadId(res.thread_id);
      setMessages((prev) => [
        ...prev,
        {
          id: `a_${Date.now()}`,
          role: 'assistant',
          content: res.content || '',
          reasoning: res.reasoning_content || undefined,
          mode: activeMode,
          model: res.model || selectedModel,
          executed_tools: res.executed_tools || [],
          pending_mode_upgrade: res.pending_mode_upgrade
            ? { reason: res.pending_mode_upgrade.reason, original_prompt: prompt }
            : undefined,
          pending_approval: res.pending_approval || undefined,
          usage: res.usage,
        },
      ]);
    } catch (e: any) {
      message.error(`发送失败：${e.message}`);
    } finally {
      setSending(false);
    }
  };

  const handleApproveTool = async (msgId: string, approval: PendingApproval, approved: boolean) => {
    if (!threadId || sending) return;
    setSending(true);
    setMessages((prev) =>
      prev.map((m) => (m.id === msgId ? { ...m, pending_approval: undefined } : m))
    );
    try {
      const res = await apiFetch<any>('/api/admin/chat/approve', {
        method: 'POST',
        body: JSON.stringify({
          thread_id: threadId,
          tool_call_id: approval.tool_call_id,
          tool_name: approval.tool_name,
          arguments: approval.arguments,
          approved,
          model: selectedModel,
          workspace,
        }),
      });
      setMessages((prev) => [
        ...prev,
        {
          id: `a_${Date.now()}`,
          role: 'assistant',
          content: res.content || '',
          reasoning: res.reasoning_content || undefined,
          mode: 'agent',
          model: res.model || selectedModel,
          executed_tools: [
            ...(res.approval_result
              ? [
                  {
                    tool_name: `${res.approval_result.tool_name} (${approved ? '已批准' : '已拒绝'})`,
                    arguments: approval.arguments,
                    preview: res.approval_result.preview || '',
                  },
                ]
              : []),
            ...(res.executed_tools || []),
          ],
          pending_approval: res.pending_approval || undefined,
          usage: res.usage,
        },
      ]);
    } catch (e: any) {
      message.error(`审批执行失败：${e.message}`);
    } finally {
      setSending(false);
    }
  };

  const modelOptions = models.map((m) => ({
    value: m.id,
    label: m.magpie_label ? `${m.id} (${m.magpie_label})` : m.id,
  }));
  if (selectedModel && !modelOptions.some((o) => o.value === selectedModel)) {
    modelOptions.unshift({ value: selectedModel, label: `${selectedModel} (当前选中)` });
  }

  const mentionPopover = (
    <Space direction="vertical" size={10} style={{ width: 320 }}>
      <Typography.Text strong style={{ fontSize: 12 }}>
        @提及项目文件或任务（将作为本次上下文发送）
      </Typography.Text>
      <Space.Compact style={{ width: '100%' }}>
        <Input
          size="small"
          placeholder="输入相对路径，如 src/main.rs"
          value={fileInput}
          onChange={(e) => setFileInput(e.target.value)}
          onPressEnter={() => {
            const v = fileInput.trim();
            if (v && !mentionFiles.includes(v)) {
              setMentionFiles((p) => [...p, v]);
            }
            setFileInput('');
          }}
        />
        <Button
          size="small"
          type="primary"
          onClick={() => {
            const v = fileInput.trim();
            if (v && !mentionFiles.includes(v)) {
              setMentionFiles((p) => [...p, v]);
            }
            setFileInput('');
          }}
        >
          添加文件
        </Button>
      </Space.Compact>
      {wsTasks.length > 0 && (
        <div>
          <Typography.Text type="secondary" style={{ fontSize: 11 }}>
            挂载项目任务：
          </Typography.Text>
          <div style={{ marginTop: 4, maxHeight: 160, overflowY: 'auto', display: 'flex', flexWrap: 'wrap', gap: 4 }}>
            {wsTasks.slice(0, 16).map((t) => {
              const active = mentionTasks.includes(t.id);
              return (
                <Tag
                  key={t.id}
                  color={active ? 'blue' : undefined}
                  style={{ cursor: 'pointer', margin: 0 }}
                  onClick={() =>
                    setMentionTasks((prev) =>
                      prev.includes(t.id) ? prev.filter((x) => x !== t.id) : [...prev, t.id]
                    )
                  }
                >
                  @{t.id} {t.title.slice(0, 14)}
                </Tag>
              );
            })}
          </div>
        </div>
      )}
    </Space>
  );

  return (
    <Space direction="vertical" size={14} style={{ width: '100%' }}>
      <PageHeader
        title="AI 聊天"
        description="借鉴 Motty 的 Ask / Agent 双模式与风险分级审批门，直连本机 Magpie 网关并自动统计真实 Token 与缓存命中率"
        extra={
          <Space wrap size={8}>
            <Button icon={<PlusOutlined />} onClick={startNewChat}>
              新对话
            </Button>
            <Button
              icon={<EditOutlined />}
              onClick={() => {
                setInstDraft(customInstructions);
                setInstModalOpen(true);
              }}
            >
              自定义指令
            </Button>
            <Button
              icon={<SettingOutlined />}
              onClick={() => navigate('settings', { tab: 'magpie' })}
            >
              Magpie 设置
            </Button>
          </Space>
        }
      />

      {!magpieOk && (
        <Alert
          type="warning"
          showIcon
          message="当前未能连接到本机 Magpie 网关（已保留上次模型列表）"
          description={magpieError || '请确认本机 Magpie 已启动并在「系统设置 → Magpie 网关」配置正确地址。'}
        />
      )}

      <Card size="small">
        <Space wrap size={10} style={{ width: '100%', justifyContent: 'space-between' }}>
          <Space wrap size={10}>
            <Segmented
              value={mode}
              onChange={(v) => setMode(v as 'ask' | 'agent')}
              options={[
                { label: 'Ask（只读问答）', value: 'ask' },
                { label: 'Agent（工具执行 + 审批门）', value: 'agent' },
              ]}
            />
            <Select
              placeholder="选择项目空间"
              style={{ width: 170 }}
              value={workspace || undefined}
              onChange={(v) => {
                setWorkspace(v || '');
                setMentionFiles([]);
                setMentionTasks([]);
              }}
              suffixIcon={<FolderOutlined />}
              options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
            />
            <Select
              showSearch
              placeholder="选择 Magpie 模型 / 路由组"
              style={{ width: 260 }}
              value={selectedModel || undefined}
              onChange={setSelectedModel}
              options={modelOptions}
            />
            <Tooltip title="后台刷新 Magpie 模型列表（失败保留旧列表，不覆盖当前已选模型）">
              <Button
                icon={<ReloadOutlined />}
                loading={refreshingModels}
                onClick={loadProviders}
              />
            </Tooltip>
          </Space>

          <Space size={6} wrap>
            {cliProviders.map((cli) => (
              <Tooltip
                key={cli.id}
                title={
                  cli.installed
                    ? `本机已安装 ${cli.label} (${cli.path || ''}) · 授权命令：${cli.login_command}`
                    : `未检测到 ${cli.bin}`
                }
              >
                <Tag
                  color={cli.installed ? 'green' : 'default'}
                  icon={<CloudServerOutlined />}
                  style={{ margin: 0, fontSize: 11 }}
                >
                  {cli.bin}
                </Tag>
              </Tooltip>
            ))}
          </Space>
        </Space>
      </Card>

      <Card
        styles={{
          body: {
            minHeight: 420,
            maxHeight: '56vh',
            overflowY: 'auto',
            display: 'flex',
            flexDirection: 'column',
            gap: 12,
          },
        }}
      >
        {messages.length === 0 ? (
          <Empty
            style={{ margin: 'auto' }}
            description="输入问题开始对话：Ask 模式纯问答，Agent 模式自动执行只读工具并对写文件/命令弹出审批卡片"
          />
        ) : (
          messages.map((m) => (
            <div
              key={m.id}
              style={{
                alignSelf: m.role === 'user' ? 'flex-end' : 'flex-start',
                maxWidth: '88%',
                width: m.role === 'assistant' ? '88%' : 'auto',
              }}
            >
              <Card
                size="small"
                type={m.role === 'user' ? undefined : 'inner'}
                title={
                  <Space size={6}>
                    {m.role === 'user' ? <UserOutlined /> : <RobotOutlined />}
                    <span>{m.role === 'user' ? '你' : m.model || 'AI 助手'}</span>
                    {m.mode && (
                      <Tag color={m.mode === 'agent' ? 'purple' : 'blue'} style={{ margin: 0 }}>
                        {m.mode.toUpperCase()}
                      </Tag>
                    )}
                  </Space>
                }
                extra={
                  m.usage ? (
                    <Space size={6}>
                      <Tag icon={<ThunderboltOutlined />} style={{ margin: 0, fontSize: 11 }}>
                        {fmtTokens(m.usage.all_tokens)} tok
                      </Tag>
                      {m.usage.hit_rate !== null && m.usage.hit_rate !== undefined && (
                        <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                          命中 {(m.usage.hit_rate * 100).toFixed(1)}%
                        </Tag>
                      )}
                    </Space>
                  ) : null
                }
              >
                {m.mentions && (m.mentions.files.length > 0 || m.mentions.task_ids.length > 0) && (
                  <Space size={4} wrap style={{ marginBottom: 8 }}>
                    {m.mentions.files.map((f) => (
                      <Tag key={f} icon={<FileTextOutlined />} color="geekblue">
                        @{f}
                      </Tag>
                    ))}
                    {m.mentions.task_ids.map((t) => (
                      <Tag key={t} color="purple">
                        @{t}
                      </Tag>
                    ))}
                  </Space>
                )}

                {m.executed_tools && m.executed_tools.length > 0 && (
                  <Space direction="vertical" size={4} style={{ width: '100%', marginBottom: 8 }}>
                    {m.executed_tools.map((et, idx) => (
                      <Tag key={idx} icon={<ToolOutlined />} color="cyan" style={{ whiteSpace: 'normal' }}>
                        {et.tool_name}
                        {et.auto_approved ? '（只读自动放行）' : ''}
                      </Tag>
                    ))}
                  </Space>
                )}

                {m.content && (
                  <Typography.Paragraph style={{ whiteSpace: 'pre-wrap', marginBottom: 0 }}>
                    {m.content}
                  </Typography.Paragraph>
                )}

                {m.pending_mode_upgrade && (
                  <Alert
                    style={{ marginTop: 10 }}
                    type="info"
                    showIcon
                    message="助手请求切换到 Agent 模式"
                    description={m.pending_mode_upgrade.reason}
                    action={
                      <Space>
                        <Button
                          size="small"
                          type="primary"
                          onClick={() => {
                            setMode('agent');
                            sendMessage(m.pending_mode_upgrade!.original_prompt, 'agent');
                          }}
                        >
                          批准并切换重试
                        </Button>
                      </Space>
                    }
                  />
                )}

                {m.pending_approval && (
                  <Alert
                    style={{ marginTop: 10 }}
                    type="warning"
                    showIcon
                    icon={<SafetyCertificateOutlined />}
                    message={`审批门：助手请求执行 ${m.pending_approval.tool_name}`}
                    description={
                      <Space direction="vertical" size={6} style={{ width: '100%' }}>
                        <div>{m.pending_approval.risk_note}</div>
                        <pre
                          style={{
                            margin: 0,
                            padding: 8,
                            borderRadius: 6,
                            fontSize: 11,
                            maxHeight: 160,
                            overflow: 'auto',
                            background: 'rgba(0,0,0,0.06)',
                          }}
                        >
                          {m.pending_approval.arguments}
                        </pre>
                        <Space>
                          <Button
                            size="small"
                            type="primary"
                            icon={<CheckCircleOutlined />}
                            onClick={() => handleApproveTool(m.id, m.pending_approval!, true)}
                          >
                            批准执行
                          </Button>
                          <Button
                            size="small"
                            danger
                            icon={<CloseCircleOutlined />}
                            onClick={() => handleApproveTool(m.id, m.pending_approval!, false)}
                          >
                            拒绝
                          </Button>
                        </Space>
                      </Space>
                    }
                  />
                )}
              </Card>
            </div>
          ))
        )}
        {sending && (
          <Space>
            <Spin size="small" />
            <Typography.Text type="secondary">模型思考 / 工具执行中...</Typography.Text>
          </Space>
        )}
        <div ref={bottomRef} />
      </Card>

      <Card size="small">
        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          {(mentionFiles.length > 0 || mentionTasks.length > 0) && (
            <Space size={4} wrap>
              {mentionFiles.map((f) => (
                <Tag
                  key={f}
                  closable
                  color="geekblue"
                  onClose={() => setMentionFiles((p) => p.filter((x) => x !== f))}
                >
                  @{f}
                </Tag>
              ))}
              {mentionTasks.map((t) => (
                <Tag
                  key={t}
                  closable
                  color="purple"
                  onClose={() => setMentionTasks((p) => p.filter((x) => x !== t))}
                >
                  @{t}
                </Tag>
              ))}
            </Space>
          )}
          <Space.Compact style={{ width: '100%' }}>
            <Popover content={mentionPopover} trigger="click" placement="topLeft">
              <Button icon={<FileTextOutlined />}>@提及</Button>
            </Popover>
            <Input.TextArea
              autoSize={{ minRows: 1, maxRows: 5 }}
              placeholder="输入消息（Enter 发送，Shift+Enter 换行；可点击左侧 @提及 挂载文件或任务）"
              value={inputText}
              onChange={(e) => setInputText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  sendMessage();
                }
              }}
            />
            <Button
              type="primary"
              icon={<SendOutlined />}
              loading={sending}
              onClick={() => sendMessage()}
            >
              发送
            </Button>
          </Space.Compact>
        </Space>
      </Card>

      <Modal
        title="本机自定义指令（Custom Instructions）"
        open={instModalOpen}
        onCancel={() => setInstModalOpen(false)}
        onOk={handleSaveInstructions}
        confirmLoading={savingInst}
        okText="保存"
        cancelText="取消"
      >
        <Space direction="vertical" size={10} style={{ width: '100%' }}>
          <Alert
            type="info"
            showIcon
            message="指令仅保存在本机并附带在 Ask / Agent 系统提示词中，不会改变工具权限或审批门规则，请勿填写密钥或密码。"
          />
          <Input.TextArea
            rows={4}
            maxLength={512}
            showCount
            placeholder="例如：优先用中文简洁回答，先给结论再列要点；修改代码前先说明影响范围。"
            value={instDraft}
            onChange={(e) => setInstDraft(e.target.value)}
          />
        </Space>
      </Modal>
    </Space>
  );
};
