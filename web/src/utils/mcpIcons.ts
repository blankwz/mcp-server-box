export interface PresetMcpIcon {
  id: string;
  name: string;
  desc: string;
  dataUri: string;
  publicUrl: string;
}

function svgToDataUri(svg: string): string {
  const bytes = new TextEncoder().encode(svg.trim());
  let binary = '';
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  return `data:image/svg+xml;base64,${btoa(binary)}`;
}

/**
 * Convert common Google Drive share links into direct `lh3.googleusercontent.com` image URLs
 * permitted by Gemini Web's `img-src` Content Security Policy.
 */
export function normalizeGoogleDriveIconUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  const fileMatch = trimmed.match(
    /^https?:\/\/drive\.google\.com\/file\/d\/([A-Za-z0-9_-]{10,})(?:\/|\?|$)/i
  );
  if (fileMatch) {
    return `https://lh3.googleusercontent.com/d/${fileMatch[1]}=s128`;
  }
  const idMatch = trimmed.match(
    /^https?:\/\/drive\.google\.com\/(?:open|uc)\?[^#]*\bid=([A-Za-z0-9_-]{10,})/i
  );
  if (idMatch) {
    return `https://lh3.googleusercontent.com/d/${idMatch[1]}=s128`;
  }
  return raw;
}

export const PRESET_MCP_ICONS: PresetMcpIcon[] = [
  {
    id: 'mcp-cube',
    name: '经典魔方蓝',
    desc: '默认 MCP Box 几何立方体（Google Drive 托管直链，兼容 Gemini CSP）',
    publicUrl: 'https://lh3.googleusercontent.com/d/1Gz-APAcv5gu7_IqskQeLnAtm3le15pE4=s128',
    dataUri: svgToDataUri(`
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
        <defs>
          <linearGradient id="g1" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stop-color="#4F46E5"/>
            <stop offset="100%" stop-color="#2563EB"/>
          </linearGradient>
        </defs>
        <rect width="64" height="64" rx="16" fill="url(#g1)"/>
        <path d="M32 14L48 23V41L32 50L16 41V23L32 14Z" fill="none" stroke="#FFFFFF" stroke-width="3.2" stroke-linejoin="round"/>
        <path d="M32 14V32M32 32L48 23M32 32L16 23M32 32V50" stroke="#FFFFFF" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" opacity="0.9"/>
      </svg>
    `),
  },
  {
    id: 'terminal-geek',
    name: '终端极客',
    desc: '暗黑终端命令行风格（Google Drive 托管直链，兼容 Gemini CSP）',
    publicUrl: 'https://lh3.googleusercontent.com/d/1TdSCzEYwgCiJApf1jhG_sINYRF4diZqe=s128',
    dataUri: svgToDataUri(`
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
        <defs>
          <linearGradient id="g2" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stop-color="#1E293B"/>
            <stop offset="100%" stop-color="#0F172A"/>
          </linearGradient>
        </defs>
        <rect width="64" height="64" rx="16" fill="url(#g2)"/>
        <rect x="6" y="6" width="52" height="52" rx="12" fill="none" stroke="#334155" stroke-width="1.5"/>
        <path d="M18 23L28 32L18 41" fill="none" stroke="#34D399" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>
        <line x1="33" y1="41" x2="46" y2="41" stroke="#38BDF8" stroke-width="4" stroke-linecap="round"/>
      </svg>
    `),
  },
  {
    id: 'minimal-dark',
    name: '极简节点',
    desc: '黑白极简拓扑连接徽章（Google Drive 托管直链，兼容 Gemini CSP）',
    publicUrl: 'https://lh3.googleusercontent.com/d/1O0kFH0N87kSbcKZgqU4LS_MSYNJHKJa_=s128',
    dataUri: svgToDataUri(`
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
        <rect width="64" height="64" rx="16" fill="#18181B"/>
        <circle cx="20" cy="42" r="4.5" fill="#FFFFFF"/>
        <circle cx="32" cy="20" r="4.5" fill="#FFFFFF"/>
        <circle cx="44" cy="42" r="4.5" fill="#FFFFFF"/>
        <path d="M22.2 38L29.8 24M34.2 24L41.8 38M24.5 42H39.5" stroke="#A1A1AA" stroke-width="2.8" stroke-linecap="round"/>
      </svg>
    `),
  },
];

export const DEFAULT_PREVIEW_ICON_URI = PRESET_MCP_ICONS[0].dataUri;

const MAX_UPLOAD_FILE_BYTES = 2 * 1024 * 1024; // 2 MB raw file input
const MAX_SVG_BYTES = 64 * 1024; // 64 KB
const MAX_DATA_URI_CHARS = 250 * 1024; // stay safely under backend 256 KiB cap

export async function processUploadedIconFile(file: File): Promise<string> {
  if (file.size > MAX_UPLOAD_FILE_BYTES) {
    throw new Error('图片文件不能超过 2 MB');
  }

  const lowerName = file.name.toLowerCase();
  const isSvg = file.type === 'image/svg+xml' || lowerName.endsWith('.svg');

  if (isSvg) {
    if (file.size > MAX_SVG_BYTES) {
      throw new Error('SVG 文件过大，请控制在 64 KB 以内');
    }
    const text = await file.text();
    if (!text.includes('<svg')) {
      throw new Error('无效的 SVG 文件');
    }
    // Rasterize uploaded SVGs through the 128x128 canvas pipeline below to eliminate
    // any active script / foreignObject / event-handler payloads before same-origin storage.
  } else if (!file.type.startsWith('image/') && !lowerName.endsWith('.ico')) {
    throw new Error('仅支持 PNG、JPEG、WebP、SVG 或 ICO 图片');
  }

  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('无法解析该图片文件，请更换格式重试'));
      el.src = objectUrl;
    });

    const targetSize = 128;
    const canvas = document.createElement('canvas');
    canvas.width = targetSize;
    canvas.height = targetSize;
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      throw new Error('浏览器不支持 Canvas 图标处理');
    }

    const scale = Math.min(targetSize / img.width, targetSize / img.height);
    const drawW = Math.round(img.width * scale);
    const drawH = Math.round(img.height * scale);
    const dx = Math.round((targetSize - drawW) / 2);
    const dy = Math.round((targetSize - drawH) / 2);

    ctx.clearRect(0, 0, targetSize, targetSize);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(img, dx, dy, drawW, drawH);

    let dataUri = canvas.toDataURL('image/png');
    if (dataUri.length > MAX_DATA_URI_CHARS) {
      dataUri = canvas.toDataURL('image/webp', 0.85);
    }
    if (dataUri.length > MAX_DATA_URI_CHARS) {
      throw new Error('压缩后的图标仍过大，请使用更简洁的图片');
    }
    return dataUri;
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}
