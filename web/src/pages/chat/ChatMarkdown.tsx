import React, { memo, useMemo, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import rehypeHighlight from 'rehype-highlight';
import { Button, Space, message } from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DownOutlined,
  UpOutlined,
} from '@ant-design/icons';
import styles from './chatWorkspace.module.css';

interface CodeFenceProps {
  lang: string;
  rawCode: string;
  children: React.ReactNode;
}

function extractText(node: React.ReactNode): string {
  if (typeof node === 'string' || typeof node === 'number') return String(node);
  if (Array.isArray(node)) return node.map(extractText).join('');
  if (React.isValidElement(node)) {
    const props = node.props as { children?: React.ReactNode };
    return extractText(props.children);
  }
  return '';
}

function CodeFence({ lang, rawCode, children }: CodeFenceProps) {
  const [copied, setCopied] = useState(false);
  const lineCount = useMemo(() => (rawCode ? rawCode.split('\n').length : 0), [rawCode]);
  const isLong = lineCount > 24;
  const [collapsed, setCollapsed] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(rawCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      message.error('复制失败');
    }
  };

  return (
    <div className={styles.codeFence}>
      <div className={styles.codeFenceHead}>
        <Space size={8}>
          <span className="mb-mono">{lang || 'text'}</span>
          {lineCount > 1 && <span className="mb-tertiary">{lineCount} 行</span>}
        </Space>
        <Space size={4}>
          {isLong && (
            <Button
              type="text"
              size="small"
              icon={collapsed ? <DownOutlined /> : <UpOutlined />}
              onClick={() => setCollapsed((v) => !v)}
            >
              {collapsed ? '展开' : '折叠'}
            </Button>
          )}
          <Button
            type="text"
            size="small"
            icon={copied ? <CheckOutlined className="mb-success" /> : <CopyOutlined />}
            onClick={handleCopy}
          >
            {copied ? '已复制' : '复制'}
          </Button>
        </Space>
      </div>
      <pre
        className={
          collapsed
            ? `${styles.codeFencePre} ${styles.codeFencePreCollapsed}`
            : styles.codeFencePre
        }
      >
        {children}
      </pre>
    </div>
  );
}

export const ChatMarkdown = memo(function ChatMarkdown({ content }: { content: string }) {
  if (!content) return null;

  return (
    <div className={styles.mdRoot}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[[rehypeHighlight, { ignoreMissing: true, detect: true }]]}
        components={{
          a({ href, children, ...props }) {
            const safeHref =
              href && /^(https?:|mailto:|#)/i.test(href.trim()) ? href : undefined;
            return (
              <a
                {...props}
                href={safeHref}
                target="_blank"
                rel="noopener noreferrer"
              >
                {children}
              </a>
            );
          },
          table({ children }) {
            return (
              <div className={styles.mdTableWrap}>
                <table className={styles.mdTable}>{children}</table>
              </div>
            );
          },
          pre({ children }) {
            const codeChild = React.Children.toArray(children)[0];
            let lang = '';
            let rawCode = '';
            if (React.isValidElement(codeChild)) {
              const codeProps = codeChild.props as {
                className?: string;
                children?: React.ReactNode;
              };
              const cls = codeProps.className || '';
              const m = cls.match(/language-([a-zA-Z0-9_+-]+)/);
              if (m) lang = m[1];
              rawCode = extractText(codeProps.children).replace(/\n$/, '');
            } else {
              rawCode = extractText(children).replace(/\n$/, '');
            }
            return (
              <CodeFence lang={lang} rawCode={rawCode}>
                {children}
              </CodeFence>
            );
          },
          code({ className, children, ...props }) {
            const isBlock = Boolean(className && /language-|hljs/.test(className));
            if (isBlock) {
              return (
                <code className={className} {...props}>
                  {children}
                </code>
              );
            }
            return (
              <code className={styles.mdInlineCode} {...props}>
                {children}
              </code>
            );
          },
        }}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
});
