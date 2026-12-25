import { useEffect, useRef, useState } from 'react';
import { Tooltip, message } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';
import { copyTextToClipboard } from '../../utils/clipboard';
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
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const rawShown = displayText ?? text;
  const shown = middleTruncate ? truncateMiddle(rawShown, middleTruncate) : rawShown;

  const triggerCopy = async () => {
    const ok = await copyTextToClipboard(text);
    if (ok) {
      setCopied(true);
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
      timerRef.current = window.setTimeout(() => {
        setCopied(false);
        timerRef.current = null;
      }, 1500);
    } else {
      message.error('复制失败，请手动选中复制');
    }
  };

  const handleCopy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    await triggerCopy();
  };

  const handleValueClick = async (e: React.MouseEvent) => {
    if (typeof window !== 'undefined' && window.getSelection()?.toString()) {
      return;
    }
    e.stopPropagation();
    await triggerCopy();
  };

  return (
    <span className={styles.copyWrap} title={copied ? '已复制到剪贴板' : `点击复制：${text}`}>
      <span
        className={
          mono
            ? `${styles.copyValue} ${styles.copyMono} ${styles.copyValueClickable}`
            : `${styles.copyValue} ${styles.copyValueClickable}`
        }
        onClick={handleValueClick}
      >
        {shown}
      </span>
      <Tooltip title={copied ? '已复制' : '复制'}>
        <button
          type="button"
          className={copied ? `${styles.copyIconBtn} ${styles.copyIconOk}` : styles.copyIconBtn}
          onClick={handleCopy}
          aria-label={copied ? '已复制' : '复制文本'}
        >
          {copied ? <CheckOutlined className={styles.copyCheckPop} /> : <CopyOutlined />}
        </button>
      </Tooltip>
    </span>
  );
}
