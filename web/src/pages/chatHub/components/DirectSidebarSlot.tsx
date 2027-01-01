import { useMemo, useState } from 'react';
import { Conversations } from '@ant-design/x';
import type { Conversation } from '@ant-design/x/es/conversations';
import { Button, Input, Modal, Popconfirm, Tag } from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  EditOutlined,
  PlusOutlined,
  PushpinFilled,
  PushpinOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import { exportSessionMarkdown, triggerTextDownload, type ChatTurnMessage } from '../../chat/chatTypes';
import { GeminiWebSidebar } from '../../geminiWeb/GeminiWebSidebar';
import type {
  DirectTransportKind,
  TransportCapabilities,
  UnifiedDirectSession,
} from '../hubTypes';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import styles from '../chatHub.module.css';

export interface DirectSidebarSlotProps {
  activeTransportKind: DirectTransportKind;
  capabilities: TransportCapabilities;
  sessions: UnifiedDirectSession[];
  activeSessionId: string;
  streamingBySession: Record<string, boolean>;
  onNewSession: () => void;
  onSelectSession: (session: UnifiedDirectSession) => void;
  onDeleteSession: (id: string) => void;
  onRenameSession: (id: string, title: string) => void;
  onTogglePin: (id: string) => void;
  bridge: GeminiBridgeRuntime;
}

function getGroupLabel(session: UnifiedDirectSession): string {
  if (session.pinned) return '置顶对话';
  const dt = new Date(session.updatedAt);
  if (Number.isNaN(dt.getTime())) return '更早';
  const now = new Date();
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const yesterdayStart = todayStart - 86_400_000;
  const ts = dt.getTime();
  if (ts >= todayStart) return '今天';
  if (ts >= yesterdayStart) return '昨天';
  return '更早';
}

export function DirectSidebarSlot({
  activeTransportKind,
  capabilities,
  sessions,
  activeSessionId,
  streamingBySession,
  onNewSession,
  onSelectSession,
  onDeleteSession,
  onRenameSession,
  onTogglePin,
  bridge,
}: DirectSidebarSlotProps) {
  const [searchQuery, setSearchQuery] = useState('');
  const [renameTarget, setRenameTarget] = useState<UnifiedDirectSession | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const kw = searchQuery.trim().toLowerCase();
    const list = kw
      ? sessions.filter(
          (s) =>
            s.title.toLowerCase().includes(kw) ||
            (s.workspace || '').toLowerCase().includes(kw) ||
            (s.model || '').toLowerCase().includes(kw)
        )
      : sessions;
    return [...list].sort((a, b) => {
      if (Boolean(a.pinned) !== Boolean(b.pinned)) return a.pinned ? -1 : 1;
      return b.updatedAt.localeCompare(a.updatedAt);
    });
  }, [sessions, searchQuery]);

  const sessionMap = useMemo(() => {
    const m = new Map<string, UnifiedDirectSession>();
    for (const s of filtered) m.set(s.id, s);
    return m;
  }, [filtered]);

  const items = useMemo<Conversation[]>(
    () =>
      filtered.map((s) => {
        const isStreaming = Boolean(streamingBySession[s.id]);
        const isSidecar = s.transportKind === 'gemini-sidecar';
        return {
          key: s.id,
          group: getGroupLabel(s),
          icon: s.pinned ? <PushpinFilled className="mb-accent" /> : undefined,
          label: (
            <div className={styles.sessionItemLabel}>
              <span className={styles.sessionItemTitle}>{s.title}</span>
              <span className={styles.sessionItemBadges}>
                {isStreaming && <span className={styles.streamingPulse} title="正在后台生成" />}
                {isSidecar ? (
                  <Tag color="purple" className={styles.compactTag}>
                    SC
                  </Tag>
                ) : (
                  <Tag
                    color={s.mode === 'agent' ? 'purple' : 'blue'}
                    className={styles.compactTag}
                  >
                    {s.mode === 'agent' ? 'A' : 'Q'}
                  </Tag>
                )}
              </span>
            </div>
          ),
        };
      }),
    [filtered, streamingBySession]
  );

  // Browser Tab DOM projection mode: show live Tab & Web Sessions tree (never written to localStorage v2)
  if (capabilities.supportsBrowserTabAndHistory && activeTransportKind === 'gemini-ext') {
    return (
      <GeminiWebSidebar
        embedded
        isExtMode
        status={bridge.status}
        actionBusy={bridge.actionBusy}
        chatBusy={bridge.extChatBusy}
        webSessionsByTab={bridge.webSessionsByTab}
        loadingTabKey={bridge.loadingTabKey}
        activeWebSessionId={bridge.activeWebSessionId}
        onRefreshWebSessionsForTab={(tabKey) =>
          void bridge.extSessions.handleRefreshWebSessionsForTab(tabKey, false, false)
        }
        onSelectWebSessionForTab={(tabKey, sess) =>
          void bridge.extSessions.handleSelectWebSessionForTab(tabKey, sess)
        }
        sidecarThreads={[]}
        activeThreadId=""
        onSelectSidecarThread={() => {}}
        onDeleteSidecarThread={() => {}}
        onOpenConnModal={() => bridge.modals.openModal('connection')}
        onCreateNewThread={() => void bridge.extSessions.handleCreateNewThread()}
        onStartSidecar={() => void bridge.sidecarActions.handleStart()}
        extTabs={bridge.extTabs}
        selectedExtTabKey={bridge.selectedExtTabKey}
        activeExtTabKey={bridge.activeExtTabKey}
        onSelectExtTab={bridge.setSelectedExtTabKey}
        accounts={bridge.accounts}
        selectedAccountId={bridge.selectedAccountId}
        onSelectAccount={bridge.setSelectedAccountId}
        gems={bridge.gems}
        chatModel={bridge.sidecarModel}
        onSelectGem={() => {}}
      />
    );
  }

  return (
    <div className="mb-stack-8">
      <Button block type="primary" ghost icon={<PlusOutlined />} onClick={onNewSession}>
        {activeTransportKind === 'gemini-sidecar' ? '新建 Sidecar 会话' : '新建对话'}
      </Button>
      <Input
        size="small"
        allowClear
        prefix={<SearchOutlined className="mb-tertiary" />}
        placeholder="搜索对话标题 / 空间 / 模型..."
        value={searchQuery}
        onChange={(e) => setSearchQuery(e.target.value)}
      />

      {items.length === 0 ? (
        <div className="mb-text-xs mb-muted">暂无本地历史对话</div>
      ) : (
        <Conversations
          activeKey={activeSessionId}
          items={items}
          groupable
          onActiveChange={(key) => {
            const target = sessionMap.get(key);
            if (target) onSelectSession(target);
          }}
          menu={(conv) => {
            const s = sessionMap.get(conv.key);
            return {
              items: [
                {
                  key: 'pin',
                  label: s?.pinned ? '取消置顶' : '置顶对话',
                  icon: s?.pinned ? <PushpinFilled /> : <PushpinOutlined />,
                },
                { key: 'rename', label: '重命名', icon: <EditOutlined /> },
                { key: 'export', label: '导出 Markdown', icon: <DownloadOutlined /> },
                { key: 'delete', label: '删除对话', icon: <DeleteOutlined />, danger: true },
              ],
              onClick: (info) => {
                info.domEvent.stopPropagation();
                if (!s) return;
                if (info.key === 'pin') {
                  onTogglePin(s.id);
                } else if (info.key === 'rename') {
                  setRenameTarget(s);
                  setRenameDraft(s.title);
                } else if (info.key === 'export') {
                  const md = exportSessionMarkdown({
                    title: s.title,
                    workspace: s.workspace || '',
                    model: s.model || '',
                    messages: s.messages
                      .filter((m) => m.role !== 'system')
                      .map((m) => ({
                        ...m,
                        role: m.role === 'user' ? 'user' : 'assistant',
                        reasoning: m.reasoning ?? undefined,
                      })) as ChatTurnMessage[],
                  });
                  const safeName =
                    s.title.replace(/[\\/:*?"<>|]+/g, '_').slice(0, 32) || 'chat';
                  triggerTextDownload(`${safeName}.md`, md);
                } else if (info.key === 'delete') {
                  setPendingDeleteId(s.id);
                }
              },
            };
          }}
        />
      )}

      {pendingDeleteId && (
        <div className="mb-row-between">
          <span className="mb-text-xs mb-muted">确认删除选中对话？</span>
          <Popconfirm
            open
            title="删除这条本地对话记录？"
            okText="确认删除"
            cancelText="取消"
            onConfirm={() => {
              const id = pendingDeleteId;
              setPendingDeleteId(null);
              onDeleteSession(id);
            }}
            onCancel={() => setPendingDeleteId(null)}
          >
            <Button size="small" danger type="link">
              删除
            </Button>
          </Popconfirm>
        </div>
      )}

      <Modal
        title="重命名对话"
        open={Boolean(renameTarget)}
        onCancel={() => setRenameTarget(null)}
        onOk={() => {
          if (renameTarget && renameDraft.trim()) {
            onRenameSession(renameTarget.id, renameDraft.trim());
          }
          setRenameTarget(null);
        }}
        okText="保存"
        cancelText="取消"
      >
        <Input
          maxLength={60}
          showCount
          value={renameDraft}
          onChange={(e) => setRenameDraft(e.target.value)}
          onPressEnter={() => {
            if (renameTarget && renameDraft.trim()) {
              onRenameSession(renameTarget.id, renameDraft.trim());
            }
            setRenameTarget(null);
          }}
        />
      </Modal>
    </div>
  );
}
