import { useState } from 'react';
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

  const handleCopy = async () => {
    const ok = await copyTextToClipboard(code);
    if (ok) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } else {
      message.error('复制失败，请手动选中复制');
    }
  };

  return (
    <div className={styles.codeBlock}>
      <div className={styles.codeHeader}>
        <span className="mb-mono">{title || language || 'code'}</span>
        <Tooltip title={copied ? '已复制' : '复制'}>
          <Button
            type="text"
            size="small"
            icon={copied ? <CheckOutlined className="mb-success" /> : <CopyOutlined />}
            onClick={handleCopy}
          >
            {copied ? '已复制' : '复制'}
          </Button>
        </Tooltip>
      </div>
      <pre
        className={styles.codePre}
        style={maxHeight ? { maxHeight, overflowY: 'auto' } : undefined}
      >
        {code}
      </pre>
    </div>
  );
}
