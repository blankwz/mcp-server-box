import React, { useEffect, useRef, useState } from 'react';
import { LoadedPlugin, ServerStatus } from '../../api';
import { NavParams, PageKey } from '../../utils/navigation';
import { useMagpieGlobalUx } from '../../utils/magpieUx';
import { useResponsive } from '../../utils/responsive';
import { MobileNav } from './MobileNav';
import { ShellBannerStack } from './ShellBannerStack';
import { SideNav } from './SideNav';
import { TopBar } from './TopBar';
import styles from './shell.module.css';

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

  useEffect(() => {
    if (manualCollapseRef.current !== null) return;
    setCollapsed(!isDesktop);
  }, [isDesktop]);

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

  return (
    <div className={styles.shell}>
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

        <ShellBannerStack
          status={status}
          restartRequiredBind={restartRequiredBind}
          pauseSubmitting={pauseSubmitting}
          onResumeAll={onResumeClick}
          onOpenNetworkSettings={() => onNavigate('settings', { tab: 'network' })}
        />

        <main className={styles.contentArea}>
          <div className={contentInnerClass}>{children}</div>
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
    </div>
  );
}
