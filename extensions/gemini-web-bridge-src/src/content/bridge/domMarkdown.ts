import { getBehavior, getUserQueryNodes } from './profileRuntime';

export function extractCleanQueryText(el: Element): string {
  const clone = el.cloneNode(true) as HTMLElement;
  clone
    .querySelectorAll('.cdk-visually-hidden, .sr-only, [aria-hidden="true"]')
    .forEach((n) => n.remove());
  return (clone.innerText || clone.textContent || '').trim();
}

export function getUserQueryTexts(): string[] {
  return getUserQueryNodes().map(extractCleanQueryText).filter(Boolean);
}

export function normalizePromptHead(text: string): string {
  return String(text || '')
    .replace(/\s+/g, '')
    .toLowerCase()
    .slice(0, 24);
}

export function promptMatchesQuery(promptHead: string, lastUserHead: string): boolean {
  if (!promptHead || !lastUserHead) return true;
  const probe = promptHead.slice(0, 12);
  const qProbe = lastUserHead.slice(0, 12);
  return (
    lastUserHead.includes(probe) ||
    promptHead.includes(qProbe) ||
    lastUserHead.startsWith(probe) ||
    promptHead.startsWith(qProbe)
  );
}

export function domToMarkdown(node: Node | null): string {
  if (!node) return '';
  if (node.nodeType === Node.TEXT_NODE) {
    return node.nodeValue || '';
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return '';

  const el = node as HTMLElement;
  const tag = el.tagName.toLowerCase();

  if (
    tag === 'button' ||
    tag === 'svg' ||
    tag === 'style' ||
    tag === 'script' ||
    tag === 'model-thoughts' ||
    el.getAttribute('aria-hidden') === 'true' ||
    el.classList.contains('cdk-visually-hidden') ||
    el.classList.contains('sr-only') ||
    el.classList.contains('code-block-decoration') ||
    el.classList.contains('buttons')
  ) {
    return '';
  }

  if (tag === 'code-block' || tag === 'pre') {
    const codeEl = el.querySelector('code') || el;
    let lang = '';
    const langHeader = el.querySelector(
      '.code-block-decoration span, .language-label, [data-test-id="code-language"]'
    );
    if (langHeader && langHeader.textContent) {
      lang = langHeader.textContent.trim().toLowerCase().replace(/[^a-z0-9_+-]/g, '');
    }
    if (!lang && codeEl.className) {
      const m = String(codeEl.className).match(/language-([a-zA-Z0-9_+-]+)/);
      if (m) lang = m[1].toLowerCase();
    }
    const rawCode = (codeEl.textContent || '').replace(/\r\n/g, '\n').replace(/\n+$/, '');
    return `\n\n\`\`\`${lang}\n${rawCode}\n\`\`\`\n\n`;
  }

  const childrenMd = () => Array.from(el.childNodes).map(domToMarkdown).join('');

  if (tag === 'br') return '\n';
  if (tag === 'hr') return '\n\n---\n\n';
  if (tag === 'code') {
    const txt = (el.textContent || '').replace(/`/g, '\\`');
    return `\`${txt}\``;
  }
  if (tag === 'strong' || tag === 'b') {
    const inner = childrenMd().trim();
    return inner ? `**${inner}**` : '';
  }
  if (tag === 'em' || tag === 'i') {
    const inner = childrenMd().trim();
    return inner ? `*${inner}*` : '';
  }
  if (tag === 'a') {
    const href = el.getAttribute('href') || '';
    const inner = childrenMd().trim() || href;
    return href && /^https?:\/\//i.test(href) ? `[${inner}](${href})` : inner;
  }
  if (/^h[1-6]$/.test(tag)) {
    const level = Number(tag[1]);
    const inner = childrenMd().trim();
    return inner ? `\n\n${'#'.repeat(level)} ${inner}\n\n` : '';
  }
  if (tag === 'blockquote') {
    const inner = childrenMd().trim();
    if (!inner) return '';
    return (
      '\n\n' +
      inner
        .split('\n')
        .map((line) => `> ${line}`)
        .join('\n') +
      '\n\n'
    );
  }
  if (tag === 'ul' || tag === 'ol') {
    const items = Array.from(el.children)
      .filter((c) => c.tagName.toLowerCase() === 'li')
      .map((li, idx) => {
        const prefix = tag === 'ol' ? `${idx + 1}. ` : '- ';
        const body = domToMarkdown(li).trim().replace(/\n+/g, '\n  ');
        return `${prefix}${body}`;
      });
    return items.length ? `\n\n${items.join('\n')}\n\n` : '';
  }
  if (tag === 'li') {
    return childrenMd();
  }
  if (tag === 'table') {
    const rows = Array.from(el.querySelectorAll('tr')).map((tr) =>
      Array.from(tr.children).map((cell) =>
        domToMarkdown(cell).trim().replace(/\n+/g, ' ').replace(/\|/g, '\\|')
      )
    );
    if (rows.length === 0) return '';
    const header = `| ${rows[0].join(' | ')} |`;
    const sep = `| ${rows[0].map(() => '---').join(' | ')} |`;
    const body = rows.slice(1).map((r) => `| ${r.join(' | ')} |`).join('\n');
    return `\n\n${header}\n${sep}${body ? `\n${body}` : ''}\n\n`;
  }
  if (tag === 'p' || tag === 'div' || tag === 'section' || tag === 'article') {
    const inner = childrenMd();
    if (!inner.trim()) return '';
    return tag === 'p' ? `\n\n${inner.trim()}\n\n` : `${inner}\n`;
  }
  return childrenMd();
}

export function extractNodeText(node: Element | null): string {
  if (!node) return '';
  if (getBehavior().response_format === 'inner_text') {
    return ((node as HTMLElement).innerText || node.textContent || '').trim();
  }
  try {
    const md = domToMarkdown(node)
      .replace(/\n{3,}/g, '\n\n')
      .trim();
    if (md) return md;
  } catch {
    // Fallback to plain text if DOM structure is unexpected
  }
  return ((node as HTMLElement).innerText || node.textContent || '').trim();
}
