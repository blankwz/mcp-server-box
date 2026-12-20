import React from 'react';
import {
  CheckCircleOutlined,
  ExclamationCircleOutlined,
  InfoCircleOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import styles from './ui.module.css';

export type BannerTone = 'info' | 'success' | 'warning' | 'danger';

export interface BannerProps {
  tone?: BannerTone;
  icon?: React.ReactNode;
  flush?: boolean;
  actions?: React.ReactNode;
  children: React.ReactNode;
}

const TONE_CLASS: Record<BannerTone, string> = {
  info: styles.bannerInfo,
  success: styles.bannerSuccess,
  warning: styles.bannerWarning,
  danger: styles.bannerDanger,
};

const DEFAULT_ICON: Record<BannerTone, React.ReactNode> = {
  info: <InfoCircleOutlined />,
  success: <CheckCircleOutlined />,
  warning: <ExclamationCircleOutlined />,
  danger: <WarningOutlined />,
};

export function Banner({
  tone = 'info',
  icon,
  flush = false,
  actions,
  children,
}: BannerProps) {
  const cls = [styles.banner, TONE_CLASS[tone], flush ? styles.bannerFlush : '']
    .filter(Boolean)
    .join(' ');

  return (
    <div className={cls} role={tone === 'danger' ? 'alert' : 'status'}>
      <div className={styles.bannerLeft}>
        {icon ?? DEFAULT_ICON[tone]}
        <div>{children}</div>
      </div>
      {actions && <div className={styles.bannerRight}>{actions}</div>}
    </div>
  );
}
