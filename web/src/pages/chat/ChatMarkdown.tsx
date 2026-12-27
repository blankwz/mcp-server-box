import React, { memo, useEffect, useId, useMemo, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import remarkMath from 'remark-math';
import rehypeHighlight from 'rehype-highlight';
import rehypeKatex from 'rehype-katex';
import 'katex/dist/katex.min.css';
import { Button, Space, message } from 'antd';
import {
  CheckOutlined,
  CodeOutlined,
  CopyOutlined,
  DownOutlined,
  DownloadOutlined,
  EyeOutlined,
  UpOutlined,
} from '@ant-design/icons';
import { triggerTextDownload } from './chatTypes';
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

function MermaidBlock({ rawCode }: { rawCode: string }) {
  const reactId = useId().replace(/[^a-zA-Z0-9_-]/g, '');
  const [svg, setSvg] = useState<string>('');
  const [renderError, setRenderError] = useState<string | null>(null);
  const [showSource, setShowSource] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let cancelled = false;
    const code = rawCode.trim();
    if (!code) return;

    const timer = window.setTimeout(async () => {
      try {
        const mod = await import('mermaid');
        const mermaid = mod.default;
        const isDark = document.documentElement.getAttribute('data-theme') === 'dark';
        mermaid.initialize({
          startOnLoad: false,
          securityLevel: 'strict',
          theme: isDark ? 'dark' : 'default',
        });
        const uniqueId = `mmd_${reactId}_${Date.now()}`;
        const { svg: rendered } = await mermaid.render(uniqueId, code);
        if (!cancelled) {
          setSvg(rendered);
          setRenderError(null);
        }
      } catch (err: any) {
        if (!cancelled) {
          setRenderError(err?.message || '图表语法解析中...');
        }
      }
    }, 180);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [rawCode, reactId]);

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
          <span className="mb-mono">mermaid</span>
          <span className="mb-tertiary">{svg && !renderError ? '图表预览' : '源码'}</span>
        </Space>
        <Space size={4}>
          {svg && !renderError && (
            <>
              <Button
                type="text"
                size="small"
                icon={showSource ? <EyeOutlined /> : <CodeOutlined />}
                onClick={() => setShowSource((v) => !v)}
              >
                {showSource ? '图表' : '源码'}
              </Button>
              <Button
                type="text"
                size="small"
                icon={<DownloadOutlined />}
                onClick={() => triggerTextDownload('diagram.svg', svg, 'image/svg+xml;charset=utf-8')}
              >
                SVG
              </Button>
            </>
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
      {!showSource && svg && !renderError ? (
        <div
          className={styles.mermaidCanvas}
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      ) : (
        <pre className={styles.codeFencePre}>
          <code>{rawCode}</code>
        </pre>
      )}
    </div>
  );
}

function CodeFence({ lang, rawCode, children }: CodeFenceProps) {
  const [copied, setCopied] = useState(false);
  const lineCount = useMemo(() => (rawCode ? rawCode.split('\n').length : 0), [rawCode]);
  const isLong = lineCount > 12;
  const [collapsed, setCollapsed] = useState(() => lineCount > 12);

  if (lang.toLowerCase() === 'mermaid') {
    return <MermaidBlock rawCode={rawCode} />;
  }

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
        remarkPlugins={[remarkGfm, remarkMath]}
        rehypePlugins={[
          [rehypeHighlight, { ignoreMissing: true, detect: true }],
          [rehypeKatex, { strict: false }],
        ]}
        components={{
          a({ href, children, ...props }) {
            const safeHref =
              href && /^(https?:|mailto:|#)/i.test(href.trim()) ? href : undefined;
            return (
              <a {...props} href={safeHref} target="_blank" rel="noopener noreferrer">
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
