import React from 'react';
import { Button } from 'antd';
import { InboxOutlined, ReloadOutlined, WarningOutlined } from '@ant-design/icons';
import styles from './ui.module.css';

export interface EmptyStateProps {
  icon?: React.ReactNode;
  title: string;
  description?: React.ReactNode;
  action?: React.ReactNode;
  error?: boolean;
  onRetry?: () => void;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  error = false,
  onRetry,
}: EmptyStateProps) {
  const resolvedIcon = icon ?? (error ? <WarningOutlined className="mb-danger" /> : <InboxOutlined />);
  const resolvedAction =
    action ??
    (onRetry ? (
      <Button icon={<ReloadOutlined />} onClick={onRetry}>
        重试
      </Button>
    ) : undefined);

  return (
    <div className={styles.emptyState}>
      <div className={styles.emptyIcon}>{resolvedIcon}</div>
      <div className={styles.emptyTitle}>{title}</div>
      {description && <div className={styles.emptyDesc}>{description}</div>}
      {resolvedAction && <div className={styles.emptyAction}>{resolvedAction}</div>}
    </div>
  );
}
