import React from 'react';
import styles from './ui.module.css';

export type StatusDotVariant = 'ok' | 'warn' | 'error' | 'idle';

export interface StatusDotProps {
  status: StatusDotVariant;
  label?: React.ReactNode;
  muted?: boolean;
}

const DOT_CLASS: Record<StatusDotVariant, string> = {
  ok: styles.dotOk,
  warn: styles.dotWarn,
  error: styles.dotError,
  idle: styles.dotIdle,
};

export function StatusDot({ status, label, muted = false }: StatusDotProps) {
  return (
    <span className={muted ? `${styles.statusDotWrap} ${styles.statusDotMuted}` : styles.statusDotWrap}>
      <span className={`${styles.statusDot} ${DOT_CLASS[status]}`} />
      {label !== undefined && <span>{label}</span>}
    </span>
  );
}
