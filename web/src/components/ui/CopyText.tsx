import { useState } from 'react';
import { Tooltip } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';
import styles from './ui.module.css';

export interface CopyTextProps {
  text: string;
  displayText?: string;
  mono?: boolean;
  middleTruncate?: number;
}

export function truncateMiddle(str: string, maxLen: number): string {
  if (str.length <= maxLen || maxLen < 10) return str;
  const keep = Math.floor((maxLen - 1) / 2);
  return `${str.slice(0, keep)}…${str.slice(str.length - keep)}`;
}

export function CopyText({
  text,
  displayText,
  mono = true,
  middleTruncate,
}: CopyTextProps) {
  const [copied, setCopied] = useState(false);

  const rawShown = displayText ?? text;
  const shown = middleTruncate ? truncateMiddle(rawShown, middleTruncate) : rawShown;

  const handleCopy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // silent
    }
  };

  return (
    <span className={styles.copyWrap} title={text}>
      <span className={mono ? `${styles.copyValue} ${styles.copyMono}` : styles.copyValue}>
        {shown}
      </span>
      <Tooltip title={copied ? '已复制' : '复制'}>
        <button
          type="button"
          className={copied ? `${styles.copyIconBtn} ${styles.copyIconOk}` : styles.copyIconBtn}
          onClick={handleCopy}
          aria-label={copied ? '已复制' : '复制文本'}
        >
          {copied ? <CheckOutlined /> : <CopyOutlined />}
        </button>
      </Tooltip>
    </span>
  );
}
