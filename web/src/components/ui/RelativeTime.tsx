import { useEffect, useState } from 'react';
import { Tooltip } from 'antd';

// Single shared 30s ticker across all mounted RelativeTime instances (zero per-row timers).
const listeners = new Set<() => void>();
let sharedTimer: number | null = null;

function subscribeClock(cb: () => void): () => void {
  listeners.add(cb);
  if (sharedTimer === null && typeof window !== 'undefined') {
    sharedTimer = window.setInterval(() => {
      if (document.visibilityState === 'visible') {
        listeners.forEach((fn) => fn());
      }
    }, 30_000);
  }
  return () => {
    listeners.delete(cb);
    if (listeners.size === 0 && sharedTimer !== null) {
      window.clearInterval(sharedTimer);
      sharedTimer = null;
    }
  };
}

export function formatRelativeTime(isoOrDate?: string | null): {
  relative: string;
  absolute: string;
} {
  if (!isoOrDate) return { relative: '-', absolute: '-' };
  const date = new Date(isoOrDate);
  if (Number.isNaN(date.getTime())) {
    return { relative: isoOrDate, absolute: isoOrDate };
  }
  const absolute = date.toLocaleString('zh-CN', { hour12: false });
  const diffSec = Math.floor((Date.now() - date.getTime()) / 1000);
  if (diffSec < 0) {
    const abs = Math.abs(diffSec);
    if (abs < 60) return { relative: '即将', absolute };
    if (abs < 3600) return { relative: `${Math.floor(abs / 60)} 分钟后`, absolute };
    if (abs < 86400) return { relative: `${Math.floor(abs / 3600)} 小时后`, absolute };
    return { relative: `${Math.floor(abs / 86400)} 天后`, absolute };
  }
  if (diffSec < 10) return { relative: '刚刚', absolute };
  if (diffSec < 60) return { relative: `${diffSec} 秒前`, absolute };
  if (diffSec < 3600) return { relative: `${Math.floor(diffSec / 60)} 分钟前`, absolute };
  if (diffSec < 86400) return { relative: `${Math.floor(diffSec / 3600)} 小时前`, absolute };
  if (diffSec < 2592000) return { relative: `${Math.floor(diffSec / 86400)} 天前`, absolute };
  return { relative: absolute.split(' ')[0] || absolute, absolute };
}

export interface RelativeTimeProps {
  value?: string | null;
  className?: string;
}

export function RelativeTime({ value, className }: RelativeTimeProps) {
  const [, setTick] = useState(0);

  useEffect(() => {
    if (!value) return;
    return subscribeClock(() => setTick((t) => t + 1));
  }, [value]);

  const { relative, absolute } = formatRelativeTime(value);
  return (
    <Tooltip title={absolute}>
      <span className={className || 'mb-text-xs mb-tertiary mb-tabular'}>{relative}</span>
    </Tooltip>
  );
}
