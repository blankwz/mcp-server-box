/**
 * Adapted from LodyAI/Lody (Apache-2.0):
 * packages/components/src/lib/pasted-text-draft.ts
 *
 * Automatically collapses large pasted text (> 1024 chars) into removable,
 * inspectable chips in the chat composer, and expands them cleanly on send.
 */

export interface PastedTextDraft {
  id: string;
  text: string;
  displayText: string;
  lineCount: number;
  charCount: number;
  kind?: 'pasted_text' | 'message_quote';
}

export const LARGE_PASTED_TEXT_MIN_CHAR_COUNT = 1024;
export const PASTED_TEXT_FILE_MIN_CHAR_COUNT = 50_000;
export const PASTED_TEXT_FILE_NAME = 'pasted-text.txt';

export const createPastedTextFile = (text: string): File =>
  new File([text], PASTED_TEXT_FILE_NAME, { type: 'text/plain' });

export const createPastedTextDraftId = (): string => {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(36).slice(2)}`;
};

export const normalizePastedTextDraft = (text: string): string => text.replace(/\r\n?/g, '\n');

export const getPastedTextCharacterCount = (text: string): number =>
  normalizePastedTextDraft(text).trim().length;

export const getPastedTextLineCount = (text: string): number => {
  const normalized = normalizePastedTextDraft(text).trim();
  if (!normalized) {
    return 0;
  }
  return normalized.split('\n').length;
};

export const isPastedTextTooLarge = (text: string): boolean =>
  getPastedTextCharacterCount(text) >= PASTED_TEXT_FILE_MIN_CHAR_COUNT;

export const isLargePastedText = (text: string): boolean => {
  const characterCount = getPastedTextCharacterCount(text);
  return characterCount > LARGE_PASTED_TEXT_MIN_CHAR_COUNT;
};

export const shouldCapturePastedTextDraft = (text: string): boolean => isLargePastedText(text);

export function createPastedTextDraft(
  rawText: string,
  index: number,
  kind: 'pasted_text' | 'message_quote' = 'pasted_text'
): PastedTextDraft {
  const text = normalizePastedTextDraft(rawText).trim();
  const lineCount = getPastedTextLineCount(text);
  const charCount = getPastedTextCharacterCount(text);
  const labelPrefix = kind === 'message_quote' ? '引用片段' : `粘贴文本 #${index}`;
  const charLabel = charCount >= 1000 ? `${(charCount / 1000).toFixed(1)}K` : String(charCount);
  return {
    id: createPastedTextDraftId(),
    text,
    displayText: `${labelPrefix} · ${lineCount} 行 · ${charLabel} 字`,
    lineCount,
    charCount,
    kind,
  };
}

export function formatExpandedPastedDrafts(drafts: readonly PastedTextDraft[]): string {
  if (drafts.length === 0) return '';
  return drafts
    .map((d, idx) => {
      const heading =
        d.kind === 'message_quote'
          ? `[引用内容 #${idx + 1}]`
          : `[粘贴内容 #${idx + 1}（${d.lineCount} 行，${d.charCount} 字）]`;
      return `${heading}\n\`\`\`\n${d.text}\n\`\`\``;
    })
    .join('\n\n');
}
