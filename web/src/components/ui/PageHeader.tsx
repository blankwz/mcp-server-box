import React from 'react';
import { Tabs } from 'antd';
import styles from './ui.module.css';

export interface BreadcrumbEntry {
  label: React.ReactNode;
  onClick?: () => void;
}

export interface PageHeaderTabItem {
  key: string;
  label: React.ReactNode;
}

export interface PageHeaderProps {
  title: React.ReactNode;
  description?: React.ReactNode;
  breadcrumb?: BreadcrumbEntry[];
  actions?: React.ReactNode;
  /** @deprecated Alias for `actions` kept for backward compatibility */
  extra?: React.ReactNode;
  tabs?: PageHeaderTabItem[];
  activeTab?: string;
  onTabChange?: (key: string) => void;
}

export function PageHeader({
  title,
  description,
  breadcrumb,
  actions,
  extra,
  tabs,
  activeTab,
  onTabChange,
}: PageHeaderProps) {
  const rightSlot = actions ?? extra;

  return (
    <div className={styles.pageHeaderWrap}>
      {breadcrumb && breadcrumb.length > 0 && (
        <nav className={styles.pageHeaderBreadcrumb} aria-label="页面路径">
          {breadcrumb.map((item, idx) => (
            <React.Fragment key={idx}>
              {idx > 0 && <span className={styles.crumbSep}>/</span>}
              {item.onClick ? (
                <button type="button" className={styles.crumbBtn} onClick={item.onClick}>
                  {item.label}
                </button>
              ) : (
                <span>{item.label}</span>
              )}
            </React.Fragment>
          ))}
        </nav>
      )}

      <div className={styles.pageHeaderRow}>
        <div className={styles.pageHeaderMain}>
          <h1 className={styles.pageHeaderTitle}>{title}</h1>
          {description && <p className={styles.pageHeaderDesc}>{description}</p>}
        </div>
        {rightSlot && <div className={styles.pageHeaderActions}>{rightSlot}</div>}
      </div>

      {tabs && tabs.length > 0 && (
        <Tabs
          activeKey={activeTab}
          onChange={onTabChange}
          items={tabs.map((t) => ({ key: t.key, label: t.label }))}
        />
      )}
    </div>
  );
}
