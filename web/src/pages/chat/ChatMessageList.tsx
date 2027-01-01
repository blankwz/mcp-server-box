import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Bubble, Prompts, ThoughtChain, Welcome } from '@ant-design/x';
import type { ThoughtChainItem } from '@ant-design/x';
import {
  Alert,
  Avatar,
  Button,
  Input,
  Popconfirm,
  Space,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  ArrowDownOutlined,
  BulbOutlined,
  CheckCircleOutlined,
  CloseCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownOutlined,
  EditOutlined,
  FileTextOutlined,
  LoadingOutlined,
  RedoOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  ThunderboltOutlined,
  ToolOutlined,
  UpOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { CodeBlock } from '../../components/ui';
import { ChatMarkdown } from './ChatMarkdown';
import {
  fmtTokens,
  QUICK_PROMPTS,
  type ChatTurnMessage,
  type PendingApproval,
} from './chatTypes';
import styles from './chatWorkspace.module.css';

export interface ChatMessageListItem {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  reasoning?: string | null;
  mode?: 'ask' | 'agent';
  model?: string;
  createdAt?: string;
  streaming?: boolean;
  mentions?: { files: string[]; task_ids: string[] };
  executed_tools?: ChatTurnMessage['executed_tools'];
  pending_mode_upgrade?: ChatTurnMessage['pending_mode_upgrade'];
  pending_approval?: PendingApproval;
  usage?: ChatTurnMessage['usage'];
  finishReason?: string;
  latencyMs?: number;
  targetLabel?: string;
}

export interface ChatMessageListProps {
  messages: ChatMessageListItem[];
  sending: boolean;
  streamingToolName: string | null;
  mode: 'ask' | 'agent';
  supportsEditAndRegenerate?: boolean;
  supportsQuickPrompts?: boolean;
  emptyStateNode?: ReactNode;
  onQuickPrompt: (prompt: string, targetMode: 'ask' | 'agent') => void;
  onResendUser: (prompt: string, targetMode: 'ask' | 'agent') => void;
  onEditAndResend: (msgId: string, newContent: string) => void;
  onRegenerateAssistant: (assistantMsgId: string) => void;
  onDeleteMessage: (msgId: string) => void;
  onApproveTool: (msgId: string, approval: PendingApproval, approved: boolean) => void;
  onApproveModeUpgrade: (originalPrompt: string) => void;
}

function ThoughtChainBox({
  items,
  isActiveStreaming,
  reasoningChars,
  toolCount,
  streamingToolName,
}: {
  items: ThoughtChainItem[];
  isActiveStreaming: boolean;
  reasoningChars: number;
  toolCount: number;
  streamingToolName: string | null;
}) {
  const [open, setOpen] = useState(false);
  const [expandedKeys, setExpandedKeys] = useState<string[]>([]);

  const summaryParts: string[] = [];
  if (reasoningChars > 0) summaryParts.push(`思考 ${reasoningChars} 字`);
  if (toolCount > 0) summaryParts.push(`工具 ${toolCount} 次`);
  if (isActiveStreaming && streamingToolName) {
    summaryParts.push(`执行 ${streamingToolName}...`);
  } else if (isActiveStreaming && summaryParts.length === 0) {
    summaryParts.push('思考中...');
  }

  return (
    <div className={styles.thoughtCompactWrap}>
      <button
        type="button"
        className={styles.thoughtSummaryBtn}
        onClick={() => setOpen((v) => !v)}
      >
        <Space size={6}>
          {isActiveStreaming ? <LoadingOutlined className="mb-accent" /> : <BulbOutlined className="mb-muted" />}
          <span>{summaryParts.join(' · ') || '过程详情'}</span>
        </Space>
        <span className={styles.thoughtToggleHint}>
          {open ? (
            <>
              收起 <UpOutlined />
            </>
          ) : (
            <>
              展开 <DownOutlined />
            </>
          )}
        </span>
      </button>
      {open && (
        <div className={styles.thoughtBox}>
          <ThoughtChain
            size="small"
            collapsible={{
              expandedKeys,
              onExpand: (keys) => setExpandedKeys(Array.isArray(keys) ? keys : []),
            }}
            items={items}
          />
        </div>
      )}
    </div>
  );
}

function CollapsibleAssistantBody({
  content,
  isActiveStreaming,
}: {
  content: string;
  isActiveStreaming: boolean;
}) {
  const lineCount = content ? content.split('\n').length : 0;
  const isLong = content.length > 520 || lineCount > 12;
  const [expanded, setExpanded] = useState(false);

  const shouldCollapse = !isActiveStreaming && isLong && !expanded;

  return (
    <div className={styles.assistantBodyWrap}>
      <div
        className={
          shouldCollapse
            ? `${styles.assistantBodyContent} ${styles.assistantBodyCollapsed}`
            : styles.assistantBodyContent
        }
      >
        <ChatMarkdown content={content} />
        {shouldCollapse && <div className={styles.assistantFadeMask} />}
      </div>
      {!isActiveStreaming && isLong && (
        <div className={styles.collapseToggleRow}>
          <Button
            size="small"
            type="link"
            icon={expanded ? <UpOutlined /> : <DownOutlined />}
            onClick={() => setExpanded((v) => !v)}
          >
            {expanded ? '收起回复' : `展开全文（约 ${content.length} 字）`}
          </Button>
        </div>
      )}
    </div>
  );
}

export function ChatMessageList({
  messages,
  sending,
  streamingToolName,
  mode,
  supportsEditAndRegenerate = true,
  supportsQuickPrompts = true,
  emptyStateNode,
  onQuickPrompt,
  onResendUser,
  onEditAndResend,
  onRegenerateAssistant,
  onDeleteMessage,
  onApproveTool,
  onApproveModeUpgrade,
}: ChatMessageListProps) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const [pinnedToBottom, setPinnedToBottom] = useState(true);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [waitNowMs, setWaitNowMs] = useState<number>(() => Date.now());

  const hasWaitingBubble =
    sending &&
    messages.some(
      (m, i) =>
        m.role === 'assistant' &&
        (Boolean(m.streaming) || i === messages.length - 1) &&
        !m.content &&
        !m.reasoning
    );

  useEffect(() => {
    if (!hasWaitingBubble) return;
    setWaitNowMs(Date.now());
    const timer = window.setInterval(() => setWaitNowMs(Date.now()), 500);
    return () => window.clearInterval(timer);
  }, [hasWaitingBubble]);

  const handleScroll = useCallback(() => {
    const el = stageRef.current;
    if (!el) return;
    const distance = el.scrollHeight - el.scrollTop - el.clientHeight;
    setPinnedToBottom(distance < 80);
  }, []);

  useEffect(() => {
    if (pinnedToBottom) {
      bottomRef.current?.scrollIntoView({ behavior: sending ? 'auto' : 'smooth' });
    }
  }, [messages, sending, streamingToolName, pinnedToBottom]);

  const scrollToBottom = () => {
    setPinnedToBottom(true);
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  };

  const buildThoughtItems = (
    m: ChatMessageListItem,
    isActiveStreaming: boolean
  ): ThoughtChainItem[] => {
    const items: ThoughtChainItem[] = [];
    if (m.reasoning) {
      items.push({
        key: 'reasoning',
        title: `深度思考（${m.reasoning.length} 字）`,
        status: isActiveStreaming && !m.content ? 'pending' : 'success',
        icon: isActiveStreaming && !m.content ? <LoadingOutlined /> : <BulbOutlined />,
        content: <pre className={styles.reasoningPre}>{m.reasoning}</pre>,
      });
    }
    if (m.executed_tools && m.executed_tools.length > 0) {
      m.executed_tools.forEach((et, idx) => {
        const rejected = et.tool_name.includes('已拒绝');
        items.push({
          key: `tool-${idx}`,
          title: (
            <Space size={6}>
              <span className="mb-mono mb-text-xs">{et.tool_name}</span>
              {et.auto_approved && (
                <Tag color="cyan" className={styles.compactTag}>
                  只读放行
                </Tag>
              )}
            </Space>
          ),
          status: rejected ? 'error' : 'success',
          icon: <ToolOutlined />,
          content: (
            <div className="mb-stack-8">
              {et.arguments && <CodeBlock code={et.arguments} language="json" />}
              {et.preview && <CodeBlock code={et.preview} language="text" />}
            </div>
          ),
        });
      });
    }
    if (isActiveStreaming && streamingToolName) {
      items.push({
        key: 'tool-live',
        title: `正在调用工具 ${streamingToolName}...`,
        status: 'pending',
        icon: <LoadingOutlined />,
      });
    }
    return items;
  };

  return (
    <div ref={stageRef} className={styles.messagesStage} onScroll={handleScroll}>
      {messages.length === 0 ? (
        emptyStateNode ? (
          <div className={styles.welcomeWrap}>{emptyStateNode}</div>
        ) : (
          <div className={styles.welcomeWrap}>
            <div className={styles.welcomeCard}>
              <Welcome
                variant="borderless"
                icon={<Avatar size={44} icon={<RobotOutlined />} className={styles.avatarAssistant} />}
                title="开始新的 AI 协作对话"
                description="支持 SSE 实时流式输出、ThoughtChain 思考与工具链追踪、@文件/任务上下文挂载与 / 快捷指令"
              />
            </div>

            {supportsQuickPrompts && (
              <Prompts
                title="快速开始"
                wrap
                items={QUICK_PROMPTS.map((qp) => ({
                  key: qp.key,
                  icon: (
                    <Tag
                      color={qp.mode === 'agent' ? 'purple' : 'blue'}
                      className={styles.compactTag}
                    >
                      {qp.mode.toUpperCase()}
                    </Tag>
                  ),
                  label: qp.title,
                  description: qp.description,
                }))}
                onItemClick={(info) => {
                  const target = QUICK_PROMPTS.find((q) => q.key === info.data.key);
                  if (target) onQuickPrompt(target.prompt, target.mode);
                }}
              />
            )}
          </div>
        )
      ) : (
        <div className={styles.messagesInner}>
          {messages.map((m, idx) => {
            if (m.role === 'system') {
              return (
                <div key={m.id} className={styles.systemNoteRow}>
                  <span className={styles.systemNotePill}>{m.content}</span>
                </div>
              );
            }
            const isUser = m.role === 'user';
            const isLast = idx === messages.length - 1;
            const isActiveStreaming = !isUser && ((isLast && sending) || Boolean(m.streaming));
            const thoughtItems = !isUser ? buildThoughtItems(m, isActiveStreaming) : [];

            const headerNode = (
              <div className={styles.bubbleHeader}>
                <span className="mb-fw-600 mb-text">{isUser ? '你' : m.model || 'AI 助手'}</span>
                {m.mode && (
                  <Tag
                    color={m.mode === 'agent' ? 'purple' : 'blue'}
                    className={styles.compactTag}
                  >
                    {m.mode.toUpperCase()}
                  </Tag>
                )}
                {m.targetLabel && (
                  <Tag className={styles.compactTag}>{m.targetLabel}</Tag>
                )}
                {!m.usage && m.latencyMs ? (
                  <span className="mb-tertiary">{(m.latencyMs / 1000).toFixed(1)}s</span>
                ) : null}
                {m.usage && (
                  <Space size={4}>
                    {m.usage.all_tokens ? (
                      <Tag icon={<ThunderboltOutlined />} className={styles.compactTag}>
                        {fmtTokens(m.usage.all_tokens)} tok
                      </Tag>
                    ) : null}
                    {m.usage.hit_rate !== null && m.usage.hit_rate !== undefined && (
                      <Tag color="green" className={styles.compactTag}>
                        命中 {(m.usage.hit_rate * 100).toFixed(0)}%
                      </Tag>
                    )}
                    {m.usage.duration_ms ? (
                      <span className="mb-tertiary">
                        {(m.usage.duration_ms / 1000).toFixed(1)}s
                      </span>
                    ) : null}
                  </Space>
                )}
              </div>
            );

            const footerNode = (
              <div
                className={
                  isLast
                    ? `${styles.bubbleFooter} ${styles.bubbleFooterVisible}`
                    : styles.bubbleFooter
                }
              >
                <Space size={2}>
                  {m.content && (
                    <Tooltip title="复制内容">
                      <Button
                        size="small"
                        type="text"
                        icon={<CopyOutlined />}
                        onClick={() => {
                          void navigator.clipboard?.writeText(m.content);
                          message.success('已复制到剪贴板');
                        }}
                      />
                    </Tooltip>
                  )}
                  {supportsEditAndRegenerate && isUser && !sending && (
                    <>
                      <Tooltip title="编辑并重发">
                        <Button
                          size="small"
                          type="text"
                          icon={<EditOutlined />}
                          onClick={() => {
                            setEditingId(m.id);
                            setEditDraft(m.content);
                          }}
                        />
                      </Tooltip>
                      <Tooltip title="重新发送">
                        <Button
                          size="small"
                          type="text"
                          icon={<RedoOutlined />}
                          onClick={() => onResendUser(m.content, m.mode || mode)}
                        />
                      </Tooltip>
                    </>
                  )}
                  {supportsEditAndRegenerate && !isUser && !sending && (
                    <Tooltip title="重新生成此回复">
                      <Button
                        size="small"
                        type="text"
                        icon={<RedoOutlined />}
                        onClick={() => onRegenerateAssistant(m.id)}
                      />
                    </Tooltip>
                  )}
                  {supportsEditAndRegenerate && !sending && (
                    <Popconfirm
                      title="删除这条消息？"
                      okText="删除"
                      cancelText="取消"
                      onConfirm={() => onDeleteMessage(m.id)}
                    >
                      <Tooltip title="删除消息">
                        <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                      </Tooltip>
                    </Popconfirm>
                  )}
                </Space>
              </div>
            );

            const contentNode = (
              <div>
                {m.mentions &&
                  (m.mentions.files.length > 0 || m.mentions.task_ids.length > 0) && (
                    <Space size={4} wrap className={styles.mb8}>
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

                {thoughtItems.length > 0 && (
                  <ThoughtChainBox
                    items={thoughtItems}
                    isActiveStreaming={isActiveStreaming}
                    reasoningChars={m.reasoning?.length || 0}
                    toolCount={m.executed_tools?.length || 0}
                    streamingToolName={isActiveStreaming ? streamingToolName : null}
                  />
                )}

                {isUser && editingId === m.id ? (
                  <div className={styles.editBox}>
                    <Input.TextArea
                      autoSize={{ minRows: 2, maxRows: 6 }}
                      value={editDraft}
                      onChange={(e) => setEditDraft(e.target.value)}
                    />
                    <Space size={8}>
                      <Button
                        size="small"
                        type="primary"
                        onClick={() => {
                          const trimmed = editDraft.trim();
                          setEditingId(null);
                          if (trimmed) onEditAndResend(m.id, trimmed);
                        }}
                      >
                        保存并重发
                      </Button>
                      <Button size="small" onClick={() => setEditingId(null)}>
                        取消
                      </Button>
                    </Space>
                  </div>
                ) : isUser ? (
                  <div className={styles.userBubbleContent}>{m.content}</div>
                ) : m.content ? (
                  <CollapsibleAssistantBody
                    content={m.content}
                    isActiveStreaming={isActiveStreaming}
                  />
                ) : isActiveStreaming && thoughtItems.length === 0 ? (
                  <span className="mb-text-xs mb-muted">
                    {(() => {
                      const createdMs = m.createdAt ? Date.parse(m.createdAt) : NaN;
                      const sec = Number.isFinite(createdMs)
                        ? Math.max(0.1, (waitNowMs - createdMs) / 1000).toFixed(1)
                        : null;
                      return sec ? `正在思考与生成中 (${sec}s)...` : '正在思考与生成中...';
                    })()}
                  </span>
                ) : null}

                {m.pending_mode_upgrade && (
                  <Alert
                    className={styles.mt8}
                    type="info"
                    showIcon
                    message="助手请求切换到 Agent 模式"
                    description={m.pending_mode_upgrade.reason}
                    action={
                      <Button
                        size="small"
                        type="primary"
                        onClick={() =>
                          onApproveModeUpgrade(m.pending_mode_upgrade!.original_prompt)
                        }
                      >
                        批准并切换重试
                      </Button>
                    }
                  />
                )}

                {m.pending_approval && (
                  <Alert
                    className={styles.mt8}
                    type="warning"
                    showIcon
                    icon={<SafetyCertificateOutlined />}
                    message={`审批门：助手请求执行 ${m.pending_approval.tool_name}`}
                    description={
                      <div className="mb-stack-8">
                        <div>{m.pending_approval.risk_note}</div>
                        <CodeBlock code={m.pending_approval.arguments} language="json" />
                        <Space>
                          <Button
                            size="small"
                            type="primary"
                            icon={<CheckCircleOutlined />}
                            onClick={() => onApproveTool(m.id, m.pending_approval!, true)}
                          >
                            批准执行
                          </Button>
                          <Button
                            size="small"
                            danger
                            icon={<CloseCircleOutlined />}
                            onClick={() => onApproveTool(m.id, m.pending_approval!, false)}
                          >
                            拒绝
                          </Button>
                        </Space>
                      </div>
                    }
                  />
                )}
              </div>
            );

            return (
              <div key={m.id} className={styles.bubbleRow}>
                <Bubble
                  placement={isUser ? 'end' : 'start'}
                  loading={isActiveStreaming && !m.content && thoughtItems.length === 0}
                  avatar={
                    <Avatar
                      icon={isUser ? <UserOutlined /> : <RobotOutlined />}
                      className={isUser ? styles.avatarUser : styles.avatarAssistant}
                    />
                  }
                  header={headerNode}
                  content={contentNode}
                  footer={footerNode}
                  variant={isUser ? 'filled' : 'borderless'}
                />
              </div>
            );
          })}
          <div ref={bottomRef} />
        </div>
      )}

      {!pinnedToBottom && messages.length > 0 && (
        <div className={styles.scrollBottomBtn}>
          <Button
            shape="round"
            size="small"
            icon={<ArrowDownOutlined />}
            className={styles.scrollBottomBtnInner}
            onClick={scrollToBottom}
          >
            回到底部
          </Button>
        </div>
      )}
    </div>
  );
}
