import { useEffect, useRef, useState } from 'react';
import { Button, Tooltip, message } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';
import { copyTextToClipboard } from '../../utils/clipboard';
import styles from './ui.module.css';

export interface CodeBlockProps {
  code: string;
  language?: string;
  title?: string;
  maxHeight?: number;
}

export function CodeBlock({
  code,
  language,
  title,
  maxHeight,
}: CodeBlockProps) {
  const [copied, setCopied] = useState(false);
  const [wrap, setWrap] = useState(true);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const lineCount = code ? code.split('\n').length : 0;

  const handleCopy = async () => {
    const ok = await copyTextToClipboard(code);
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

  return (
    <div className={styles.codeBlock}>
      <div className={styles.codeHeader}>
        <span className={styles.codeHeaderLeft}>
          <span className="mb-mono">{title || language || 'code'}</span>
          {lineCount > 1 && <span className={styles.codeMeta}>{lineCount} 行</span>}
        </span>
        <span className={styles.codeHeaderActions}>
          <Button type="text" size="small" onClick={() => setWrap((w) => !w)}>
            {wrap ? '不换行' : '自动换行'}
          </Button>
          <Tooltip title={copied ? '已复制' : '复制'}>
            <Button
              type="text"
              size="small"
              icon={
                copied ? (
                  <CheckOutlined className={`mb-success ${styles.copyCheckPop}`} />
                ) : (
                  <CopyOutlined />
                )
              }
              onClick={handleCopy}
            >
              {copied ? '已复制' : '复制'}
            </Button>
          </Tooltip>
        </span>
      </div>
      <pre
        className={wrap ? styles.codePre : `${styles.codePre} ${styles.codePreNoWrap}`}
        style={maxHeight ? { maxHeight, overflowY: 'auto' } : undefined}
      >
        {code}
      </pre>
    </div>
  );
}
