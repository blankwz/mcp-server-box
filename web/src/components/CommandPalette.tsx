import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Input, Modal } from 'antd';
import type { InputRef } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  BgColorsOutlined,
  CheckSquareOutlined,
  CompassOutlined,
  DeleteOutlined,
  DesktopOutlined,
  EditOutlined,
  FolderOutlined,
  HomeOutlined,
  InfoCircleOutlined,
  MessageOutlined,
  MobileOutlined,
  MoonOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  SafetyOutlined,
  SearchOutlined,
  SunOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../api';
import { useThemeMode } from '../theme/ThemeContext';
import { useNavigation } from '../utils/navigation';
import {
  BRIDGE_CONSOLE_VIRTUAL_ID,
  CHAT_HUB_VIRTUAL_ID,
  computeChatHubAvailability,
  isChatHubPlugin,
} from '../utils/chatHubPluginsMeta';
import { renderPluginIcon } from '../utils/pluginIcons';
import styles from './CommandPalette.module.css';

interface CommandItem {
  id: string;
  group: string;
  label: string;
  hint?: string;
  guardLabel?: string;
  guardTone?: 'neutral' | 'ok' | 'warn' | 'danger';
  keywords?: string;
  icon: React.ReactNode;
  action: () => void;
}

export interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
}

const RECENT_CMD_KEY = 'mcp_cmd_recent_v1';
const MAX_RECENT_CMDS = 5;

function readRecentCmdIds(): string[] {
  try {
    const raw = localStorage.getItem(RECENT_CMD_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

function recordRecentCmdId(id: string): string[] {
  const next = [id, ...readRecentCmdIds().filter((x) => x !== id)].slice(0, MAX_RECENT_CMDS);
  try {
    localStorage.setItem(RECENT_CMD_KEY, JSON.stringify(next));
  } catch {
    // ignore storage quota errors
  }
  return next;
}

function subsequenceMatch(haystack: string, needle: string): boolean {
  let hi = 0;
  for (let ni = 0; ni < needle.length; ni++) {
    const found = haystack.indexOf(needle[ni], hi);
    if (found === -1) return false;
    hi = found + 1;
  }
  return true;
}

function scoreCommand(it: CommandItem, tokens: string[]): number {
  const label = it.label.toLowerCase();
  const hay = `${label} ${(it.hint || '').toLowerCase()} ${(it.group || '').toLowerCase()} ${(it.keywords || '').toLowerCase()}`;
  let score = 0;
  for (const tok of tokens) {
    if (label.startsWith(tok)) {
      score += 100;
    } else if (label.includes(tok)) {
      score += 60;
    } else if (hay.includes(tok)) {
      score += 35;
    } else if (tok.length >= 2 && subsequenceMatch(hay, tok)) {
      score += 15;
    } else {
      return 0;
    }
  }
  return score;
}

export function CommandPalette({ open, onClose }: CommandPaletteProps) {
  const {
    navigate,
    plugins,
    status,
    setGlobalWriteMode,
    resumeAllAI,
    requestPauseAllAI,
  } = useNavigation();
  const { resolved, setMode } = useThemeMode();
  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [recentIds, setRecentIds] = useState<string[]>(() => readRecentCmdIds());
  const inputRef = useRef<InputRef>(null);

  useEffect(() => {
    if (!open) {
      setQuery('');
      setActiveIdx(0);
      return;
    }
    const timer = window.setTimeout(() => inputRef.current?.focus(), 40);
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => setWorkspaces(list || []))
      .catch(() => {});
    return () => window.clearTimeout(timer);
  }, [open]);

  const items = useMemo<CommandItem[]>(() => {
    const go = (target: string, params?: Record<string, string | undefined>) => () => {
      onClose();
      navigate(target, params);
    };

    const allowWrite = status?.mode === 'readwrite';
    const paused = !!status?.kill_switch;

    const base: CommandItem[] = [
      { id: 'nav-home', group: '导航', label: '首页', hint: '状态与待处理', icon: <HomeOutlined />, action: go('home') },
      { id: 'nav-folders', group: '导航', label: '项目', hint: '项目文件夹与工作台', keywords: 'workspace project folder', icon: <FolderOutlined />, action: go('folders') },
      { id: 'nav-tasks', group: '导航', label: '任务', hint: '跨项目任务与看板', keywords: 'kanban todo markdown task', icon: <CheckSquareOutlined />, action: go('tasks') },
      { id: 'nav-connections', group: '接入与安全', label: '连接 AI', hint: '管理 AI 应用接入', keywords: 'token oauth gemini claude cursor', icon: <ThunderboltOutlined />, action: go('connections') },
      { id: 'nav-policies', group: '接入与安全', label: '权限方案', hint: '只看 / 可修改 / 完全控制', keywords: 'policy tools whitelist command', icon: <SafetyOutlined />, action: go('policies') },
      { id: 'nav-policies-guards', group: '接入与安全', label: '权限方案 · 安全与审批', hint: '高危审批、敏感信息打码与沙箱', keywords: 'approval redaction sandbox security guard', icon: <SafetyOutlined />, action: go('policies', { tab: 'guards' }) },
      { id: 'nav-policies-skills', group: '接入与安全', label: '权限方案 · 全局 Skills', hint: '管理全局 SKILL.md 作业手册', keywords: 'skill workflow markdown', icon: <SafetyOutlined />, action: go('policies', { tab: 'skills' }) },
      { id: 'nav-policies-pins', group: '接入与安全', label: '权限方案 · 场景裁剪与防篡改', hint: '场景裁剪包省 Token 与指纹校验', keywords: 'tool group pin sha256 token budget', icon: <SafetyOutlined />, action: go('policies', { tab: 'pins' }) },
      { id: 'nav-activity', group: '接入与安全', label: '活动记录', hint: '调用历史与撤销改动', keywords: 'audit log rollback diff', icon: <UnorderedListOutlined />, action: go('activity') },
      { id: 'nav-plugins', group: '扩展', label: '插件中心', hint: '启用或管理插件', keywords: 'plugin magpie market', icon: <AppstoreOutlined />, action: go('plugins') },
      { id: 'nav-plugins-mcp', group: '扩展', label: '外部 MCP 服务', hint: '挂载第三方 HTTP / Stdio MCP 工具', keywords: 'upstream external mcp freefall', icon: <AppstoreOutlined />, action: go('plugins', { tab: 'mcp' }) },
      { id: 'nav-plugins-discover', group: '扩展', label: '插件发现市场', hint: '浏览并安装社区插件', keywords: 'plugin discover market install magpie', icon: <CompassOutlined />, action: go('plugins', { tab: 'discover' }) },
    ];

    if (status?.dev_mode) {
      base.push({
        id: 'nav-ui-showcase',
        group: '开发调试',
        label: '组件库展示页 (#/__ui)',
        hint: 'v3 设计系统验收',
        keywords: 'ui tokens components dev showcase',
        icon: <BgColorsOutlined />,
        action: go('__ui'),
      });
    }

    const controls: CommandItem[] = [
      {
        id: 'act-connect',
        group: '控制与动作',
        label: '连接新的 AI',
        hint: '创建接入配置',
        keywords: 'new token add ai',
        icon: <ThunderboltOutlined />,
        action: go('connections', { action: 'new' }),
      },
      {
        id: 'act-wizard',
        group: '控制与动作',
        label: '打开首次使用向导',
        hint: '分步配置文件夹与 AI',
        keywords: 'wizard guide setup onboarding',
        icon: <CompassOutlined />,
        action: go('home', { wizard: '1' }),
      },
      {
        id: 'act-write-mode',
        group: '控制与动作',
        label: allowWrite ? '关闭「允许 AI 修改」（切回全局只读）' : '开启「允许 AI 修改」',
        guardLabel: allowWrite ? '当前：允许修改' : '当前：全局只读',
        guardTone: allowWrite ? 'ok' : 'neutral',
        keywords: 'readonly readwrite write mode guard',
        icon: <EditOutlined />,
        action: () => {
          onClose();
          void setGlobalWriteMode(allowWrite ? 'readonly' : 'readwrite');
        },
      },
      {
        id: 'act-pause-resume',
        group: '控制与动作',
        label: paused ? '恢复所有 AI 服务' : '暂停所有 AI…',
        guardLabel: paused ? '已暂停（被拦）' : '需确认',
        guardTone: paused ? 'danger' : 'warn',
        keywords: 'pause resume stop emergency',
        icon: paused ? <PlayCircleOutlined /> : <PauseCircleOutlined />,
        action: () => {
          onClose();
          if (paused) {
            void resumeAllAI();
          } else {
            requestPauseAllAI();
          }
        },
      },
      {
        id: 'act-undo',
        group: '控制与动作',
        label: '查看并撤销文件改动',
        hint: '审阅差异后恢复',
        keywords: 'undo rollback snapshot diff',
        icon: <UnorderedListOutlined />,
        action: go('activity', { filter: 'undoable' }),
      },
      {
        id: 'act-blocked',
        group: '控制与动作',
        label: '查看被拦下的操作',
        hint: '排查拦截原因',
        keywords: 'blocked denied error',
        icon: <SafetyOutlined />,
        action: go('activity', { filter: 'blocked' }),
      },
      {
        id: 'act-theme',
        group: '控制与动作',
        label: resolved === 'dark' ? '切换到亮色主题' : '切换到暗色主题',
        hint: '外观',
        keywords: 'theme dark light',
        icon: resolved === 'dark' ? <SunOutlined /> : <MoonOutlined />,
        action: () => {
          setMode(resolved === 'dark' ? 'light' : 'dark');
          onClose();
        },
      },
      {
        id: 'act-theme-sys',
        group: '控制与动作',
        label: '主题跟随系统',
        hint: '自动适配',
        keywords: 'system auto theme',
        icon: <DesktopOutlined />,
        action: () => {
          setMode('system');
          onClose();
        },
      },
      {
        id: 'act-shortcuts',
        group: '控制与动作',
        label: '查看键盘快捷键',
        hint: '?',
        keywords: 'shortcut hotkey keymap help',
        icon: <InfoCircleOutlined />,
        action: () => {
          onClose();
          window.dispatchEvent(new Event('mcp-open-shortcuts'));
        },
      },
    ];

    const wsItems: CommandItem[] = workspaces.map((ws) => {
      const canModify = allowWrite && ws.permission === 'RW' && !paused;
      return {
        id: `ws-${ws.name}`,
        group: '项目',
        label: ws.name,
        guardLabel: paused ? '已暂停' : canModify ? '允许修改' : '只读保护',
        guardTone: paused ? 'danger' : canModify ? 'ok' : 'neutral',
        hint: ws.path,
        keywords: [ws.path, ws.description || '', ...(ws.aliases || [])].join(' '),
        icon: <FolderOutlined />,
        action: go('folders', { folder: ws.name }),
      };
    });

    const hubAvailability = computeChatHubAvailability(plugins);
    const hubItems: CommandItem[] = [];
    if (hubAvailability.anyEnabled) {
      hubItems.push({
        id: 'hub-main',
        group: '导航',
        label: '对话工作台 (Chat Hub)',
        hint: '直连对话 · 逆向桥接 · Bot 协作',
        keywords: 'chat hub ai-chat gemini-web bot-factory 对话 聊天 逆向 机器人',
        icon: <MessageOutlined />,
        action: go('plugin', { id: CHAT_HUB_VIRTUAL_ID }),
      });
    }
    if (hubAvailability.geminiWebEnabled) {
      hubItems.push({
        id: 'hub-bridge-console',
        group: '导航',
        label: 'Web 逆向桥接控制台 (To-API)',
        hint: 'OpenAI v1 地址 · Chrome 同步 · Go 边车',
        keywords: 'to-api toapi openai v1 bridge chrome sidecar magpie 桥接 控制台 边车 同步控制',
        icon: <ApiOutlined />,
        action: go('plugin', { id: BRIDGE_CONSOLE_VIRTUAL_ID }),
      });
    }

    const pluginItems: CommandItem[] = plugins.map((p) => {
      if (isChatHubPlugin(p)) {
        const subTitle =
          p.id === 'ai-chat'
            ? '对话工作台 · AI 对话 (Magpie)'
            : p.id === 'gemini-web'
              ? '对话工作台 · 逆向桥接 (Gemini Web)'
              : '对话工作台 · Bot 协作 (Bot 工厂)';
        return {
          id: `plugin-${p.id}`,
          group: '插件',
          label: subTitle,
          hint: '工作台子入口',
          guardLabel: p.enabled ? '已启用' : '已停用',
          guardTone: p.enabled ? 'ok' : 'neutral',
          keywords: `${p.id} ${p.spec} ${p.name} ${p.summary_zh} chat-hub 对话工作台`,
          icon: renderPluginIcon(p.icon, p.kind, p.id || p.spec),
          action: go('plugin', { id: p.id }),
        };
      }
      return {
        id: `plugin-${p.id}`,
        group: '插件',
        label: p.page?.titles?.zh || p.page?.title || p.name,
        hint: p.builtin ? '内置' : '扩展',
        guardLabel: p.enabled ? '已启用' : '已停用',
        guardTone: p.enabled ? 'ok' : 'neutral',
        keywords: `${p.id} ${p.spec} ${p.name} ${p.summary_zh}`,
        icon: renderPluginIcon(p.icon, p.kind, p.id || p.spec),
        action: go('plugin', { id: p.id }),
      };
    });

    const settingsItems: CommandItem[] = [
      { id: 'set-identity', group: '设置', label: '设置 · MCP 名称与图标', icon: <AppstoreOutlined />, action: go('settings', { tab: 'mcp_identity' }) },
      { id: 'set-network', group: '设置', label: '设置 · 服务地址', icon: <ApiOutlined />, action: go('settings', { tab: 'network' }) },
      { id: 'set-account', group: '设置', label: '设置 · 账号与密码', icon: <UserOutlined />, action: go('settings', { tab: 'account' }) },
      { id: 'set-mobile', group: '设置', label: '设置 · 移动端', icon: <MobileOutlined />, action: go('settings', { tab: 'mobile_security' }) },
      { id: 'set-purge', group: '设置', label: '设置 · 清理记录', icon: <DeleteOutlined />, action: go('settings', { tab: 'purge' }) },
      { id: 'set-about', group: '设置', label: '设置 · 关于', icon: <InfoCircleOutlined />, action: go('settings', { tab: 'about' }) },
    ];

    return [...base, ...hubItems, ...controls, ...pluginItems, ...wsItems, ...settingsItems];
  }, [
    workspaces,
    resolved,
    setMode,
    navigate,
    onClose,
    plugins,
    status,
    setGlobalWriteMode,
    resumeAllAI,
    requestPauseAllAI,
  ]);

  const filtered = useMemo(() => {
    const kw = query.trim().toLowerCase();
    if (!kw) {
      if (recentIds.length === 0) return items;
      const byId = new Map(items.map((it) => [it.id, it]));
      const recents: CommandItem[] = [];
      for (const id of recentIds) {
        const hit = byId.get(id);
        if (hit) {
          recents.push({ ...hit, id: `recent:${hit.id}`, group: '最近使用' });
        }
      }
      return recents.length > 0 ? [...recents, ...items] : items;
    }
    const tokens = kw.split(/\s+/).filter(Boolean);
    return items
      .map((it) => ({ it, score: scoreCommand(it, tokens) }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.it);
  }, [items, query, recentIds]);

  const executeItem = (item: CommandItem) => {
    const canonicalId = item.id.startsWith('recent:') ? item.id.slice(7) : item.id;
    setRecentIds(recordRecentCmdId(canonicalId));
    item.action();
  };

  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setActiveIdx(0);
  }, [query]);

  useEffect(() => {
    if (!open || !listRef.current) return;
    const activeEl = listRef.current.querySelector('[aria-selected="true"]');
    if (activeEl instanceof HTMLElement) {
      activeEl.scrollIntoView({ block: 'nearest' });
    }
  }, [activeIdx, open]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIdx((idx) => (filtered.length ? (idx + 1) % filtered.length : 0));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIdx((idx) => (filtered.length ? (idx - 1 + filtered.length) % filtered.length : 0));
    } else if (e.key === 'Enter' && filtered[activeIdx]) {
      e.preventDefault();
      executeItem(filtered[activeIdx]);
    }
  };

  const guardClass = (tone?: CommandItem['guardTone']) => {
    if (tone === 'ok') return `${styles.itemStatus} ${styles.itemStatusOk}`;
    if (tone === 'warn') return `${styles.itemStatus} ${styles.itemStatusWarn}`;
    if (tone === 'danger') return `${styles.itemStatus} ${styles.itemStatusDanger}`;
    return styles.itemStatus;
  };

  return (
    <Modal
      open={open}
      onCancel={onClose}
      footer={null}
      closable={false}
      width={560}
      className={styles.modal}
    >
      <div className={styles.inputWrap}>
        <SearchOutlined className={styles.searchIcon} />
        <Input
          ref={inputRef}
          variant="borderless"
          placeholder="搜索页面、项目或控制动作…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleKeyDown}
          aria-label="搜索或快速跳转"
        />
        <kbd className={styles.kbd}>Esc</kbd>
      </div>
      <div ref={listRef} className={styles.list} role="listbox" aria-label="搜索与跳转结果">
        {filtered.length === 0 ? (
          <div className={styles.empty}>未找到匹配「{query}」的条目</div>
        ) : (
          filtered.map((item, idx) => {
            const showGroup = idx === 0 || filtered[idx - 1].group !== item.group;
            const active = idx === activeIdx;
            return (
              <React.Fragment key={item.id}>
                {showGroup && <div className={styles.group}>{item.group}</div>}
                <button
                  type="button"
                  role="option"
                  aria-selected={active}
                  className={active ? `${styles.item} ${styles.itemActive}` : styles.item}
                  onMouseEnter={() => setActiveIdx(idx)}
                  onClick={() => executeItem(item)}
                >
                  <span className={styles.itemIcon}>{item.icon}</span>
                  <span className={styles.itemLabel}>{item.label}</span>
                  {item.guardLabel && (
                    <span className={guardClass(item.guardTone)}>{item.guardLabel}</span>
                  )}
                  {item.hint && <span className={styles.itemHint}>{item.hint}</span>}
                </button>
              </React.Fragment>
            );
          })
        )}
      </div>
      <div className={styles.footer}>
        <span className={styles.footerHint}>
          <kbd className={styles.kbd}>↑↓</kbd> 选择
        </span>
        <span className={styles.footerHint}>
          <kbd className={styles.kbd}>Enter</kbd> 执行
        </span>
        <span className={styles.footerHint}>
          <kbd className={styles.kbd}>g+h/f/t/c/a/s</kbd> 快捷跳转
        </span>
        <span className={styles.footerHint}>
          <kbd className={styles.kbd}>[</kbd> 侧栏
        </span>
      </div>
    </Modal>
  );
}
