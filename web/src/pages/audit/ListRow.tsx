import React from 'react';
import styles from './audit.module.css';

export type ListRowTone = 'neutral' | 'accent' | 'success' | 'warning' | 'danger';

export interface ListRowProps {
  icon: React.ReactNode;
  tone?: ListRowTone;
  sentence: React.ReactNode;
  time?: React.ReactNode;
  actions?: React.ReactNode;
  selected?: boolean;
  onClick?: () => void;
  children?: React.ReactNode;
}

const TONE_CLASS: Record<ListRowTone, string> = {
  neutral: styles.iconNeutral,
  accent: styles.iconAccent,
  success: styles.iconSuccess,
  warning: styles.iconWarning,
  danger: styles.iconDanger,
};

export function ListRow({
  icon,
  tone = 'neutral',
  sentence,
  time,
  actions,
  selected = false,
  onClick,
  children,
}: ListRowProps) {
  const cls = [
    styles.listRow,
    onClick ? styles.listRowClickable : '',
    selected ? styles.listRowSelected : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div
      className={cls}
      onClick={onClick}
      role={onClick ? 'button' : undefined}
      tabIndex={onClick ? 0 : undefined}
      onKeyDown={
        onClick
          ? (e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onClick();
              }
            }
          : undefined
      }
    >
      <div className={styles.listRowMain}>
        <div className={styles.listRowLeft}>
          <span className={`${styles.listRowIcon} ${TONE_CLASS[tone]}`}>{icon}</span>
          <div className={styles.listRowSentence}>{sentence}</div>
        </div>
        <div className={styles.listRowRight} onClick={(e) => e.stopPropagation()}>
          {actions}
          {time && <span className={styles.listRowTime}>{time}</span>}
        </div>
      </div>
      {children}
    </div>
  );
}

export interface StickyDayGroupProps {
  day: string;
  children: React.ReactNode;
}

export function StickyDayGroup({ day, children }: StickyDayGroupProps) {
  return (
    <div className={styles.dayGroup}>
      <div className={styles.dayHeader}>{day}</div>
      <div>{children}</div>
    </div>
  );
}

export function formatTimelineDay(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '更早';
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfDay = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((startOfToday - startOfDay) / 86400000);
  if (diffDays === 0) return '今天';
  if (diffDays === 1) return '昨天';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function formatTimelineHM(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '--:--';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
