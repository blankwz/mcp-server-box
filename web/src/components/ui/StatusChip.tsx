import React from 'react';
import styles from './ui.module.css';

export type StatusChipTone = 'neutral' | 'accent' | 'success' | 'warning' | 'danger';

export interface StatusChipProps {
  tone?: StatusChipTone;
  dot?: boolean;
  icon?: React.ReactNode;
  children: React.ReactNode;
}

const TONE_CLASS: Record<StatusChipTone, string> = {
  neutral: styles.chipNeutral,
  accent: styles.chipAccent,
  success: styles.chipSuccess,
  warning: styles.chipWarning,
  danger: styles.chipDanger,
};

export function StatusChip({ tone = 'neutral', dot = false, icon, children }: StatusChipProps) {
  return (
    <span className={`${styles.chip} ${TONE_CLASS[tone]}`}>
      {dot && <span className={styles.chipDot} />}
      {icon}
      <span>{children}</span>
    </span>
  );
}
