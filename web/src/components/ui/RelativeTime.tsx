import React from 'react';
import { Tooltip } from 'antd';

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

export const RelativeTime: React.FC<RelativeTimeProps> = ({ value, className }) => {
  const { relative, absolute } = formatRelativeTime(value);
  return (
    <Tooltip title={absolute}>
      <span className={className || 'text-12 text-secondary'}>{relative}</span>
    </Tooltip>
  );
};
