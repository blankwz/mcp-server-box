import { Button, Input, Select, Switch, Tooltip } from 'antd';
import {
  SendOutlined,
  StopOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { QUICK_PROMPTS } from './geminiWebUtils';
import { THINKING_OPTIONS, type ExtTabInfo } from './GeminiWebModals';
import botStyles from '../bots/BotChatroomWorkspace.module.css';

interface GeminiWebComposerProps {
  isExtMode: boolean;
  reachable: boolean;
  chatBusy: boolean;
  extModelBusy: boolean;
  activeExtTab: ExtTabInfo | null;
  extWebModelOptions: Array<{ value: string; label: string }>;
  activeExtModelSelectValue: string | undefined;
  onSwitchExtWebModel: (val: string) => void;
  onRefreshExtModels: () => void;
  chatModel: string;
  onChangeChatModel: (val: string) => void;
  modelSelectOptions: Array<{ value: string; label: string }>;
  chatThinking: string;
  onChangeChatThinking: (val: string) => void;
  autoMcpEnabled: boolean;
  onChangeAutoMcpEnabled: (val: boolean) => void;
  autoMcpName: string;
  onChangeAutoMcpName: (val: string) => void;
  asyncQueueMode: boolean;
  onChangeAsyncQueueMode: (val: boolean) => void;
  chatNewTabSession: boolean;
  onChangeChatNewTabSession: (val: boolean) => void;
  pendingAsyncCount: number;
  draft: string;
  onChangeDraft: (val: string) => void;
  onSendChat: (overridePrompt?: string) => void;
  onAbortChat: () => void;
}

export function GeminiWebComposer({
  isExtMode,
  reachable,
  chatBusy,
  extModelBusy,
  activeExtTab,
  extWebModelOptions,
  activeExtModelSelectValue,
  onSwitchExtWebModel,
  onRefreshExtModels,
  chatModel,
  onChangeChatModel,
  modelSelectOptions,
  chatThinking,
  onChangeChatThinking,
  autoMcpEnabled,
  onChangeAutoMcpEnabled,
  autoMcpName,
  onChangeAutoMcpName,
  asyncQueueMode,
  onChangeAsyncQueueMode,
  chatNewTabSession,
  onChangeChatNewTabSession,
  pendingAsyncCount,
  draft,
  onChangeDraft,
  onSendChat,
  onAbortChat,
}: GeminiWebComposerProps) {
  return (
    <div className={botStyles.composer}>
      <div className={botStyles.composerBox}>
        <div className={botStyles.composerTop}>
          <div className={botStyles.composerControls}>
            {isExtMode ? (
              <>
                <Select
                  size="small"
                  variant="borderless"
                  loading={extModelBusy}
                  disabled={!activeExtTab || chatBusy || extWebModelOptions.length === 0}
                  value={activeExtModelSelectValue}
                  placeholder={
                    extWebModelOptions.length === 0
                      ? activeExtTab?.model && activeExtTab.model !== 'gemini-web'
                        ? `${activeExtTab.model}（当前模式不可切）`
                        : '当前模式无模型菜单'
                      : activeExtTab?.model || '远程切换网页模型'
                  }
                  options={extWebModelOptions}
                  onChange={onSwitchExtWebModel}
                />
                <Tooltip title="从 Chrome 网页端实时读取可选模型菜单">
                  <Button
                    size="small"
                    type="text"
                    icon={<SyncOutlined />}
                    loading={extModelBusy}
                    disabled={!activeExtTab || chatBusy}
                    onClick={onRefreshExtModels}
                  />
                </Tooltip>
              </>
            ) : (
              <>
                <Select
                  size="small"
                  variant="borderless"
                  value={chatModel}
                  onChange={onChangeChatModel}
                  options={modelSelectOptions}
                />
                <Select
                  size="small"
                  variant="borderless"
                  value={chatThinking}
                  onChange={onChangeChatThinking}
                  options={THINKING_OPTIONS}
                />
              </>
            )}
            <Tooltip title="开启后发送消息时自动在开头注入 @MCP名称（若已包含则不重复注入）">
              <Switch
                size="small"
                checked={autoMcpEnabled}
                onChange={onChangeAutoMcpEnabled}
                checkedChildren="自动 @MCP"
                unCheckedChildren="不注入 @"
              />
            </Tooltip>
            {autoMcpEnabled && (
              <Input
                size="small"
                prefix="@"
                maxLength={32}
                className={botStyles.mcpPrefixInput}
                value={autoMcpName.replace(/^@+/, '')}
                onChange={(e) => onChangeAutoMcpName(e.target.value.replace(/^@+/, ''))}
                placeholder="McpHome"
              />
            )}
          </div>
          {isExtMode && (
            <div className="mb-row">
              <Tooltip title="同步模式：发送后实时等待并流式展示网页回复；异步队列：按队列触发网页发送后立即返回，不阻塞当前页面操作或会话切换">
                <Switch
                  size="small"
                  checked={asyncQueueMode}
                  onChange={onChangeAsyncQueueMode}
                  checkedChildren="异步队列"
                  unCheckedChildren="同步实时"
                />
              </Tooltip>
              <Tooltip title="开启后每次发送都会先让网页端点击「新对话」；关闭则继续在当前网页会话中追问">
                <Switch
                  size="small"
                  checked={chatNewTabSession}
                  onChange={onChangeChatNewTabSession}
                  checkedChildren="每次新开对话"
                  unCheckedChildren="续接当前对话"
                />
              </Tooltip>
            </div>
          )}
        </div>

        {!draft.trim() && (
          <div className={botStyles.quickPromptBar}>
            <ThunderboltOutlined className="mb-muted" />
            {QUICK_PROMPTS.map((qp) => (
              <button
                key={qp}
                type="button"
                className={botStyles.quickPromptChip}
                disabled={!reachable || (chatBusy && !(isExtMode && asyncQueueMode))}
                onClick={() => onSendChat(qp)}
              >
                {qp}
              </button>
            ))}
          </div>
        )}

        <div className={botStyles.composerInputRow}>
          <Input.TextArea
            variant="borderless"
            className={botStyles.composerTextarea}
            value={draft}
            onChange={(e) => onChangeDraft(e.target.value)}
            placeholder={
              reachable
                ? autoMcpEnabled && autoMcpName.trim()
                  ? `输入消息（自动注入 @${autoMcpName.trim().replace(/^@+/, '')}），按 Enter 发送（Shift+Enter 换行）…`
                  : '输入消息，按 Enter 发送（Shift+Enter 换行）…'
                : '请先在右上角完成配对或启动边车…'
            }
            autoSize={{ minRows: 2, maxRows: 5 }}
            onKeyDown={(e) => {
              if (
                e.key === 'Enter' &&
                !e.shiftKey &&
                !e.nativeEvent.isComposing &&
                reachable &&
                (!chatBusy || (isExtMode && asyncQueueMode))
              ) {
                e.preventDefault();
                onSendChat();
              }
            }}
          />
          {chatBusy && !(isExtMode && asyncQueueMode) ? (
            <Tooltip title="中止当前流式等待并向 Chrome 标签页发送停止指令">
              <Button
                danger
                type="primary"
                size="middle"
                icon={<StopOutlined />}
                onClick={onAbortChat}
              >
                中止
              </Button>
            </Tooltip>
          ) : (
            <Tooltip
              title={
                isExtMode && asyncQueueMode
                  ? '异步入队：立即排队触发网页发送，不阻塞当前界面（Enter 发送，Shift+Enter 换行）'
                  : '同步发送：实时等待并流式接收网页端回复（Enter 发送，Shift+Enter 换行）'
              }
            >
              <Button
                type="primary"
                size="middle"
                icon={<SendOutlined />}
                disabled={!reachable}
                onClick={() => onSendChat()}
              >
                {isExtMode && asyncQueueMode
                  ? pendingAsyncCount > 0
                    ? `入队 (${pendingAsyncCount})`
                    : '入队发送'
                  : '发送'}
              </Button>
            </Tooltip>
          )}
        </div>
      </div>
    </div>
  );
}
