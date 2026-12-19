import React, { useState } from 'react';
import { Button, message } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';

interface CodeFenceProps {
  lang: string;
  code: string;
}

const CodeFence: React.FC<CodeFenceProps> = ({ lang, code }) => {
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
    <div
      style={{
        margin: '8px 0',
        borderRadius: 8,
        border: '1px solid var(--border-secondary)',
        overflow: 'hidden',
        background: 'var(--bg-subtle)',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '4px 10px',
          borderBottom: '1px solid var(--border-secondary)',
          fontSize: 11,
          color: 'var(--text-secondary)',
        }}
      >
        <span className="font-mono">{lang || 'code'}</span>
        <Button
          type="text"
          size="small"
          icon={copied ? <CheckOutlined className="text-success" /> : <CopyOutlined />}
          onClick={handleCopy}
          style={{ fontSize: 11, height: 22 }}
        >
          {copied ? '已复制' : '复制'}
        </Button>
      </div>
      <pre
        className="font-mono"
        style={{
          margin: 0,
          padding: '10px 12px',
          fontSize: 12,
          lineHeight: 1.55,
          overflowX: 'auto',
          whiteSpace: 'pre',
        }}
      >
        <code>{code}</code>
      </pre>
    </div>
  );
};

function renderInline(text: string): React.ReactNode[] {
  // Split inline code `...` first, then bold **...**
  const parts = text.split(/(`[^`\n]+`)/g);
  const out: React.ReactNode[] = [];
  parts.forEach((part, i) => {
    if (part.startsWith('`') && part.endsWith('`') && part.length >= 2) {
      out.push(
        <code
          key={`c-${i}`}
          className="font-mono"
          style={{
            padding: '1px 5px',
            borderRadius: 4,
            fontSize: '0.9em',
            background: 'var(--bg-subtle)',
            border: '1px solid var(--border-secondary)',
          }}
        >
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
      <Tag
        key={`${blockKey}-list-${idx}`}
        style={{ margin: '6px 0', paddingLeft: 20, lineHeight: 1.65 }}
      >
        {listItems.items.map((it, k) => (
          <li key={k} style={{ marginBottom: 2 }}>
            {renderInline(it)}
          </li>
        ))}
      </Tag>
    );
    listItems = null;
  };

  lines.forEach((rawLine, idx) => {
    const line = rawLine;
    const headingMatch = line.match(/^(#{1,4})\s+(.+)$/);
    if (headingMatch) {
      flushList(idx);
      const level = headingMatch[1].length;
      const fontSize = level === 1 ? 17 : level === 2 ? 15 : 14;
      elements.push(
        <div
          key={`${blockKey}-h-${idx}`}
          style={{
            fontSize,
            fontWeight: 600,
            margin: '10px 0 4px',
            color: 'var(--text-primary)',
          }}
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
      elements.push(<div key={`${blockKey}-sp-${idx}`} style={{ height: 6 }} />);
      return;
    }

    if (line.startsWith('> ')) {
      elements.push(
        <blockquote
          key={`${blockKey}-bq-${idx}`}
          style={{
            margin: '6px 0',
            padding: '4px 10px',
            borderLeft: '3px solid var(--color-primary)',
            color: 'var(--text-secondary)',
            background: 'var(--bg-subtle)',
            borderRadius: '0 4px 4px 0',
          }}
        >
          {renderInline(line.slice(2))}
        </blockquote>
      );
      return;
    }

    elements.push(
      <div key={`${blockKey}-p-${idx}`} style={{ lineHeight: 1.65, marginBottom: 2 }}>
        {renderInline(line)}
      </div>
    );
  });

  flushList(lines.length);
  return <React.Fragment key={blockKey}>{elements}</React.Fragment>;
}

export const ChatMarkdown: React.FC<{ content: string }> = ({ content }) => {
  if (!content) return null;

  // Split by fenced code blocks ```lang\n...\n```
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
    <div className="text-13 text-primary" style={{ wordBreak: 'break-word' }}>
      {segments.map((seg, idx) =>
        seg.kind === 'code' ? (
          <CodeFence key={`cf-${idx}`} lang={seg.lang || ''} code={seg.body} />
        ) : (
          renderTextBlock(seg.body, `tb-${idx}`)
        )
      )}
    </div>
  );
};
