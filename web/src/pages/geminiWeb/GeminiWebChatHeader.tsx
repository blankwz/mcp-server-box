import { Button, Popconfirm, Popover, Space, Tag, Tooltip } from 'antd';
import {
  CloseOutlined,
  DeleteOutlined,
  PlusOutlined,
  SafetyCertificateOutlined,
  StopOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { StatusChip } from '../../components/ui';
import type { ExtTabInfo, GeminiWebStatus } from './GeminiWebModals';
import type { AsyncQueueTaskItem } from './useGeminiWebChatTransport';
import botStyles from '../bots/BotChatroomWorkspace.module.css';
import pageStyles from '../GeminiWebPage.module.css';

interface GeminiWebChatHeaderProps {
  title: string;
  subline: string;
  isExtMode: boolean;
  asyncQueueMode: boolean;
  pendingAsyncCount: number;
  asyncQueueItems: AsyncQueueTaskItem[];
  onCancelAsyncItem: (id: string) => void;
  onClearAsyncItems: () => void;
  status: GeminiWebStatus | null;
  activeExtTab: ExtTabInfo | null;
  actionBusy: boolean;
  messageCount: number;
  onPullWebMessages: () => void;
  onResetWebChat: (tabId: number) => void;
  onStopWebChat: (tabId: number) => void;
  onDoctor: () => void;
  onClearMessages: () => void;
}

export function GeminiWebChatHeader({
  title,
  subline,
  isExtMode,
  asyncQueueMode,
  pendingAsyncCount,
  asyncQueueItems,
  onCancelAsyncItem,
  onClearAsyncItems,
  status,
  activeExtTab,
  actionBusy,
  messageCount,
  onPullWebMessages,
  onResetWebChat,
  onStopWebChat,
  onDoctor,
  onClearMessages,
}: GeminiWebChatHeaderProps) {
  return (
    <header className={botStyles.chatHeader}>
      <div className={botStyles.chatHeaderLeft}>
        <div className={botStyles.chatTitle}>
          <span>{title}</span>
          <span className={`${botStyles.softBadge} ${botStyles.softBadgeAccent}`}>
            {isExtMode
              ? asyncQueueMode
                ? 'Chrome 插件 · 异步队列'
                : 'Chrome 插件 · 同步流式'
              : 'Go 边车协议'}
          </span>
          {(pendingAsyncCount > 0 || asyncQueueItems.length > 0) && (
            <Popover
              trigger="click"
              placement="bottomLeft"
              title={
                <div className="mb-row-between" style={{ gap: 12 }}>
                  <span>异步发送队列 ({asyncQueueItems.length})</span>
                  {asyncQueueItems.some((i) => i.status !== 'queued' && i.status !== 'sending') && (
                    <Button size="small" type="link" onClick={onClearAsyncItems}>
                      清理已完成
                    </Button>
                  )}
                </div>
              }
              content={
                <div style={{ width: 320, maxHeight: 260, overflowY: 'auto' }}>
                  {asyncQueueItems.length === 0 ? (
                    <div className="mb-muted">当前无排队任务</div>
                  ) : (
                    <Space direction="vertical" size={6} style={{ width: '100%' }}>
                      {asyncQueueItems.map((item) => (
                        <div
                          key={item.id}
                          style={{
                            display: 'flex',
                            justifyContent: 'space-between',
                            alignItems: 'center',
                            gap: 8,
                            padding: '4px 6px',
                            borderRadius: 6,
                            border: '1px solid var(--ant-color-border-secondary, #eee)',
                          }}
                        >
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <div
                              style={{
                                fontSize: 12,
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                              }}
                              title={item.promptPreview}
                            >
                              {item.promptPreview}
                            </div>
                            <div style={{ fontSize: 11, opacity: 0.7 }}>
                              {item.targetLabel} · {item.createdAt}
                            </div>
                          </div>
                          <Space size={4}>
                            <Tag
                              color={
                                item.status === 'sent'
                                  ? 'success'
                                  : item.status === 'sending'
                                    ? 'processing'
                                    : item.status === 'error'
                                      ? 'error'
                                      : item.status === 'cancelled'
                                        ? 'default'
                                        : 'warning'
                              }
                              style={{ margin: 0 }}
                            >
                              {item.status === 'queued'
                                ? '排队中'
                                : item.status === 'sending'
                                  ? '触发中'
                                  : item.status === 'sent'
                                    ? '已触发'
                                    : item.status === 'cancelled'
                                      ? '已取消'
                                      : '失败'}
                            </Tag>
                            {item.status === 'queued' && (
                              <Tooltip title="取消此排队任务">
                                <Button
                                  size="small"
                                  type="text"
                                  icon={<CloseOutlined />}
                                  onClick={() => onCancelAsyncItem(item.id)}
                                />
                              </Tooltip>
                            )}
                          </Space>
                        </div>
                      ))}
                    </Space>
                  )}
                </div>
              }
            >
              <Tooltip title="点击查看异步发送队列明细并可取消未执行项">
                <span className={pageStyles.queueBadge} style={{ cursor: 'pointer' }}>
                  {pendingAsyncCount > 0
                    ? `排队中 ${pendingAsyncCount}`
                    : `队列记录 ${asyncQueueItems.length}`}
                </span>
              </Tooltip>
            </Popover>
          )}
          {status?.last_error && !status.reachable && (
            <StatusChip tone="danger">异常</StatusChip>
          )}
        </div>
        <div className={botStyles.headerSubline} title={subline}>
          {subline}
        </div>
      </div>

      <div className={botStyles.chatActions}>
        {isExtMode && activeExtTab && (
          <>
            <Tooltip title="立即从当前 Chrome 标签页抓取最新对话消息到此处（异步发送后可随时拉取完整回复）">
              <Button
                size="small"
                icon={<SyncOutlined />}
                loading={actionBusy}
                onClick={onPullWebMessages}
              >
                同步消息
              </Button>
            </Tooltip>
            <Tooltip title="让当前 Chrome 标签页点击「新对话」开启全新上下文（不会删除历史记录）">
              <Button
                size="small"
                icon={<PlusOutlined />}
                loading={actionBusy}
                onClick={() => onResetWebChat(activeExtTab.tab_id)}
              >
                重置网页对话
              </Button>
            </Tooltip>
            <Tooltip title="向当前 Chrome 标签页发送「停止生成」指令，立即中断正在输出的网页回复">
              <Button
                size="small"
                danger
                icon={<StopOutlined />}
                loading={actionBusy}
                disabled={!activeExtTab.busy}
                onClick={() => onStopWebChat(activeExtTab.tab_id)}
              >
                中止
              </Button>
            </Tooltip>
          </>
        )}
        <Tooltip title="检测桥接连通性、在线标签页/账号状态与可用模型清单，并自动刷新缓存">
          <Button
            size="small"
            icon={<SafetyCertificateOutlined />}
            loading={actionBusy}
            onClick={onDoctor}
          >
            核验
          </Button>
        </Tooltip>
        <Popconfirm
          title={`确认清空当前视图中「${title}」的消息显示？`}
          description="仅清空本页面展示内容，不会删除 Chrome 网页端或服务器上的真实聊天记录。"
          okText="清空"
          cancelText="取消"
          disabled={messageCount === 0}
          onConfirm={onClearMessages}
        >
          <Tooltip title="仅清空当前控制台界面的消息显示，不会删除 Chrome 网页端真实历史记录">
            <Button
              size="small"
              danger
              icon={<DeleteOutlined />}
              disabled={messageCount === 0}
            />
          </Tooltip>
        </Popconfirm>
      </div>
    </header>
  );
}
