import { useRef } from 'react';
import { Button, Input, Popconfirm, Popover, Select, Switch, Tag, Tooltip } from 'antd';
import {
  ClockCircleOutlined,
  ControlOutlined,
  DeleteOutlined,
  PaperClipOutlined,
  ReloadOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { THINKING_OPTIONS } from '../../geminiWeb/geminiWebTypes';
import type { TransportCapabilities } from '../hubTypes';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import styles from '../chatHub.module.css';

export interface DirectExtComposerBarProps {
  capabilities: TransportCapabilities;
  bridge: GeminiBridgeRuntime;
}

export function DirectExtComposerBar({ capabilities, bridge }: DirectExtComposerBarProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const showExtRow =
    capabilities.supportsAttachments ||
    capabilities.supportsAsyncQueueAndAutoMcp ||
    capabilities.supportsBrowserTabAndHistory;
  const showSidecarRow = capabilities.supportsThinkingAndAccount;

  if (!showExtRow && !showSidecarRow) return null;

  const activeAdvFlags = [
    bridge.autoMcpEnabled ? `@${bridge.autoMcpName || 'McpHome'}` : null,
    bridge.asyncQueueMode ? '异步队列' : null,
    bridge.chatNewTabSession ? '新开对话' : null,
  ].filter(Boolean) as string[];

  const queuePopoverContent = (
    <div className={styles.queuePopover}>
      <div className="mb-row-between">
        <span className="mb-text-xs mb-fw-600">
          后台发送队列 ({bridge.asyncQueueItems.length})
        </span>
        {bridge.asyncQueueItems.length > 0 && (
          <Popconfirm
            title="清理已完成/已取消的历史队列记录？"
            okText="清理"
            cancelText="取消"
            onConfirm={bridge.clearAsyncQueueItems}
          >
            <Button size="small" type="text" icon={<DeleteOutlined />}>
              清理
            </Button>
          </Popconfirm>
        )}
      </div>
      {bridge.asyncQueueItems.length === 0 ? (
        <div className="mb-text-xs mb-muted">暂无排队消息</div>
      ) : (
        bridge.asyncQueueItems.map((item) => (
          <div key={item.id} className={styles.queueRow}>
            <div className={styles.queueRowMain}>
              <div className="mb-row-between">
                <Tag
                  color={
                    item.status === 'sent'
                      ? 'green'
                      : item.status === 'error'
                        ? 'red'
                        : item.status === 'sending'
                          ? 'blue'
                          : 'default'
                  }
                  className={styles.compactTag}
                >
                  {item.status}
                </Tag>
                <span className="mb-text-xs mb-tertiary">{item.createdAt}</span>
              </div>
              <span className="mb-text-xs mb-truncate">{item.promptPreview}</span>
              {item.error && <span className="mb-text-xs mb-danger">{item.error}</span>}
            </div>
            {item.status === 'queued' && (
              <Tooltip title="取消此排队项">
                <Button
                  size="small"
                  type="text"
                  danger
                  icon={<StopOutlined />}
                  onClick={() => bridge.cancelAsyncQueueItem(item.id)}
                />
              </Tooltip>
            )}
          </div>
        ))
      )}
    </div>
  );

  const extAdvancedPopover = (
    <div className={styles.advPopover}>
      <div className={styles.advRow}>
        <div className={styles.advRowText}>
          <span className="mb-text-xs mb-fw-600">自动呼出本机工具</span>
          <span className="mb-text-xs mb-muted">
            发送前自动加上 @前缀，让网页版调用本机 MCP
          </span>
        </div>
        <Switch
          size="small"
          checked={bridge.autoMcpEnabled}
          onChange={bridge.setAutoMcpEnabled}
        />
      </div>
      {bridge.autoMcpEnabled && (
        <Input
          size="small"
          prefix="@"
          value={bridge.autoMcpName}
          onChange={(e) => bridge.setAutoMcpName(e.target.value)}
          placeholder="McpHome"
        />
      )}

      <div className={styles.advRow}>
        <div className={styles.advRowText}>
          <span className="mb-text-xs mb-fw-600">异步排队发送</span>
          <span className="mb-text-xs mb-muted">发完立刻继续打字，网页端后台生成</span>
        </div>
        <Switch
          size="small"
          checked={bridge.asyncQueueMode}
          onChange={bridge.setAsyncQueueMode}
        />
      </div>

      {bridge.asyncQueueMode && (
        <div className={styles.advRow}>
          <div className={styles.advRowText}>
            <span className="mb-text-xs mb-fw-600">生成完自动拉回回复</span>
            <span className="mb-text-xs mb-muted">网页端答完后静默同步到本页面</span>
          </div>
          <Switch
            size="small"
            checked={bridge.autoPullAsync}
            onChange={bridge.setAutoPullAsync}
          />
        </div>
      )}

      <div className={styles.advRow}>
        <div className={styles.advRowText}>
          <span className="mb-text-xs mb-fw-600">每次新开网页对话</span>
          <span className="mb-text-xs mb-muted">发送前在 Chrome 里自动新建空白会话</span>
        </div>
        <Switch
          size="small"
          checked={bridge.chatNewTabSession}
          onChange={bridge.setChatNewTabSession}
        />
      </div>
    </div>
  );

  return (
    <div className={styles.extBarWrap}>
      {showExtRow && (
        <>
          <div className={styles.extBarRow}>
            <div className={styles.extBarGroup}>
              {capabilities.supportsBrowserTabAndHistory && (
                <>
                  <Select
                    size="small"
                    className={styles.extModelSelect}
                    placeholder="切换网页模型"
                    loading={bridge.extModelBusy}
                    value={bridge.activeExtModelSelectValue}
                    options={bridge.extWebModelOptions}
                    disabled={!bridge.activeExtTab}
                    onChange={(val) => void bridge.extSessions.handleSwitchExtWebModel(val)}
                  />
                  <Tooltip title="刷新当前网页可用模型列表">
                    <Button
                      size="small"
                      icon={<ReloadOutlined />}
                      loading={bridge.extModelBusy}
                      disabled={!bridge.activeExtTab}
                      onClick={() => void bridge.extSessions.handleRefreshExtModels()}
                    />
                  </Tooltip>
                </>
              )}

              {capabilities.supportsAttachments && (
                <>
                  <input
                    ref={fileInputRef}
                    type="file"
                    multiple
                    className={styles.hiddenFileInput}
                    onChange={(e) => {
                      if (e.target.files) {
                        bridge.handleAddAttachments(e.target.files);
                      }
                      e.target.value = '';
                    }}
                  />
                  <Tooltip title="上传图片或文件（也支持直接 Ctrl+V 粘贴，上限 4 个）">
                    <Button
                      size="small"
                      icon={<PaperClipOutlined />}
                      onClick={() => fileInputRef.current?.click()}
                    >
                      传附件{bridge.attachments.length > 0 ? ` (${bridge.attachments.length}/4)` : ''}
                    </Button>
                  </Tooltip>
                </>
              )}
            </div>

            {capabilities.supportsAsyncQueueAndAutoMcp && (
              <div className={styles.extBarGroup}>
                {bridge.asyncQueueMode && (
                  <Popover trigger="click" placement="topRight" content={queuePopoverContent}>
                    <Button size="small" icon={<ClockCircleOutlined />}>
                      队列{bridge.pendingAsyncCount > 0 ? ` (${bridge.pendingAsyncCount})` : ''}
                    </Button>
                  </Popover>
                )}
                <Popover
                  trigger="click"
                  placement="topRight"
                  title="网页版发送选项"
                  content={extAdvancedPopover}
                >
                  <Button size="small" type="text" icon={<ControlOutlined />}>
                    发送选项
                    {activeAdvFlags.length > 0 ? ` (${activeAdvFlags.length})` : ''}
                  </Button>
                </Popover>
              </div>
            )}
          </div>

          {capabilities.supportsAttachments && bridge.attachments.length > 0 && (
            <div className={styles.extAttachmentStrip}>
              {bridge.attachments.map((att, idx) => (
                <Tag
                  key={`${att.name}_${idx}`}
                  closable
                  color="geekblue"
                  onClose={() => bridge.handleRemoveAttachment(idx)}
                >
                  {att.name}
                </Tag>
              ))}
            </div>
          )}
        </>
      )}

      {showSidecarRow && (
        <div className={styles.extBarRow}>
          <div className={styles.extBarGroup}>
            <Select
              size="small"
              className={styles.sidecarAccountSelect}
              value={bridge.selectedAccountId}
              onChange={bridge.setSelectedAccountId}
              options={[
                {
                  value: '',
                  label: `自动轮换账号（${bridge.accounts.length} 个）`,
                },
                ...bridge.accounts.map((a) => ({
                  value: a.account_id,
                  label: `${a.email || a.account_id}${a.tier ? ` (${a.tier})` : ''}`,
                })),
              ]}
            />
            <Select
              size="small"
              className={styles.sidecarThinkingSelect}
              value={bridge.sidecarThinking}
              onChange={bridge.setSidecarThinking}
              options={THINKING_OPTIONS}
            />
          </div>
          <span className="mb-text-xs mb-muted">免 API 边车通道</span>
        </div>
      )}
    </div>
  );
}
