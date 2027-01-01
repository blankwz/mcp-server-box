import { Suspense, lazy } from 'react';
import { Alert, Button, Drawer, Space, message } from 'antd';
import { SwapOutlined } from '@ant-design/icons';
import { ListSkeleton } from '../../../components/ui';
import { useNavigation } from '../../../utils/navigation';
import { ChatMessageList } from '../../chat/ChatMessageList';
import { ChatComposer } from '../../chat/ChatComposer';
import type { DirectChatController } from '../hooks/useDirectChatController';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import { DirectExtComposerBar } from './DirectExtComposerBar';
import { HubModelSelector } from './HubModelSelector';
import { HubWelcomeCard } from './HubWelcomeCard';
import type { HubRouteIconDockProps } from './HubRouteIconDock';
import type { ToolboxModeView } from '../../chat/ChatToolsPanel';
import styles from '../chatHub.module.css';

const ChatCompareView = lazy(() =>
  import('../../chat/ChatCompareView').then((m) => ({ default: m.ChatCompareView }))
);
const ChatToolsPanel = lazy(() =>
  import('../../chat/ChatToolsPanel').then((m) => ({ default: m.ChatToolsPanel }))
);

export interface DirectChatPaneProps {
  controller: DirectChatController;
  bridge: GeminiBridgeRuntime;
  isMobile: boolean;
  rightPanelOpen: boolean;
  onCloseRightPanel: () => void;
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  routeDockProps: Omit<HubRouteIconDockProps, 'variant'>;
  onSwitchToGeminiWeb: () => void;
  onOpenBotSection: () => void;
  onPickMagpieModel: (modelId: string) => void;
  onPickSidecarModel: (modelId: string, accountId?: string) => void;
  onPickExtTab: (tabKey: string | null) => void;
}

export function DirectChatPane({
  controller: c,
  bridge,
  isMobile,
  rightPanelOpen,
  onCloseRightPanel,
  aiChatEnabled,
  geminiWebEnabled,
  routeDockProps,
  onSwitchToGeminiWeb,
  onOpenBotSection,
  onPickMagpieModel,
  onPickSidecarModel,
  onPickExtTab,
}: DirectChatPaneProps) {
  const { navigate } = useNavigation();
  const { capabilities } = c;

  const isMagpieBlocked = capabilities.supportsMcpToolsPanel && !c.magpieEnabled;
  const isBridgeDisconnected = !capabilities.supportsMcpToolsPanel && !bridge.status?.reachable;
  const composerDisabled =
    isMagpieBlocked || isBridgeDisconnected || c.viewingHistoricalSidecarWhileExt;

  const composerPlaceholder = c.viewingHistoricalSidecarWhileExt
    ? '历史免 API 会话当前为只读预览：点击上方「切回边车」继续对话，或点「新对话」'
    : isMagpieBlocked
      ? 'API 网关未开启，点击上方「一键开启」或切到免 API 网页版即可开始'
      : isBridgeDisconnected
        ? capabilities.supportsBrowserTabAndHistory
          ? '请先在 Chrome 插件里打开 gemini.google.com 标签页...'
          : '请先启动本地免 API 边车并导入至少 1 个账号...'
        : capabilities.supportsBrowserTabAndHistory
          ? '直接输入问题发送给 Gemini 网页版...（支持 Ctrl+V 贴图）'
          : capabilities.supportsThinkingAndAccount
            ? '直接输入问题，通过免 API 边车回答...'
            : undefined;

  const welcomeNode = (
    <HubWelcomeCard
      activeTransportKind={c.activeTransportKind}
      magpieEnabled={c.magpieEnabled}
      enablingMagpie={c.enablingMagpie}
      bridgeReachable={Boolean(bridge.status?.reachable)}
      bridgeIsExtMode={bridge.isExtMode}
      bridgeActionBusy={bridge.actionBusy}
      routeDockProps={routeDockProps}
      onEnableMagpie={() => void c.handleQuickEnableMagpie()}
      onStartSidecar={() => void bridge.sidecarActions.handleStart()}
      onQuickPrompt={(p, m) => {
        if (composerDisabled) {
          message.warning('当前通道尚未就绪，请先按上方提示开启或连接');
          return;
        }
        void c.sendMessage(p, m);
      }}
    />
  );

  const showToolboxPanel = capabilities.supportsMcpToolsPanel || capabilities.supportsCompareView;

  const handleChangeModeView = (next: ToolboxModeView) => {
    if (next === 'compare') {
      c.setCompareMode(true);
      const validIds = new Set(c.compareModelOptions.map((m) => m.id));
      const validSelected = c.compareModels.filter((id) => validIds.has(id));
      if (validSelected.length < 2 && c.compareModelOptions.length >= 2) {
        c.setCompareModels([c.compareModelOptions[0].id, c.compareModelOptions[1].id]);
      } else if (validSelected.length !== c.compareModels.length) {
        c.setCompareModels(validSelected);
      }
    } else {
      c.setCompareMode(false);
      if (next === 'ask' || next === 'agent') {
        c.setMode(next);
      }
    }
  };

  return (
    <div className={styles.directSplit}>
      <div className={styles.directMain}>
        {/* Status banners strictly driven by capabilities & runtime state */}
        {capabilities.supportsMcpToolsPanel && !c.magpieEnabled ? (
          <div className={styles.bannerWrap}>
            <Alert
              type="warning"
              showIcon
              message="Magpie 网关当前未启用"
              description="开启 Magpie 网关即可使用本地多模型路由与 MCP 工具调用；也可一键切换至逆向桥接通道免 API 对话。"
              action={
                <Space size={6} wrap>
                  <Button
                    size="small"
                    type="primary"
                    loading={c.enablingMagpie}
                    onClick={() => void c.handleQuickEnableMagpie()}
                  >
                    一键启用 Magpie
                  </Button>
                  {geminiWebEnabled && (
                    <Button size="small" icon={<SwapOutlined />} onClick={onSwitchToGeminiWeb}>
                      切换逆向通道
                    </Button>
                  )}
                  <Button
                    size="small"
                    onClick={() => navigate('plugin', { id: 'magpie-gateway' })}
                  >
                    网关设置
                  </Button>
                </Space>
              }
            />
          </div>
        ) : capabilities.supportsMcpToolsPanel && !c.magpieOk ? (
          <div className={styles.bannerWrap}>
            <Alert
              type="warning"
              showIcon
              message="当前未能连接到本机 Magpie 网关（已保留上次模型列表）"
              description={
                c.magpieError ||
                '请确认本机 Magpie 已启动并在「系统设置 → Magpie 网关」配置正确地址。'
              }
              action={
                <Button
                  size="small"
                  onClick={() => navigate('plugin', { id: 'magpie-gateway' })}
                >
                  检查配置
                </Button>
              }
            />
          </div>
        ) : null}

        {c.viewingHistoricalSidecarWhileExt && (
          <div className={styles.bannerWrap}>
            <Alert
              type="info"
              showIcon
              message="当前正在浏览历史 Sidecar 会话（服务端逆向后端当前为 Chrome 扩展）"
              description="你可以只读浏览或复制历史记录；若需继续发送，可切换回 Sidecar 后端或新建 Chrome 扩展会话。"
              action={
                <Space size={6}>
                  <Button
                    size="small"
                    type="primary"
                    loading={bridge.actionBusy}
                    onClick={async () => {
                      await bridge.handleSwitchBackendMode('sidecar');
                      onSwitchToGeminiWeb();
                    }}
                  >
                    切回 Sidecar
                  </Button>
                  <Button size="small" onClick={onSwitchToGeminiWeb}>
                    进入扩展会话
                  </Button>
                </Space>
              }
            />
          </div>
        )}

        {c.compareMode && capabilities.supportsCompareView ? (
          <Suspense fallback={<ListSkeleton rows={5} />}>
            <ChatCompareView
              prompt={c.comparePrompt}
              runs={c.compareRuns}
              onAdoptRun={c.handleAdoptCompareRun}
            />
          </Suspense>
        ) : (
          <ChatMessageList
            messages={c.visibleMessages}
            sending={c.isCurrentSending}
            streamingToolName={c.currentStreamingToolName}
            mode={c.mode}
            supportsEditAndRegenerate={capabilities.supportsEditAndRegenerate}
            supportsQuickPrompts={capabilities.supportsWorkspaceMentions}
            emptyStateNode={welcomeNode}
            onQuickPrompt={(p, m) => {
              if (composerDisabled) {
                message.warning('当前通道尚未就绪');
                return;
              }
              void c.sendMessage(p, m);
            }}
            onResendUser={(p, m) => void c.sendMessage(p, m, true)}
            onEditAndResend={c.handleEditAndResend}
            onRegenerateAssistant={c.handleRegenerateAssistant}
            onDeleteMessage={c.handleDeleteMessage}
            onApproveTool={(msgId, approval, ok) => void c.handleApproveTool(msgId, approval, ok)}
            onApproveModeUpgrade={(origPrompt) => {
              c.setMode('agent');
              void c.sendMessage(origPrompt, 'agent', true);
            }}
          />
        )}

        <ChatComposer
          value={c.inputText}
          onChange={c.setInputText}
          sending={c.isCurrentSending}
          disabled={composerDisabled}
          onSubmit={(msg, overrideMode) => {
            if (composerDisabled) {
              message.warning('当前通道尚未就绪');
              return;
            }
            if (c.compareMode && capabilities.supportsCompareView) {
              void c.runCompareMessage(msg);
            } else {
              void c.sendMessage(msg, overrideMode);
            }
          }}
          onCancel={c.handleStopSending}
          onNewChat={c.startNewSession}
          mentionFiles={c.mentionFiles}
          mentionTasks={c.mentionTasks}
          onToggleFile={c.toggleWorkspaceFile}
          onToggleTask={c.toggleWorkspaceTask}
          onClearMentions={() => {
            c.setMentionFiles([]);
            c.setMentionTasks([]);
          }}
          wsFiles={c.wsFiles}
          wsTasks={c.wsTasks}
          loadingFiles={c.loadingFiles}
          fileSearchQuery={c.fileInput}
          onFileSearchChange={c.setFileInput}
          onInlineAtQueryChange={c.setInlineAtQuery}
          workspaces={c.workspaces}
          workspace={c.workspace}
          onChangeWorkspace={c.handleWorkspaceChange}
          models={c.compareMode ? c.compareModelOptions : c.models}
          selectedModel={c.selectedModel}
          onChangeModel={c.setSelectedModel}
          compareMode={c.compareMode}
          compareModels={c.compareModels}
          onChangeCompareModels={c.setCompareModels}
          magpieEnabled={c.magpieEnabled}
          refreshingModels={c.refreshingModels}
          onRefreshModels={() => void c.loadProviders()}
          onManageWorkspaces={() => navigate('folders')}
          onOpenMagpieSettings={() => navigate('plugin', { id: 'magpie-gateway' })}
          bots={c.bots}
          selectedBotId={c.selectedBotId}
          onChangeBot={c.handleBotChange}
          loadingBots={c.loadingBots}
          onRefreshBots={() => void c.loadBots()}
          onManageBots={onOpenBotSection}
          onRunBotPrompt={c.handleRunBotPrompt}
          pendingQueue={capabilities.supportsPendingPromptQueue ? c.pendingQueue : []}
          onEnqueuePrompt={(text) => {
            if (!capabilities.supportsPendingPromptQueue) return;
            c.setPendingQueue((prev) => [
              ...prev,
              { id: `q_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`, text },
            ]);
          }}
          onRemovePending={(id) =>
            c.setPendingQueue((prev) => prev.filter((item) => item.id !== id))
          }
          onClearPending={() => c.setPendingQueue([])}
          activeChatId={
            capabilities.persistsLocally
              ? c.store.activeSessionId
              : `ext:${bridge.activeExtTabKey || 'default'}`
          }
          sessionTotalTokens={c.sessionStats.totalTokens}
          topSlot={<DirectExtComposerBar capabilities={capabilities} bridge={bridge} />}
          toolbarSlot={
            !(c.compareMode && capabilities.supportsCompareView) ? (
              <HubModelSelector
                compact
                placement="topLeft"
                aiChatEnabled={aiChatEnabled}
                geminiWebEnabled={geminiWebEnabled}
                activeTransportKind={c.activeTransportKind}
                magpieEnabled={c.magpieEnabled}
                magpieModels={c.models}
                selectedMagpieModel={c.selectedModel}
                refreshingMagpie={c.refreshingModels}
                onRefreshMagpie={() => void c.loadProviders()}
                onPickMagpieModel={onPickMagpieModel}
                bridge={bridge}
                onPickSidecarModel={onPickSidecarModel}
                onPickExtTab={onPickExtTab}
              />
            ) : undefined
          }
          hideWorkspaceControls={!capabilities.supportsWorkspaceMentions}
          hideModelSelector={!(c.compareMode && capabilities.supportsCompareView)}
          hideMentions={!capabilities.supportsWorkspaceMentions}
          hidePendingQueue={!capabilities.supportsPendingPromptQueue}
          placeholderOverride={composerPlaceholder}
          onExternalAttachFiles={
            capabilities.supportsAttachments ? bridge.handleAddAttachments : undefined
          }
        />
      </div>

      {showToolboxPanel && !isMobile && rightPanelOpen && (
        <aside className={styles.rightToolsCol}>
          <Suspense fallback={<ListSkeleton rows={4} />}>
            <ChatToolsPanel
              mode={c.mode}
              compareMode={c.compareMode}
              supportsAskAgentMode={capabilities.supportsAskAgentMode}
              supportsCompareView={capabilities.supportsCompareView}
              supportsMcpToolsPanel={capabilities.supportsMcpToolsPanel}
              onChangeModeView={handleChangeModeView}
              workspaceObj={c.currentWorkspaceObj}
              mentionFiles={c.mentionFiles}
              mentionTasks={c.mentionTasks}
              onToggleFile={c.toggleWorkspaceFile}
              onRemoveFile={(f) => c.setMentionFiles((p) => p.filter((x) => x !== f))}
              onRemoveTask={(t) => c.setMentionTasks((p) => p.filter((x) => x !== t))}
              onClearMentions={() => {
                c.setMentionFiles([]);
                c.setMentionTasks([]);
              }}
              toolCallCounts={c.toolCallCounts}
              sessionStats={c.sessionStats}
              cliProviders={c.cliProviders}
              onNavigate={(page, navParams) => navigate(page, navParams)}
            />
          </Suspense>
        </aside>
      )}

      {showToolboxPanel && isMobile && (
        <Drawer
          title="工具箱"
          open={rightPanelOpen}
          onClose={onCloseRightPanel}
          placement="right"
          width={316}
        >
          <Suspense fallback={<ListSkeleton rows={4} />}>
            <ChatToolsPanel
              mode={c.mode}
              compareMode={c.compareMode}
              supportsAskAgentMode={capabilities.supportsAskAgentMode}
              supportsCompareView={capabilities.supportsCompareView}
              supportsMcpToolsPanel={capabilities.supportsMcpToolsPanel}
              onChangeModeView={handleChangeModeView}
              workspaceObj={c.currentWorkspaceObj}
              mentionFiles={c.mentionFiles}
              mentionTasks={c.mentionTasks}
              onToggleFile={c.toggleWorkspaceFile}
              onRemoveFile={(f) => c.setMentionFiles((p) => p.filter((x) => x !== f))}
              onRemoveTask={(t) => c.setMentionTasks((p) => p.filter((x) => x !== t))}
              onClearMentions={() => {
                c.setMentionFiles([]);
                c.setMentionTasks([]);
              }}
              toolCallCounts={c.toolCallCounts}
              sessionStats={c.sessionStats}
              cliProviders={c.cliProviders}
              onNavigate={(page, navParams) => {
                onCloseRightPanel();
                navigate(page, navParams);
              }}
            />
          </Suspense>
        </Drawer>
      )}
    </div>
  );
}
