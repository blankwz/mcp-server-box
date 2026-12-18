import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Input, Modal } from 'antd';
import type { InputRef } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  CheckSquareOutlined,
  CloudServerOutlined,
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  FolderOutlined,
  GlobalOutlined,
  HomeOutlined,
  InfoCircleOutlined,
  MessageOutlined,
  MobileOutlined,
  MoonOutlined,
  RobotOutlined,
  SafetyOutlined,
  SearchOutlined,
  SettingOutlined,
  SunOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../api';
import { useThemeMode } from '../theme/ThemeContext';
import { useNavigation } from '../utils/navigation';

interface CommandItem {
  id: string;
  group: string;
  label: string;
  hint?: string;
  keywords?: string;
  icon: React.ReactNode;
  action: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({ open, onClose }) => {
  const { navigate } = useNavigation();
  const { resolved, setMode } = useThemeMode();
  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const inputRef = useRef<InputRef>(null);

  useEffect(() => {
    if (!open) {
      setQuery('');
      setActiveIdx(0);
      return;
    }
    window.setTimeout(() => inputRef.current?.focus(), 40);
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => setWorkspaces(list || []))
      .catch(() => {});
  }, [open]);

  const items = useMemo<CommandItem[]>(() => {
    const go = (target: string, params?: Record<string, string | undefined>) => () => {
      onClose();
      navigate(target, params);
    };

    const base: CommandItem[] = [
      { id: 'nav-home', group: '页面', label: '首页', hint: '全局总览', icon: <HomeOutlined />, action: go('home') },
      { id: 'nav-chat', group: '页面', label: 'AI 聊天', hint: 'Ask/Agent 双模式与审批门', keywords: 'chat ask agent motty magpie ai', icon: <RobotOutlined />, action: go('chat') },
      { id: 'nav-tasks', group: '页面', label: '项目任务', hint: '跨项目看板', keywords: 'kanban todo markdown task', icon: <CheckSquareOutlined />, action: go('tasks') },
      { id: 'nav-sessions', group: '页面', label: '会话与用量', hint: 'MCP 会话与 Magpie Token/命中率', keywords: 'session token cache hit magpie usage', icon: <MessageOutlined />, action: go('sessions') },
      { id: 'nav-folders', group: '页面', label: '项目文件夹', hint: '工作空间与权限', keywords: 'workspace project', icon: <FolderOutlined />, action: go('folders') },
      { id: 'nav-connections', group: '页面', label: '连接 AI', hint: 'Token 与 OAuth', keywords: 'token oauth gemini claude cursor', icon: <ThunderboltOutlined />, action: go('connections') },
      { id: 'nav-policies', group: '页面', label: '权限方案', hint: '工具开关与命令白名单', keywords: 'policy tools skill mcp', icon: <SafetyOutlined />, action: go('policies') },
      { id: 'nav-activity', group: '页面', label: '活动记录', hint: '审计与文件回滚', keywords: 'audit log rollback diff', icon: <UnorderedListOutlined />, action: go('activity') },
      { id: 'act-connect', group: '快捷操作', label: '连接新的 AI', hint: '打开配置向导', keywords: 'new token add ai', icon: <ThunderboltOutlined />, action: go('connections', { action: 'new' }) },
      { id: 'act-undo', group: '快捷操作', label: '查看可撤销的文件改动', hint: '跳转活动记录', keywords: 'undo rollback snapshot', icon: <UnorderedListOutlined />, action: go('activity', { filter: 'undoable' }) },
      { id: 'act-blocked', group: '快捷操作', label: '查看被拦下的操作', hint: '排查权限拦截', keywords: 'blocked denied error', icon: <SafetyOutlined />, action: go('activity', { filter: 'blocked' }) },
      {
        id: 'act-theme',
        group: '快捷操作',
        label: resolved === 'dark' ? '切换到亮色模式' : '切换到暗色模式',
        hint: '外观主题',
        keywords: 'theme dark light',
        icon: resolved === 'dark' ? <SunOutlined /> : <MoonOutlined />,
        action: () => {
          setMode(resolved === 'dark' ? 'light' : 'dark');
          onClose();
        },
      },
      { id: 'act-theme-sys', group: '快捷操作', label: '主题跟随系统', hint: '自动适配', keywords: 'system auto theme', icon: <DesktopOutlined />, action: () => { setMode('system'); onClose(); } },
    ];

    const wsItems: CommandItem[] = workspaces.map((ws) => ({
      id: `ws-${ws.name}`,
      group: '项目文件夹',
      label: ws.name,
      hint: ws.permission === 'RW' ? '可修改 · 进入待办' : '只读 · 进入待办',
      keywords: [ws.path, ws.description || '', ...(ws.aliases || [])].join(' '),
      icon: <FolderOutlined />,
      action: go('folders', { folder: ws.name, tab: 'tasks' }),
    }));

    const settingsItems: CommandItem[] = [
      { id: 'set-tunnel', group: '系统设置', label: '内网穿透', icon: <GlobalOutlined />, action: go('settings', { tab: 'tunnel' }) },
      { id: 'set-magpie', group: '系统设置', label: 'Magpie 网关', keywords: 'magpie model gateway llm', icon: <CloudServerOutlined />, action: go('settings', { tab: 'magpie' }) },
      { id: 'set-phrases', group: '系统设置', label: '常用短语', icon: <CopyOutlined />, action: go('settings', { tab: 'quick_phrases' }) },
      { id: 'set-identity', group: '系统设置', label: 'MCP 名称与图标', icon: <AppstoreOutlined />, action: go('settings', { tab: 'mcp_identity' }) },
      { id: 'set-account', group: '系统设置', label: '账号与密码', icon: <UserOutlined />, action: go('settings', { tab: 'account' }) },
      { id: 'set-network', group: '系统设置', label: '服务地址', icon: <ApiOutlined />, action: go('settings', { tab: 'network' }) },
      { id: 'set-mobile', group: '系统设置', label: '移动端', icon: <MobileOutlined />, action: go('settings', { tab: 'mobile_security' }) },
      { id: 'set-about', group: '系统设置', label: '关于', icon: <InfoCircleOutlined />, action: go('settings', { tab: 'about' }) },
      { id: 'set-purge', group: '系统设置', label: '清理记录', icon: <DeleteOutlined />, action: go('settings', { tab: 'purge' }) },
    ];

    return [...base, ...wsItems, ...settingsItems];
  }, [workspaces, resolved, setMode, navigate, onClose]);

  const filtered = useMemo(() => {
    const kw = query.trim().toLowerCase();
    if (!kw) return items;
    return items.filter(
      (it) =>
        it.label.toLowerCase().includes(kw) ||
        (it.hint || '').toLowerCase().includes(kw) ||
        (it.group || '').toLowerCase().includes(kw) ||
        (it.keywords || '').toLowerCase().includes(kw)
    );
  }, [items, query]);

  useEffect(() => {
    setActiveIdx(0);
  }, [query]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIdx((idx) => (filtered.length ? (idx + 1) % filtered.length : 0));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIdx((idx) => (filtered.length ? (idx - 1 + filtered.length) % filtered.length : 0));
    } else if (e.key === 'Enter' && filtered[activeIdx]) {
      e.preventDefault();
      filtered[activeIdx].action();
    }
  };

  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      closable={false}
      width={540}
      styles={{ body: { padding: 0 } }}
      className="cmd-palette-modal"
    >
      <div className="cmd-palette-input-wrap">
        <SearchOutlined style={{ color: 'var(--text-tertiary)', fontSize: 15 }} />
        <Input
          ref={inputRef}
          variant="borderless"
          placeholder="搜索页面、项目文件夹或快捷操作..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleKeyDown}
          aria-label="快速跳转搜索"
        />
        <kbd className="cmd-kbd">Esc</kbd>
      </div>
      <div className="cmd-palette-list" role="listbox" aria-label="跳转结果">
        {filtered.length === 0 ? (
          <div className="cmd-palette-empty">没有找到匹配「{query}」的项目</div>
        ) : (
          filtered.map((item, idx) => {
            const showGroup = idx === 0 || filtered[idx - 1].group !== item.group;
            const active = idx === activeIdx;
            return (
              <React.Fragment key={item.id}>
                {showGroup && <div className="cmd-palette-group">{item.group}</div>}
                <button
                  type="button"
                  role="option"
                  aria-selected={active}
                  className={`cmd-palette-item${active ? ' active' : ''}`}
                  onMouseEnter={() => setActiveIdx(idx)}
                  onClick={item.action}
                >
                  <span className="cmd-palette-item-icon">{item.icon}</span>
                  <span className="cmd-palette-item-label">{item.label}</span>
                  {item.hint && <span className="cmd-palette-item-hint">{item.hint}</span>}
                </button>
              </React.Fragment>
            );
          })
        )}
      </div>
      <div className="cmd-palette-footer">
        <span><kbd className="cmd-kbd">↑↓</kbd> 选择</span>
        <span><kbd className="cmd-kbd">Enter</kbd> 打开</span>
        <span><kbd className="cmd-kbd">Esc</kbd> 关闭</span>
      </div>
    </Modal>
  );
};
