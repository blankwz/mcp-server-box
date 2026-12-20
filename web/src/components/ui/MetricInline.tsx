import React from 'react';
import { Skeleton } from 'antd';
import styles from './ui.module.css';

export interface MetricInlineProps {
  label: React.ReactNode;
  value: React.ReactNode;
  hint?: React.ReactNode;
  icon?: React.ReactNode;
  loading?: boolean;
  onClick?: () => void;
}

export function MetricInline({
  label,
  value,
  hint,
  icon,
  loading = false,
  onClick,
}: MetricInlineProps) {
  const body = loading ? (
    <Skeleton active paragraph={false} title={{ width: '60%' }} />
  ) : (
    <>
      <div className={styles.metricHead}>
        <span className={styles.metricLabel}>{label}</span>
        {icon && <span className={styles.metricIcon}>{icon}</span>}
      </div>
      <div className={styles.metricVal}>{value}</div>
      {hint && <div className={styles.metricHint}>{hint}</div>}
    </>
  );

  if (onClick) {
    return (
      <button
        type="button"
        className={`${styles.metricBox} ${styles.metricClickable}`}
        onClick={onClick}
      >
        {body}
      </button>
    );
  }

  return <div className={styles.metricBox}>{body}</div>;
}

export function MetricRow({ children }: { children?: React.ReactNode }) {
  return <div className={styles.metricRow}>{children}</div>;
}
