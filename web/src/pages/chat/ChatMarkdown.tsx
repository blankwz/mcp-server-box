import React, { useState } from 'react';
import { Button, message } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';
import styles from '../devPages.module.css';

interface CodeFenceProps {
  lang: string;
  code: string;
}

function CodeFence({ lang, code }: CodeFenceProps) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      message.error('复制失败');
    }
  };

  return (
    <div className={styles.codeFence}>
      <div className={styles.codeFenceHead}>
        <span className="mb-mono">{lang || 'code'}</span>
        <Button
          type="text"
          size="small"
          icon={copied ? <CheckOutlined className="mb-success" /> : <CopyOutlined />}
          onClick={handleCopy}
        >
          {copied ? '已复制' : '复制'}
        </Button>
      </div>
      <pre className={styles.codeFencePre}>
        <code>{code}</code>
      </pre>
    </div>
  );
}

function renderInline(text: string): React.ReactNode[] {
  const parts = text.split(/(`[^`\n]+`)/g);
  const out: React.ReactNode[] = [];
  parts.forEach((part, i) => {
    if (part.startsWith('`') && part.endsWith('`') && part.length >= 2) {
      out.push(
        <code key={`c-${i}`} className={styles.inlineCode}>
          {part.slice(1, -1)}
        </code>
      );
      return;
    }
    const boldParts = part.split(/(\*\*[^*\n]+\*\*)/g);
    boldParts.forEach((bp, j) => {
      if (bp.startsWith('**') && bp.endsWith('**') && bp.length >= 4) {
        out.push(<strong key={`b-${i}-${j}`}>{bp.slice(2, -2)}</strong>);
      } else if (bp) {
        out.push(<React.Fragment key={`t-${i}-${j}`}>{bp}</React.Fragment>);
      }
    });
  });
  return out;
}

function renderTextBlock(block: string, blockKey: string): React.ReactNode {
  const lines = block.split('\n');
  const elements: React.ReactNode[] = [];
  let listItems: { ordered: boolean; items: string[] } | null = null;

  const flushList = (idx: number) => {
    if (!listItems) return;
    const Tag = listItems.ordered ? 'ol' : 'ul';
    elements.push(
      <Tag key={`${blockKey}-list-${idx}`} className={styles.mdList}>
        {listItems.items.map((it, k) => (
          <li key={k}>{renderInline(it)}</li>
        ))}
      </Tag>
    );
    listItems = null;
  };

  lines.forEach((line, idx) => {
    const headingMatch = line.match(/^(#{1,4})\s+(.+)$/);
    if (headingMatch) {
      flushList(idx);
      const level = headingMatch[1].length;
      elements.push(
        <div
          key={`${blockKey}-h-${idx}`}
          className={level <= 2 ? styles.mdHeading1 : styles.mdHeading2}
        >
          {renderInline(headingMatch[2])}
        </div>
      );
      return;
    }

    const ulMatch = line.match(/^\s*[-*•]\s+(.+)$/);
    if (ulMatch) {
      if (!listItems || listItems.ordered) {
        flushList(idx);
        listItems = { ordered: false, items: [] };
      }
      listItems.items.push(ulMatch[1]);
      return;
    }

    const olMatch = line.match(/^\s*\d+\.\s+(.+)$/);
    if (olMatch) {
      if (!listItems || !listItems.ordered) {
        flushList(idx);
        listItems = { ordered: true, items: [] };
      }
      listItems.items.push(olMatch[1]);
      return;
    }

    flushList(idx);

    if (!line.trim()) {
      elements.push(<div key={`${blockKey}-sp-${idx}`} className={styles.mdSpacer} />);
      return;
    }

    if (line.startsWith('> ')) {
      elements.push(
        <blockquote key={`${blockKey}-bq-${idx}`} className={styles.mdBlockquote}>
          {renderInline(line.slice(2))}
        </blockquote>
      );
      return;
    }

    elements.push(
      <div key={`${blockKey}-p-${idx}`} className={styles.mdPara}>
        {renderInline(line)}
      </div>
    );
  });

  flushList(lines.length);
  return <React.Fragment key={blockKey}>{elements}</React.Fragment>;
}

export function ChatMarkdown({ content }: { content: string }) {
  if (!content) return null;

  const segments: { kind: 'text' | 'code'; lang?: string; body: string }[] = [];
  const regex = /```([a-zA-Z0-9_+-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(content)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ kind: 'text', body: content.slice(lastIndex, match.index) });
    }
    segments.push({
      kind: 'code',
      lang: match[1] || '',
      body: match[2].replace(/\n$/, ''),
    });
    lastIndex = regex.lastIndex;
  }
  if (lastIndex < content.length) {
    segments.push({ kind: 'text', body: content.slice(lastIndex) });
  }

  return (
    <div className={`mb-text-sm mb-text ${styles.mdRoot}`}>
      {segments.map((seg, idx) =>
        seg.kind === 'code' ? (
          <CodeFence key={`cf-${idx}`} lang={seg.lang || ''} code={seg.body} />
        ) : (
          renderTextBlock(seg.body, `tb-${idx}`)
        )
      )}
    </div>
  );
}
