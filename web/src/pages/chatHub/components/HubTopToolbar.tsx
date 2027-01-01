import {
  Button,
  Dropdown,
  Modal,
  Select,
  Space,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownloadOutlined,
  EllipsisOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  StopOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { StatusChip } from '../../../components/ui';
import { useNavigation } from '../../../utils/navigation';
import type { ChatHubSection } from '../../../utils/chatHubPluginsMeta';
import {
  exportSessionMarkdown,
  fmtTokens,
  triggerTextDownload,
  type ChatTurnMessage,
} from '../../chat/chatTypes';
import type { BotFactoryController } from '../hooks/useBotFactoryController';
import type { DirectChatController } from '../hooks/useDirectChatController';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import { HubRouteIconDock, type HubRouteIconDockProps } from './HubRouteIconDock';
import styles from '../chatHub.module.css';

export interface HubTopToolbarProps {
  isMobile: boolean;
  section: ChatHubSection;
  leftSidebarOpen: boolean;
  onToggleLeftSidebar: () => void;
  rightPanelOpen: boolean;
  onToggleRightPanel: () => void;
  directController: DirectChatController;
  bridge: GeminiBridgeRuntime;
  botController: BotFactoryController;
  routeDockProps: Omit<HubRouteIconDockProps, 'variant'>;
}

export function HubTopToolbar({
  isMobile,
  section,
  leftSidebarOpen,
  onToggleLeftSidebar,
  rightPanelOpen,
  onToggleRightPanel,
  directController: c,
  bridge,
  botController: bot,
  routeDockProps,
}: HubTopToolbarProps) {
  const { navigate } = useNavigation();
  const { capabilities } = c;

  const activeSessionTitle =
    c.activeTransportKind === 'gemini-ext'
      ? bridge.activeWebSessionTitle || 'Chrome 扩展会话'
      : c.store.activeSession?.title || 'AI 对话记录';

  const selectedAccountHealth = bot.selectedAccount
    ? bot.computeAccountHealth(bot.selectedAccount)
    : null;

  const hasVisibleMessages = section === 'direct' && c.visibleMessages.length > 0;
  const showToolboxBtn =
    section === 'direct' && (capabilities.supportsMcpToolsPanel || capabilities.supportsCompareView);

  const toolboxLabel = c.compareMode
    ? '工具箱 · 对比'
    : capabilities.supportsAskAgentMode && c.mode === 'ask'
      ? '工具箱 · 纯问答'
      : '工具箱';

  return (
    <div className={styles.topToolbar}>
      <div className={styles.topToolbarGroup}>
        <Tooltip title={leftSidebarOpen ? '收起左栏' : '展开左栏'}>
          <Button
            size="small"
            type="text"
            icon={leftSidebarOpen ? <MenuFoldOutlined /> : <MenuUnfoldOutlined />}
            onClick={onToggleLeftSidebar}
            aria-label={leftSidebarOpen ? '收起左栏' : '展开左栏'}
          />
        </Tooltip>

        {/* Compact 4-icon Route Dock: hover shows mini node-flow tooltip, click opens full diagram & settings */}
        <HubRouteIconDock {...routeDockProps} variant="toolbar" />

        {section === 'direct' ? (
          !capabilities.supportsMcpToolsPanel && (
            <Space size={4}>
              {capabilities.supportsBrowserTabAndHistory && (
                <>
                  <Tooltip title="从当前 Chrome 标签页拉取网页最新消息">
                    <Button
                      size="small"
                      icon={<SyncOutlined />}
                      loading={bridge.actionBusy}
                      disabled={!bridge.activeExtTab}
                      onClick={() => void bridge.extSessions.handlePullWebMessages()}
                    >
                      {isMobile ? '' : '同步消息'}
                    </Button>
                  </Tooltip>
                  {bridge.activeExtTab?.busy && (
                    <Tooltip title="远程中止当前 Chrome 标签页生成">
                      <Button
                        size="small"
                        danger
                        icon={<StopOutlined />}
                        onClick={() =>
                          void bridge.extSessions.handleExtTabAction(
                            bridge.activeExtTabKey || '',
                            'stop'
                          )
                        }
                      />
                    </Tooltip>
                  )}
                </>
              )}
              <Tooltip title="打开独立「Web 桥接 · To-API」控制台，查看/复制 OpenAI v1 地址、API Key 及引擎设置">
                <Button
                  size="small"
                  icon={<ApiOutlined />}
                  onClick={() => navigate('plugin', { id: 'gemini-web-console', tab: 'to-api' })}
                >
                  {isMobile ? '' : 'To-API'}
                </Button>
              </Tooltip>
            </Space>
          )
        ) : (
          <>
            <RobotOutlined className="mb-accent" />
            <Select
              size="small"
              className={styles.botAccountSelect}
              placeholder="选择已授权 AI 账号"
              value={bot.selectedAccountKey || undefined}
              onChange={(val) => bot.setSelectedAccountKey(val)}
              options={bot.accounts.map((a) => ({
                value: a.key,
                label: `${a.name} (${a.appName})`,
              }))}
            />
            {selectedAccountHealth && (
              <StatusChip tone={selectedAccountHealth.tone} dot>
                {selectedAccountHealth.label}
              </StatusChip>
            )}
            <Button
              size="small"
              icon={<SafetyCertificateOutlined />}
              loading={bot.verifying}
              onClick={() => void bot.handleVerifyNow()}
            >
              检测连接
            </Button>
          </>
        )}
      </div>

      {/* Right group: strictly Toolbox + session-only overflow menu */}
      <div className={styles.topToolbarGroup}>
        {section === 'direct' && c.sessionStats.totalTokens > 0 && (
          <Tooltip title="当前对话累计消耗（点击前往会话与用量详情）">
            <Tag
              color="geekblue"
              icon={<ThunderboltOutlined />}
              onClick={() => navigate('sessions')}
            >
              {fmtTokens(c.sessionStats.totalTokens)} tok
            </Tag>
          </Tooltip>
        )}

        {showToolboxBtn && (
          <Tooltip title={rightPanelOpen ? '收起工具箱' : '切换对话模式、浏览文件树与查看工具用量'}>
            <Button
              size="small"
              type={rightPanelOpen ? 'primary' : 'default'}
              ghost={rightPanelOpen}
              icon={<AppstoreOutlined />}
              onClick={onToggleRightPanel}
            >
              {isMobile ? '' : toolboxLabel}
            </Button>
          </Tooltip>
        )}

        {/* Session-only export/clear menu: hidden when current conversation is empty */}
        {hasVisibleMessages && (
          <Dropdown
            menu={{
              items: [
                { key: 'copy-md', label: '复制全文 Markdown', icon: <CopyOutlined /> },
                { key: 'dl-md', label: '导出 .md 文件', icon: <DownloadOutlined /> },
                { key: 'dl-json', label: '导出 .json 记录', icon: <DownloadOutlined /> },
                { type: 'divider' as const },
                {
                  key: 'clear',
                  label: '清空当前对话',
                  icon: <DeleteOutlined />,
                  danger: true,
                },
              ],
              onClick: ({ key }) => {
                if (key === 'clear') {
                  Modal.confirm({
                    title: '清空当前对话并开启新会话？',
                    okText: '确认清空',
                    okType: 'danger',
                    cancelText: '取消',
                    onOk: () => {
                      if (c.activeTransportKind === 'gemini-ext') {
                        bridge.clearExtMessages();
                      } else {
                        c.startNewSession();
                      }
                    },
                  });
                  return;
                }
                const exportableMsgs = c.visibleMessages
                  .filter((m) => m.role !== 'system')
                  .map((m) => ({
                    ...m,
                    role: m.role === 'user' ? 'user' : 'assistant',
                    reasoning: m.reasoning ?? undefined,
                  })) as ChatTurnMessage[];
                const md = exportSessionMarkdown({
                  title: activeSessionTitle,
                  workspace: c.workspace,
                  model: c.selectedModel || bridge.sidecarModel || '',
                  messages: exportableMsgs,
                });
                const safeName =
                  activeSessionTitle.replace(/[\\/:*?"<>|]+/g, '_').slice(0, 32) || 'chat';
                if (key === 'copy-md') {
                  void navigator.clipboard?.writeText(md);
                  message.success(`已复制当前对话 Markdown（${exportableMsgs.length} 条消息）`);
                } else if (key === 'dl-md') {
                  triggerTextDownload(`${safeName}.md`, md);
                } else if (key === 'dl-json') {
                  triggerTextDownload(
                    `${safeName}.json`,
                    JSON.stringify(
                      { title: activeSessionTitle, messages: c.visibleMessages },
                      null,
                      2
                    ),
                    'application/json;charset=utf-8'
                  );
                }
              },
            }}
          >
            <Tooltip title="当前对话导出与清空">
              <Button size="small" type="text" icon={<EllipsisOutlined />} aria-label="当前对话操作" />
            </Tooltip>
          </Dropdown>
        )}
      </div>
    </div>
  );
}
