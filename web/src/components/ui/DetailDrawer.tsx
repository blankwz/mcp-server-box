import React from 'react';
import { Drawer } from 'antd';
import { useResponsive } from '../../utils/responsive';
import { ActionMenu, ActionMenuItem } from './ActionMenu';
import styles from './ui.module.css';

export interface DetailDrawerProps {
  open: boolean;
  onClose: () => void;
  title: React.ReactNode;
  subtitle?: React.ReactNode;
  statusChip?: React.ReactNode;
  actions?: ActionMenuItem[];
  headerExtra?: React.ReactNode;
  footer?: React.ReactNode;
  size?: 'md' | 'lg';
  destroyOnClose?: boolean;
  children?: React.ReactNode;
}

/**
 * Unified DetailDrawer (Section 6):
 * - Desktop: right-side drawer (560px or 720px) with title + StatusChip + `⋯` ActionMenu and sticky footer.
 * - Mobile (< 768px): automatically converts to a bottom Sheet (max-height 88vh).
 */
export function DetailDrawer({
  open,
  onClose,
  title,
  subtitle,
  statusChip,
  actions,
  headerExtra,
  footer,
  size = 'md',
  destroyOnClose = false,
  children,
}: DetailDrawerProps) {
  const { isMobile } = useResponsive();
  const width = size === 'lg' ? 720 : 560;

  return (
    <Drawer
      open={open}
      onClose={onClose}
      placement={isMobile ? 'bottom' : 'right'}
      width={isMobile ? undefined : width}
      height={isMobile ? '88vh' : undefined}
      destroyOnClose={destroyOnClose}
      className={isMobile ? `${styles.drawer} mobile-sheet-drawer` : styles.drawer}
      title={
        <div className={styles.drawerHead}>
          <div className={styles.drawerHeadLeft}>
            <span className={styles.drawerTitle}>{title}</span>
            {statusChip}
            {subtitle && <span className={styles.drawerSubtitle}>{subtitle}</span>}
          </div>
          <div className="mb-row">
            {headerExtra}
            {actions && actions.length > 0 && <ActionMenu items={actions} />}
            {!isMobile && <kbd className={styles.searchHintKbd}>Esc</kbd>}
          </div>
        </div>
      }
      footer={footer ? <div className={styles.drawerFooter}>{footer}</div> : undefined}
    >
      {isMobile && <div className="mobile-sheet-handle" />}
      {children}
    </Drawer>
  );
}
