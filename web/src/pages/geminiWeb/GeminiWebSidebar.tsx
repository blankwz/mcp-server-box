import { useEffect, useState } from 'react';
import { Button, Popconfirm, Tooltip } from 'antd';
import {
  DeleteOutlined,
  DownOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  RightOutlined,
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
import pageStyles from '../GeminiWebPage.module.css';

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
  // Extension mode: sessions grouped by Chrome tab_id
  webSessionsByTab: Record<number, WebSidebarSessionItem[]>;
  loadingTabId: number | null;
  activeWebSessionId: string;
  onRefreshWebSessionsForTab: (tabId: number) => void;
  onSelectWebSessionForTab: (tabId: number, session: WebSidebarSessionItem) => void;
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
  activeExtTabId: number | null;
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
  webSessionsByTab,
  loadingTabId,
  activeWebSessionId,
  onRefreshWebSessionsForTab,
  onSelectWebSessionForTab,
  sidecarThreads,
  activeThreadId,
  onSelectSidecarThread,
  onDeleteSidecarThread,
  onOpenConnModal,
  onCreateNewThread,
  onStartSidecar,
  extTabs,
  selectedExtTabId,
  activeExtTabId,
  onSelectExtTab,
  accounts,
  selectedAccountId,
  onSelectAccount,
  gems,
  chatModel,
  onSelectGem,
}: GeminiWebSidebarProps) {
  const [expandedTabs, setExpandedTabs] = useState<Record<number, boolean>>({});

  // Default: expand the active tab (and if only 1 tab exists, keep it expanded unless user explicitly collapsed it)
  useEffect(() => {
    if (extTabs.length === 0) return;
    setExpandedTabs((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const tab of extTabs) {
        if (next[tab.tab_id] === undefined) {
          next[tab.tab_id] = extTabs.length === 1 || tab.tab_id === activeExtTabId;
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [extTabs, activeExtTabId]);

  const toggleTabGroup = (tabId: number) => {
    const willExpand = !expandedTabs[tabId];
    setExpandedTabs((prev) => ({ ...prev, [tabId]: willExpand }));
    if (extTabs.length > 1) {
      onSelectExtTab(tabId);
    }
    if (willExpand && !webSessionsByTab[tabId]) {
      onRefreshWebSessionsForTab(tabId);
    }
  };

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
          <Tooltip
            title={
              isExtMode
                ? '打开 Chrome 插件配对 Token 与扩展安装向导'
                : '打开 Go 边车账号导入与引擎管理窗口'
            }
          >
            <Button size="small" type="link" onClick={onOpenConnModal}>
              {isExtMode ? '配对' : '管理'}
            </Button>
          </Tooltip>
        </div>
        <Tooltip
          title={
            isExtMode
              ? '在当前选中的 Chrome 标签页中点击「新对话」，开启一段新的空白上下文'
              : '新建一个本地会话线程'
          }
        >
          <Button
            size="small"
            type="primary"
            icon={<PlusOutlined />}
            loading={actionBusy}
            disabled={loadingTabId !== null}
            onClick={onCreateNewThread}
          >
            新建会话
          </Button>
        </Tooltip>
        {!isExtMode && !status?.reachable && status?.installed && (
          <Tooltip title="启动本地 Go 边车进程以通过 Cookie 协议代理请求">
            <Button
              size="small"
              icon={<PlayCircleOutlined />}
              loading={actionBusy}
              onClick={onStartSidecar}
            >
              启动本地边车
            </Button>
          </Tooltip>
        )}
      </div>

      <div className={botStyles.channelList}>
        {isExtMode ? (
          <>
            <div className="mb-row-between">
              <span className={botStyles.channelMeta}>
                标签与会话 ({extTabs.length})
              </span>
            </div>

            {extTabs.length === 0 ? (
              <div className={botStyles.channelMeta}>
                {status?.extension_connected
                  ? '插件已连接，请在 Chrome 中打开 gemini.google.com 标签页'
                  : '连接 Chrome 扩展后，此处按标签页分组展示真实网页会话'}
              </div>
            ) : (
              <>
                {extTabs.length > 1 && (
                  <Tooltip title="每次发送自动优先路由到当前空闲的 Chrome 标签页">
                    <button
                      type="button"
                      className={`${botStyles.channelItem} ${
                        selectedExtTabId === null ? botStyles.channelItemActive : ''
                      }`}
                      onClick={() => onSelectExtTab(null)}
                    >
                      <div className={botStyles.channelMain}>
                        <span className={botStyles.channelName}>自动调度（空闲优先）</span>
                        <span className={botStyles.channelMeta}>
                          共 {extTabs.length} 个在线标签页，空闲优先分配
                        </span>
                      </div>
                    </button>
                  </Tooltip>
                )}

                {extTabs.map((tab) => {
                  const isTabActive =
                    extTabs.length === 1
                      ? true
                      : selectedExtTabId === tab.tab_id ||
                        (selectedExtTabId === null && activeExtTabId === tab.tab_id);
                  const isExpanded = Boolean(expandedTabs[tab.tab_id]);
                  const tabSessions = webSessionsByTab[tab.tab_id] || [];
                  const isTabLoading = loadingTabId === tab.tab_id;
                  const queueDepth = tab.queue_depth || 0;

                  return (
                    <div
                      key={tab.tab_id}
                      className={`${pageStyles.tabGroupCard} ${
                        isTabActive ? pageStyles.tabGroupCardActive : ''
                      }`}
                    >
                      <div
                        className={pageStyles.tabGroupHeader}
                        onClick={() => toggleTabGroup(tab.tab_id)}
                      >
                        <Tooltip title={isExpanded ? '收起该标签页下的会话列表' : '展开该标签页下的会话列表'}>
                          <span className={pageStyles.tabGroupToggle}>
                            {isExpanded ? <DownOutlined /> : <RightOutlined />}
                          </span>
                        </Tooltip>
                        <div className={botStyles.channelMain}>
                          <span className={botStyles.channelName} title={tab.title || 'Gemini'}>
                            #{tab.tab_id} {tab.title || 'Gemini'}
                          </span>
                          <span className={botStyles.channelMeta}>
                            {tab.site_id && tab.site_id !== 'gemini' ? `[${tab.site_id}] ` : ''}
                            {tab.model || 'gemini-web'} · {tabSessions.length} 会话
                          </span>
                        </div>
                        <div className={botStyles.sidebarBadgeGroup}>
                          {queueDepth > 0 && (
                            <Tooltip title={`该标签页当前有 ${queueDepth} 个排队动作待执行`}>
                              <span className={pageStyles.queueBadge}>队列 {queueDepth}</span>
                            </Tooltip>
                          )}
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
                          <Tooltip title="从该 Chrome 标签页左侧边栏实时同步真实会话列表">
                            <Button
                              size="small"
                              type="text"
                              icon={<SyncOutlined spin={isTabLoading} />}
                              disabled={!status?.reachable || (chatBusy && !isTabActive)}
                              onClick={(e) => {
                                e.stopPropagation();
                                setExpandedTabs((prev) => ({ ...prev, [tab.tab_id]: true }));
                                onRefreshWebSessionsForTab(tab.tab_id);
                              }}
                            />
                          </Tooltip>
                        </div>
                      </div>

                      {isExpanded && (
                        <div className={pageStyles.tabGroupSessions}>
                          {tabSessions.length === 0 ? (
                            <div className={pageStyles.tabGroupEmpty}>
                              {isTabLoading
                                ? '正在从 Chrome 侧边栏读取会话…'
                                : '暂无已读取会话，点击右侧刷新同步'}
                            </div>
                          ) : (
                            tabSessions.map((sess) => {
                              const isCurrentSession =
                                isTabActive &&
                                (activeWebSessionId !== ''
                                  ? sess.id === activeWebSessionId
                                  : sess.active);
                              return (
                                <button
                                  key={`${tab.tab_id}_${sess.id}`}
                                  type="button"
                                  disabled={loadingTabId !== null}
                                  className={`${botStyles.channelItem} ${
                                    isCurrentSession ? botStyles.channelItemActive : ''
                                  }`}
                                  onClick={() => onSelectWebSessionForTab(tab.tab_id, sess)}
                                >
                                  <div className={botStyles.channelMain}>
                                    <span className={botStyles.channelName} title={sess.title}>
                                      {sess.title}
                                    </span>
                                    <span className={botStyles.channelMeta}>
                                      {isCurrentSession ? '当前会话' : sess.id.slice(0, 12)}
                                    </span>
                                  </div>
                                </button>
                              );
                            })
                          )}
                        </div>
                      )}
                    </div>
                  );
                })}
              </>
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
                      <Tooltip title="删除此本地历史会话记录">
                        <Button
                          size="small"
                          type="text"
                          danger
                          icon={<DeleteOutlined />}
                          onClick={(e) => e.stopPropagation()}
                        />
                      </Tooltip>
                    </Popconfirm>
                  )}
                </div>
              );
            })}

            <div className={botStyles.sidebarHeader}>
              <span className={botStyles.channelMeta}>
                目标账号与 Gem ({accounts.length})
              </span>
            </div>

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
