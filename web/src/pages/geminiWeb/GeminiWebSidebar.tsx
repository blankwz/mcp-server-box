import { Button, Popconfirm, Tooltip } from 'antd';
import {
  DeleteOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { StatusDot } from '../../components/ui';
import type {
  BridgeAccountItem,
  BridgeGemItem,
  ExtTabInfo,
  GeminiWebStatus,
} from './GeminiWebModals';
import botStyles from '../bots/BotChatroomWorkspace.module.css';

export interface WebSidebarSessionItem {
  id: string;
  title: string;
  url: string;
  active: boolean;
}

export interface LocalChatThreadSummary {
  id: string;
  title: string;
  updatedAt: string;
  messageCount: number;
}

interface GeminiWebSidebarProps {
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  actionBusy: boolean;
  chatBusy: boolean;
  // Extension mode real Web sessions
  webSessions: WebSidebarSessionItem[];
  webSessionsLoading: boolean;
  activeWebSessionId: string;
  onRefreshWebSessions: () => void;
  onSelectWebSession: (session: WebSidebarSessionItem) => void;
  // Local threads (Sidecar mode)
  sidecarThreads: LocalChatThreadSummary[];
  activeThreadId: string;
  onSelectSidecarThread: (threadId: string) => void;
  onDeleteSidecarThread: (threadId: string) => void;
  // Common actions
  onOpenConnModal: () => void;
  onCreateNewThread: () => void;
  onStartSidecar: () => void;
  // Target tabs (Extension mode)
  extTabs: ExtTabInfo[];
  selectedExtTabId: number | null;
  onSelectExtTab: (tabId: number | null) => void;
  // Target accounts & gems (Sidecar mode)
  accounts: BridgeAccountItem[];
  selectedAccountId: string;
  onSelectAccount: (accountId: string) => void;
  gems: BridgeGemItem[];
  chatModel: string;
  onSelectGem: (gem: BridgeGemItem) => void;
}

export function GeminiWebSidebar({
  isExtMode,
  status,
  actionBusy,
  chatBusy,
  webSessions,
  webSessionsLoading,
  activeWebSessionId,
  onRefreshWebSessions,
  onSelectWebSession,
  sidecarThreads,
  activeThreadId,
  onSelectSidecarThread,
  onDeleteSidecarThread,
  onOpenConnModal,
  onCreateNewThread,
  onStartSidecar,
  extTabs,
  selectedExtTabId,
  onSelectExtTab,
  accounts,
  selectedAccountId,
  onSelectAccount,
  gems,
  chatModel,
  onSelectGem,
}: GeminiWebSidebarProps) {
  return (
    <aside className={botStyles.sidebar}>
      <div className={botStyles.sidebarHeader}>
        <div className="mb-row-between">
          <div className="mb-row">
            <StatusDot
              status={status?.reachable ? 'ok' : status?.running ? 'warn' : 'idle'}
            />
            <span className={botStyles.channelName}>
              {isExtMode
                ? status?.reachable
                  ? '插件在线'
                  : status?.extension_connected
                    ? '等待标签页'
                    : '插件未连接'
                : status?.reachable
                  ? '边车在线'
                  : status?.running
                    ? '边车启动中'
                    : '边车未运行'}
            </span>
          </div>
          <Button size="small" type="link" onClick={onOpenConnModal}>
            {isExtMode ? '配对' : '管理'}
          </Button>
        </div>
        <Button
          size="small"
          type="primary"
          icon={<PlusOutlined />}
          loading={actionBusy}
          disabled={chatBusy}
          onClick={onCreateNewThread}
        >
          新建会话
        </Button>
        {!isExtMode && !status?.reachable && status?.installed && (
          <Button
            size="small"
            icon={<PlayCircleOutlined />}
            loading={actionBusy}
            onClick={onStartSidecar}
          >
            启动本地边车
          </Button>
        )}
      </div>

      <div className={botStyles.channelList}>
        {isExtMode ? (
          <>
            <div className="mb-row-between">
              <span className={botStyles.channelMeta}>
                Web 真实会话 ({webSessions.length})
              </span>
              <Tooltip title="从 Chrome 左侧边栏实时同步真实会话列表">
                <Button
                  size="small"
                  type="text"
                  icon={<SyncOutlined spin={webSessionsLoading} />}
                  disabled={!status?.reachable || chatBusy}
                  onClick={onRefreshWebSessions}
                />
              </Tooltip>
            </div>
            {webSessions.length === 0 ? (
              <div className={botStyles.channelMeta}>
                {status?.reachable
                  ? webSessionsLoading
                    ? '正在从 Chrome 侧边栏读取会话…'
                    : '暂无已读取的网页会话，点右上刷新同步'
                  : '连接 Chrome 标签页后自动同步左侧真实会话'}
              </div>
            ) : (
              webSessions.map((sess) => {
                const active =
                  activeWebSessionId !== ''
                    ? sess.id === activeWebSessionId
                    : sess.active;
                return (
                  <button
                    key={sess.id}
                    type="button"
                    disabled={chatBusy || webSessionsLoading}
                    className={`${botStyles.channelItem} ${
                      active ? botStyles.channelItemActive : ''
                    }`}
                    onClick={() => onSelectWebSession(sess)}
                  >
                    <div className={botStyles.channelMain}>
                      <span className={botStyles.channelName} title={sess.title}>
                        {sess.title}
                      </span>
                      <span className={botStyles.channelMeta}>
                        {active ? '当前会话' : sess.id.slice(0, 12)}
                      </span>
                    </div>
                  </button>
                );
              })
            )}
          </>
        ) : (
          <>
            <div className={botStyles.channelMeta}>
              本地会话 ({sidecarThreads.length})
            </div>
            {sidecarThreads.map((th) => {
              const active = th.id === activeThreadId;
              return (
                <div
                  key={th.id}
                  className={`${botStyles.channelItem} ${
                    active ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => onSelectSidecarThread(th.id)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName} title={th.title}>
                      {th.title}
                    </span>
                    <span className={botStyles.channelMeta}>
                      {th.messageCount} 条 · {th.updatedAt}
                    </span>
                  </div>
                  {sidecarThreads.length > 1 && (
                    <Popconfirm
                      title={`删除会话「${th.title}」？`}
                      okText="删除"
                      cancelText="取消"
                      onConfirm={(e) => {
                        e?.stopPropagation();
                        onDeleteSidecarThread(th.id);
                      }}
                    >
                      <Button
                        size="small"
                        type="text"
                        danger
                        icon={<DeleteOutlined />}
                        onClick={(e) => e.stopPropagation()}
                      />
                    </Popconfirm>
                  )}
                </div>
              );
            })}
          </>
        )}

        <div className={botStyles.sidebarHeader}>
          <span className={botStyles.channelMeta}>
            {isExtMode
              ? `目标 Chrome 标签页 (${extTabs.length})`
              : `目标账号与 Gem (${accounts.length})`}
          </span>
        </div>

        {isExtMode ? (
          <>
            <button
              type="button"
              className={`${botStyles.channelItem} ${
                selectedExtTabId === null ? botStyles.channelItemActive : ''
              }`}
              onClick={() => onSelectExtTab(null)}
            >
              <div className={botStyles.channelMain}>
                <span className={botStyles.channelName}>自动调度（空闲优先）</span>
                <span className={botStyles.channelMeta}>默认选择第一个空闲标签页</span>
              </div>
            </button>
            {extTabs.map((tab) => {
              const active = selectedExtTabId === tab.tab_id;
              return (
                <button
                  key={tab.tab_id}
                  type="button"
                  className={`${botStyles.channelItem} ${
                    active ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => onSelectExtTab(tab.tab_id)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName} title={tab.title || 'Gemini'}>
                      #{tab.tab_id} {tab.title || 'Gemini'}
                    </span>
                    <span className={botStyles.channelMeta}>{tab.model || 'gemini-web'}</span>
                  </div>
                  <div className={botStyles.sidebarBadgeGroup}>
                    {tab.busy ? (
                      <span className={`${botStyles.liveBadge} ${botStyles.liveBadgeRunning}`}>
                        <span className={botStyles.pulseDot} />
                        生成中
                      </span>
                    ) : (
                      <span className={`${botStyles.softBadge} ${botStyles.softBadgeCyan}`}>
                        空闲
                      </span>
                    )}
                  </div>
                </button>
              );
            })}
          </>
        ) : (
          <>
            <button
              type="button"
              className={`${botStyles.channelItem} ${
                selectedAccountId === '' ? botStyles.channelItemActive : ''
              }`}
              onClick={() => onSelectAccount('')}
            >
              <div className={botStyles.channelMain}>
                <span className={botStyles.channelName}>自动轮换（全部账号）</span>
                <span className={botStyles.channelMeta}>均衡调度所有就绪账号</span>
              </div>
            </button>
            {accounts.map((acc) => {
              const active = selectedAccountId === acc.account_id;
              const ready = acc.state === 'ready' || acc.state === 'available';
              return (
                <button
                  key={acc.account_id}
                  type="button"
                  className={`${botStyles.channelItem} ${
                    active ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => onSelectAccount(acc.account_id)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName} title={acc.email || acc.account_id}>
                      {acc.email || acc.account_id}
                    </span>
                    <span className={botStyles.channelMeta}>{acc.tier || acc.account_id}</span>
                  </div>
                  <span
                    className={`${botStyles.softBadge} ${
                      ready ? botStyles.softBadgeCyan : ''
                    }`}
                  >
                    {acc.state}
                  </span>
                </button>
              );
            })}
            {gems.map((g) => (
              <button
                key={g.id}
                type="button"
                className={`${botStyles.channelItem} ${
                  chatModel === g.id ? botStyles.channelItemActive : ''
                }`}
                onClick={() => onSelectGem(g)}
              >
                <div className={botStyles.channelMain}>
                  <span className={botStyles.channelName}>{g.display_name}</span>
                  <span className={botStyles.channelMeta}>
                    {g.kind === 'deep_research' ? 'Deep Research' : 'Gem'}
                  </span>
                </div>
              </button>
            ))}
          </>
        )}
      </div>
    </aside>
  );
}
