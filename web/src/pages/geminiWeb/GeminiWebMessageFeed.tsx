import type { RefObject } from 'react';
import { Button, Tooltip, message } from 'antd';
import {
  ApiOutlined,
  BookOutlined,
  ChromeOutlined,
  CopyOutlined,
  LinkOutlined,
  PlayCircleOutlined,
} from '@ant-design/icons';
import { copyTextToClipboard } from '../../utils/clipboard';
import { ChatMarkdown } from '../chat/ChatMarkdown';
import type { ChatMessageItem } from './geminiWebUtils';
import type { GeminiWebStatus } from './GeminiWebModals';
import botStyles from '../bots/BotChatroomWorkspace.module.css';

interface GeminiWebMessageFeedProps {
  feedRef: RefObject<HTMLDivElement>;
  messages: ChatMessageItem[];
  status: GeminiWebStatus | null;
  isExtMode: boolean;
  actionBusy: boolean;
  chatBusy: boolean;
  onStartSidecar: () => void;
  onOpenConnModal: () => void;
  onOpenGuide: () => void;
}

export function GeminiWebMessageFeed({
  feedRef,
  messages,
  status,
  isExtMode,
  actionBusy,
  chatBusy,
  onStartSidecar,
  onOpenConnModal,
  onOpenGuide,
}: GeminiWebMessageFeedProps) {
  return (
    <div className={botStyles.feed} ref={feedRef}>
      {messages.length === 0 ? (
        <div className={botStyles.emptyFeed}>
          {status?.reachable ? (
            <>
              已就绪：按 <kbd>Enter</kbd> 直接发送，<kbd>Shift+Enter</kbd> 换行。
              <br />
              左侧可随时「新建会话」或按标签页分组展开/切换历史会话。
            </>
          ) : (
            <div className="mb-stack-12">
              <div>
                {isExtMode
                  ? '尚未检测到已连接的 Chrome Gemini 标签页。导出内置扩展填入配对 Token 并打开 gemini.google.com 即可开始对话。'
                  : 'Go 边车尚未在线或未导入账号。启动本地引擎并导入 Google Cookie 即可使用。'}
              </div>
              {status?.last_error && <div className="mb-muted">{status.last_error}</div>}
              <div className="mb-row-wrap">
                {!isExtMode && status?.installed && (
                  <Button
                    type="primary"
                    size="small"
                    icon={<PlayCircleOutlined />}
                    loading={actionBusy}
                    onClick={onStartSidecar}
                  >
                    一键启动边车
                  </Button>
                )}
                <Button
                  type={isExtMode || !status?.installed ? 'primary' : 'default'}
                  size="small"
                  icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
                  onClick={onOpenConnModal}
                >
                  {isExtMode ? '打开插件配对向导' : '打开账号与引擎管理'}
                </Button>
                <Button size="small" icon={<BookOutlined />} onClick={onOpenGuide}>
                  查看使用指南
                </Button>
              </div>
            </div>
          )}
        </div>
      ) : (
        messages.map((msg) => {
          if (msg.role === 'system') {
            return (
              <div key={msg.id} className={botStyles.rowSystem}>
                <div className={botStyles.bubbleSystem}>
                  <span>{msg.content}</span>
                  <span className={botStyles.monoId}>{msg.time}</span>
                </div>
              </div>
            );
          }
          if (msg.role === 'user') {
            return (
              <div key={msg.id} className={botStyles.rowUser}>
                <div className={botStyles.bubbleUser}>
                  <div className={botStyles.bubbleMeta}>
                    <span>你</span>
                    {msg.targetLabel && <span>→ {msg.targetLabel}</span>}
                    <span className={botStyles.monoId}>{msg.time}</span>
                    <Tooltip title="复制该条消息文本">
                      <Button
                        size="small"
                        type="text"
                        icon={<CopyOutlined />}
                        onClick={() => {
                          void copyTextToClipboard(msg.content).then((ok) => {
                            if (ok) message.success('已复制消息');
                            else message.error('复制失败，请手动选中复制');
                          });
                        }}
                      />
                    </Tooltip>
                  </div>
                  <div className={botStyles.bubbleText}>{msg.content}</div>
                </div>
              </div>
            );
          }
          return (
            <div key={msg.id} className={botStyles.rowAgent}>
              <div className={botStyles.bubbleAgent}>
                <div className={botStyles.bubbleMeta}>
                  <ApiOutlined />
                  <span>{msg.model || 'Gemini'}</span>
                  {msg.streaming && (
                    <span className={`${botStyles.liveBadge} ${botStyles.liveBadgeRunning}`}>
                      <span className={botStyles.pulseDot} />
                      生成中
                    </span>
                  )}
                  {msg.latencyMs != null && (
                    <span className={botStyles.monoId}>{msg.latencyMs}ms</span>
                  )}
                  <span className={botStyles.monoId}>{msg.time}</span>
                  {msg.content && (
                    <Tooltip title="复制该条回复 Markdown 内容">
                      <Button
                        size="small"
                        type="text"
                        icon={<CopyOutlined />}
                        onClick={() => {
                          void copyTextToClipboard(msg.content).then((ok) => {
                            if (ok) message.success('已复制回复');
                            else message.error('复制失败，请手动选中复制');
                          });
                        }}
                      />
                    </Tooltip>
                  )}
                </div>
                {msg.reasoning && (
                  <details className={botStyles.needsYouCard}>
                    <summary className={botStyles.channelMeta}>
                      思考过程（{msg.reasoning.length} 字）
                    </summary>
                    <div className={botStyles.bubbleText}>{msg.reasoning}</div>
                  </details>
                )}
                {msg.content ? (
                  <ChatMarkdown content={msg.content} />
                ) : msg.streaming ? (
                  <div className={botStyles.channelMeta}>等待 Gemini 吐出首字…</div>
                ) : null}
              </div>
            </div>
          );
        })
      )}
      {chatBusy && !isExtMode && (
        <div className={botStyles.rowSystem}>
          <div className={botStyles.bubbleSystem}>
            <span className={botStyles.pulseDot} />
            <span>Gemini 边车正在生成回复…</span>
          </div>
        </div>
      )}
    </div>
  );
}
