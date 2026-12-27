import { useMemo, useState } from 'react';
import { Conversations } from '@ant-design/x';
import type { Conversation } from '@ant-design/x/es/conversations';
import { Button, Input, Modal, Popconfirm, Space, Tag } from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  EditOutlined,
  PlusOutlined,
  PushpinFilled,
  PushpinOutlined,
  SearchOutlined,
} from '@ant-design/icons';
import {
  exportSessionMarkdown,
  triggerTextDownload,
  type StoredChatSession,
} from './chatTypes';
import styles from './chatWorkspace.module.css';

export interface ChatSidebarProps {
  sessions: StoredChatSession[];
  activeChatId: string;
  searchQuery: string;
  onSearchChange: (val: string) => void;
  onNewChat: () => void;
  onSelectSession: (session: StoredChatSession) => void;
  onDeleteSession: (id: string) => void;
  onRenameSession: (id: string, title: string) => void;
  onTogglePin: (id: string) => void;
}

function getGroupLabel(session: StoredChatSession): string {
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

export function ChatSidebar({
  sessions,
  activeChatId,
  searchQuery,
  onSearchChange,
  onNewChat,
  onSelectSession,
  onDeleteSession,
  onRenameSession,
  onTogglePin,
}: ChatSidebarProps) {
  const [renameTarget, setRenameTarget] = useState<StoredChatSession | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [pendingDeleteId, setPendingDeleteId] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const kw = searchQuery.trim().toLowerCase();
    const list = kw
      ? sessions.filter(
          (s) =>
            s.title.toLowerCase().includes(kw) ||
            s.workspace.toLowerCase().includes(kw) ||
            s.model.toLowerCase().includes(kw)
        )
      : sessions;
    return [...list].sort((a, b) => {
      if (Boolean(a.pinned) !== Boolean(b.pinned)) return a.pinned ? -1 : 1;
      return b.updatedAt.localeCompare(a.updatedAt);
    });
  }, [sessions, searchQuery]);

  const items = useMemo<Conversation[]>(
    () =>
      filtered.map((s) => ({
        key: s.id,
        group: getGroupLabel(s),
        icon: s.pinned ? <PushpinFilled className="mb-accent" /> : undefined,
        label: (
          <div className="mb-row-between">
            <span className="mb-truncate">{s.title}</span>
            <Tag
              color={s.mode === 'agent' ? 'purple' : 'blue'}
              className={styles.compactTag}
            >
              {s.mode === 'agent' ? 'A' : 'Q'}
            </Tag>
          </div>
        ),
      })),
    [filtered]
  );

  const sessionMap = useMemo(() => {
    const m = new Map<string, StoredChatSession>();
    for (const s of filtered) m.set(s.id, s);
    return m;
  }, [filtered]);

  return (
    <div className="mb-stack-8">
      <Button block type="primary" ghost icon={<PlusOutlined />} onClick={onNewChat}>
        新建对话
      </Button>
      <Input
        size="small"
        allowClear
        prefix={<SearchOutlined className="mb-tertiary" />}
        placeholder="搜索对话标题 / 空间 / 模型..."
        value={searchQuery}
        onChange={(e) => onSearchChange(e.target.value)}
      />

      {items.length === 0 ? (
        <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>暂无历史对话</div>
      ) : (
        <Conversations
          activeKey={activeChatId}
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
                {
                  key: 'rename',
                  label: '重命名',
                  icon: <EditOutlined />,
                },
                {
                  key: 'export',
                  label: '导出 Markdown',
                  icon: <DownloadOutlined />,
                },
                {
                  key: 'delete',
                  label: '删除对话',
                  icon: <DeleteOutlined />,
                  danger: true,
                },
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
                  const md = exportSessionMarkdown(s);
                  const safeName = s.title.replace(/[\\/:*?"<>|]+/g, '_').slice(0, 32) || 'chat';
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
          <Space size={4}>
            <Popconfirm
              open
              title="删除这条本地对话记录？"
              okText="确认删除"
              cancelText="取消"
              onConfirm={() => {
                const targetId = pendingDeleteId;
                setPendingDeleteId(null);
                onDeleteSession(targetId);
              }}
              onCancel={() => setPendingDeleteId(null)}
            >
              <Button size="small" danger type="link">
                删除
              </Button>
            </Popconfirm>
          </Space>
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
