/**
 * Adapted from LodyAI/Lody (Apache-2.0):
 * packages/components/src/lib/file-drop.ts
 *
 * Handles OS drag-and-drop transfers, distinguishes files vs directories,
 * separates image attachments from text/code files, and filters rendered
 * clipboard bitmaps when pasting rich text from Office apps.
 */

export const SESSION_IMAGE_ALLOWED_MIME_TYPES = [
  'image/png',
  'image/jpeg',
  'image/jpg',
  'image/gif',
  'image/webp',
] as const;

type FileTransferItem = Pick<DataTransferItem, 'kind' | 'getAsFile'> & {
  webkitGetAsEntry?: () => Pick<FileSystemEntry, 'isDirectory'> | null;
};

type FileDropDataTransfer = {
  types?: ArrayLike<string> | Iterable<string>;
  items?: ArrayLike<FileTransferItem> | Iterable<FileTransferItem>;
  files?: ArrayLike<File> | Iterable<File>;
};

let supportedImageMimeTypes: ReadonlySet<string> | undefined;

export const isSupportedImage = (file: File): boolean => {
  supportedImageMimeTypes ??= new Set<string>(SESSION_IMAGE_ALLOWED_MIME_TYPES);
  return supportedImageMimeTypes.has(file.type.trim().toLowerCase());
};

export type DroppedTransfer = {
  files: File[];
  directories: File[];
};

const toArray = <T>(value: ArrayLike<T> | Iterable<T> | null | undefined): T[] => {
  if (!value) {
    return [];
  }
  return Array.from(value);
};

export const hasFileTransfer = (
  dataTransfer: Pick<FileDropDataTransfer, 'types'> | null | undefined
): boolean => {
  if (!dataTransfer) {
    return false;
  }
  return toArray(dataTransfer.types).some((type) => type === 'Files');
};

export const readDroppedTransfer = (
  dataTransfer: Pick<FileDropDataTransfer, 'items' | 'files'>
): DroppedTransfer => {
  const files: File[] = [];
  const directories: File[] = [];
  for (const item of toArray<FileTransferItem>(dataTransfer.items)) {
    if (item.kind !== 'file') continue;
    const file = item.getAsFile();
    if (!file) continue;
    if (item.webkitGetAsEntry?.()?.isDirectory) {
      directories.push(file);
    } else {
      files.push(file);
    }
  }

  if (files.length > 0 || directories.length > 0) {
    return { files, directories };
  }

  return { files: toArray<File>(dataTransfer.files), directories: [] };
};

export const splitImageAndFileAttachments = (
  files: File[]
): { images: File[]; attachments: File[] } => {
  return {
    images: files.filter(isSupportedImage),
    attachments: files.filter((file) => !isSupportedImage(file)),
  };
};

const RENDERED_CLIPBOARD_IMAGE_NAME = /^image\.(png|jpe?g|gif|webp|tiff?|bmp)$/i;

const isRenderedClipboardImage = (file: File): boolean => {
  const name = file.name.trim();
  return (
    file.type.trim().toLowerCase().startsWith('image/') &&
    (name === '' || RENDERED_CLIPBOARD_IMAGE_NAME.test(name))
  );
};

export type PastedClipboardFiles = {
  files: File[];
  renderedImages: File[];
};

export const selectPastedClipboardFiles = ({
  text,
  files,
}: {
  text: string;
  files: File[];
}): PastedClipboardFiles => {
  if (text.trim() === '') {
    return { files, renderedImages: [] };
  }
  return {
    files: files.filter((file) => !isRenderedClipboardImage(file)),
    renderedImages: files.filter(isRenderedClipboardImage),
  };
};

export interface LocalAttachmentDraft {
  id: string;
  name: string;
  size: number;
  kind: 'text' | 'image';
  content?: string;
  previewUrl?: string;
  truncated?: boolean;
}

const MAX_TEXT_ATTACHMENT_BYTES = 120_000;
const BINARY_FILE_EXT_RE =
  /\.(exe|dll|so|dylib|bin|zip|tar|gz|7z|rar|pdf|docx?|xlsx?|pptx?|mp3|mp4|mov|avi|mkv|wav|woff2?|ttf|otf|ico|sqlite|db)$/i;

export async function readLocalFileAsDraft(file: File): Promise<LocalAttachmentDraft> {
  const id =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now()}-${Math.random().toString(36).slice(2)}`;

  if (isSupportedImage(file)) {
    const previewUrl = URL.createObjectURL(file);
    return {
      id,
      name: file.name || 'image.png',
      size: file.size,
      kind: 'image',
      previewUrl,
    };
  }

  if (BINARY_FILE_EXT_RE.test(file.name)) {
    throw new Error(`暂不支持直接读取二进制文件：${file.name}`);
  }

  const slice = file.size > MAX_TEXT_ATTACHMENT_BYTES ? file.slice(0, MAX_TEXT_ATTACHMENT_BYTES) : file;
  const rawText = await slice.text();
  if (rawText.includes('\u0000')) {
    throw new Error(`检测到二进制内容，无法作为文本附带：${file.name}`);
  }
  const truncated = file.size > MAX_TEXT_ATTACHMENT_BYTES;
  return {
    id,
    name: file.name || 'attachment.txt',
    size: file.size,
    kind: 'text',
    content: rawText,
    truncated,
  };
}

export function formatExpandedLocalAttachments(attachments: readonly LocalAttachmentDraft[]): string {
  if (attachments.length === 0) return '';
  return attachments
    .map((att) => {
      if (att.kind === 'image') {
        return `[已附带本地图片：${att.name}（${(att.size / 1024).toFixed(1)} KB）]`;
      }
      const note = att.truncated ? '（已截断前 120K 字符）' : '';
      return `[已附带本地文件：${att.name}${note}]\n\`\`\`\n${att.content || ''}\n\`\`\``;
    })
    .join('\n\n');
}
