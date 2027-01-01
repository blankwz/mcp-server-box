import React, { useEffect, useRef, useState } from 'react';
import { Tooltip, message } from 'antd';
import { ArrowUpOutlined } from '@ant-design/icons';
import { LoadedPlugin, ServerStatus } from '../../api';
import { NavParams, PageKey } from '../../utils/navigation';
import {
  isBridgeConsoleRouteId,
  isChatHubRouteId,
  normalizePluginTransitionKey,
} from '../../utils/chatHubPluginsMeta';
import { useMagpieGlobalUx } from '../../utils/magpieUx';
import { useResponsive } from '../../utils/responsive';
import { ShortcutsModal } from '../ShortcutsModal';
import { Banner } from '../ui';
import { MobileNav } from './MobileNav';
import { ShellBannerStack } from './ShellBannerStack';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';
import styles from './shell.module.css';

const NAV_CHORD_MAP: Record<string, string> = {
  h: 'home',
  f: 'folders',
  t: 'tasks',
  c: 'connections',
  p: 'policies',
  a: 'activity',
  x: 'plugins',
  s: 'settings',
};

const PAGE_TITLE_MAP: Record<PageKey, string> = {
  home: '首页',
  folders: '项目',
  tasks: '任务',
  connections: 'AI 授权',
  policies: '权限方案',
  activity: '活动记录',
  plugins: '插件中心',
  plugin: '插件',
  settings: '系统设置',
  __ui: '组件展示',
};

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (target.isContentEditable) return true;
  return !!target.closest('.ant-modal, .ant-drawer');
}

export interface AppShellProps {
  page: PageKey;
  params: NavParams;
  status: ServerStatus | null;
  version: string;
  username: string;
  plugins: LoadedPlugin[];
  recentBlockedCount: number;
  restartRequiredBind: string | null;
  modeSwitching: boolean;
  pauseSubmitting: boolean;
  onNavigate: (target: string, params?: NavParams) => void;
  onOpenSearch: () => void;
  onToggleWriteMode: (allowWrite: boolean) => void;
  onPauseClick: () => void;
  onResumeClick: () => void;
  onLogout: () => void;
  children?: React.ReactNode;
}

export function AppShell({
  page,
  params,
  status,
  version,
  username,
  plugins,
  recentBlockedCount,
  restartRequiredBind,
  modeSwitching,
  pauseSubmitting,
  onNavigate,
  onOpenSearch,
  onToggleWriteMode,
  onPauseClick,
  onResumeClick,
  onLogout,
  children,
}: AppShellProps) {
  const { isMobile, isDesktop } = useResponsive();
  useMagpieGlobalUx();
  const [collapsed, setCollapsed] = useState<boolean>(() =>
    typeof window !== 'undefined' ? window.innerWidth < 1024 : false
  );
  const manualCollapseRef = useRef<boolean | null>(null);
  const [mobileMoreOpen, setMobileMoreOpen] = useState(false);
  const [mobileStatusOpen, setMobileStatusOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [showBackTop, setShowBackTop] = useState(false);
  const [isOffline, setIsOffline] = useState<boolean>(() =>
    typeof navigator !== 'undefined' ? !navigator.onLine : false
  );
  const chordPrefixRef = useRef<{ key: string; at: number } | null>(null);

  useEffect(() => {
    const baseTitle =
      page === 'folders' && params.folder
        ? `${params.folder} · 项目`
        : page === 'plugin' && params.id
          ? isChatHubRouteId(params.id)
            ? '对话工作台'
            : isBridgeConsoleRouteId(params.id)
              ? 'Web 桥接 · To-API'
              : `${plugins.find((p) => p.id === params.id || p.spec === params.id)?.name || params.id} · 插件`
          : PAGE_TITLE_MAP[page] || '首页';
    const prefix = status?.kill_switch ? '[已暂停] ' : '';
    document.title = `${prefix}${baseTitle} · MCP Box`;
  }, [page, params.folder, params.id, plugins, status?.kill_switch]);

  useEffect(() => {
    if (!params.focus) {
      window.scrollTo({ top: 0, behavior: 'auto' });
    }
  }, [page, params.folder, params.id, params.focus]);

  useEffect(() => {
    const onOpenShortcuts = () => setShortcutsOpen(true);
    window.addEventListener('mcp-open-shortcuts', onOpenShortcuts);
    return () => window.removeEventListener('mcp-open-shortcuts', onOpenShortcuts);
  }, []);

  useEffect(() => {
    const onScroll = () => {
      setShowBackTop(window.scrollY > 420);
    };
    window.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  useEffect(() => {
    if (manualCollapseRef.current !== null) return;
    setCollapsed(!isDesktop);
  }, [isDesktop]);

  useEffect(() => {
    const onOffline = () => setIsOffline(true);
    const onOnline = () => {
      setIsOffline(false);
      message.success('网络连接已恢复');
    };
    window.addEventListener('offline', onOffline);
    window.addEventListener('online', onOnline);
    return () => {
      window.removeEventListener('offline', onOffline);
      window.removeEventListener('online', onOnline);
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || isEditableTarget(e.target)) {
        return;
      }
      const key = e.key.toLowerCase();
      const now = Date.now();
      if (chordPrefixRef.current && chordPrefixRef.current.key === 'g' && now - chordPrefixRef.current.at <= 900) {
        chordPrefixRef.current = null;
        const target = NAV_CHORD_MAP[key];
        if (target) {
          e.preventDefault();
          onNavigate(target);
        }
        return;
      }
      if (key === 'g') {
        chordPrefixRef.current = { key: 'g', at: now };
        return;
      }
      if (key === '[' && !isMobile) {
        e.preventDefault();
        setCollapsed((prev) => {
          const next = !prev;
          manualCollapseRef.current = next;
          return next;
        });
        return;
      }
      if (e.key === '?') {
        e.preventDefault();
        setShortcutsOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isMobile, onNavigate]);

  const handleToggleCollapse = () => {
    setCollapsed((prev) => {
      const next = !prev;
      manualCollapseRef.current = next;
      return next;
    });
  };

  const isWorkbench =
    page === 'tasks' || (page === 'folders' && (!!params.folder || params.view === 'kanban'));
  const isFrame = page === 'plugin';

  const contentInnerClass = isMobile
    ? styles.contentMobile
    : isFrame
      ? styles.contentFrame
      : isWorkbench
        ? styles.contentFull
        : styles.contentConstrained;

  const transitionKey = normalizePluginTransitionKey(page, params.folder, params.id);

  return (
    <div className={styles.shell}>
      <a href="#mb-main-content" className="mb-skip-link">
        跳至主内容
      </a>
      {!isMobile && (
        <SideNav
          page={page}
          params={params}
          collapsed={collapsed}
          status={status}
          version={version}
          plugins={plugins}
          recentBlockedCount={recentBlockedCount}
          modeSwitching={modeSwitching}
          onToggleCollapse={handleToggleCollapse}
          onNavigate={onNavigate}
          onOpenSearch={onOpenSearch}
          onToggleWriteMode={onToggleWriteMode}
        />
      )}

      <div className={styles.mainCol}>
        <TopBar
          page={page}
          params={params}
          plugins={plugins}
          status={status}
          username={username}
          isMobile={isMobile}
          pauseSubmitting={pauseSubmitting}
          onNavigate={onNavigate}
          onPauseClick={onPauseClick}
          onResumeClick={onResumeClick}
          onLogout={onLogout}
          onOpenMobileStatus={() => setMobileStatusOpen(true)}
        />

        {isOffline && (
          <Banner tone="warning" flush>
            当前网络已离线，部分实时状态与操作将暂停，恢复连接后自动同步。
          </Banner>
        )}

        <ShellBannerStack
          status={status}
          restartRequiredBind={restartRequiredBind}
          pauseSubmitting={pauseSubmitting}
          onResumeAll={onResumeClick}
          onOpenNetworkSettings={() => onNavigate('settings', { tab: 'network' })}
        />

        <main id="mb-main-content" className={styles.contentArea} tabIndex={-1}>
          <div key={transitionKey} className={`${contentInnerClass} mb-page-enter`}>
            {children}
          </div>
        </main>
      </div>

      {isMobile && (
        <MobileNav
          page={page}
          params={params}
          plugins={plugins}
          status={status}
          version={version}
          username={username}
          recentBlockedCount={recentBlockedCount}
          moreOpen={mobileMoreOpen}
          statusSheetOpen={mobileStatusOpen}
          modeSwitching={modeSwitching}
          pauseSubmitting={pauseSubmitting}
          onCloseMore={() => setMobileMoreOpen(false)}
          onOpenMore={() => setMobileMoreOpen(true)}
          onCloseStatusSheet={() => setMobileStatusOpen(false)}
          onNavigate={onNavigate}
          onOpenSearch={onOpenSearch}
          onToggleWriteMode={onToggleWriteMode}
          onPauseClick={onPauseClick}
          onResumeClick={onResumeClick}
          onLogout={onLogout}
        />
      )}

      {showBackTop && (
        <Tooltip title="回到顶部" placement="left">
          <button
            type="button"
            className={isMobile ? `${styles.backToTopBtn} ${styles.backToTopMobile}` : styles.backToTopBtn}
            onClick={() => window.scrollTo({ top: 0, behavior: 'smooth' })}
            aria-label="回到顶部"
          >
            <ArrowUpOutlined />
          </button>
        </Tooltip>
      )}

      <ShortcutsModal open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
    </div>
  );
}
