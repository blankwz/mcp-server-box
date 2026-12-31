export interface ChatMessageItem {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  reasoning?: string | null;
  model?: string;
  finishReason?: string;
  latencyMs?: number;
  targetLabel?: string;
  streaming?: boolean;
  time: string;
}

export interface ChatThread {
  id: string;
  mode: 'extension' | 'sidecar';
  title: string;
  updatedAt: string;
  chatUrl?: string;
  messages: ChatMessageItem[];
}

export const THREADS_STORAGE_KEY = 'mcpbox.gemini_web.threads.v2';
export const AUTO_MCP_ENABLED_KEY = 'mcpbox.gemini_web.auto_mcp_enabled';
export const AUTO_MCP_NAME_KEY = 'mcpbox.gemini_web.auto_mcp_name';
export const ASYNC_MODE_KEY = 'mcpbox.gemini_web.async_queue_mode';
export const MAX_THREADS = 30;
export const MAX_MSGS_PER_THREAD = 60;

export const QUICK_PROMPTS = [
  '用一句话验证当前模型连通性与身份',
  '列出 3 个提升 Rust 异步性能的关键技巧（带示例代码）',
  '返回一段合法 JSON：{"status":"ok","engine":"gemini-web"}',
];

export function formatClock(date = new Date()): string {
  return date.toLocaleTimeString('zh-CN', { hour12: false });
}

export function mapDomMessagesToItems(
  raw: Array<{ role?: string; content?: string }>,
  modelLabel?: string
): ChatMessageItem[] {
  const now = formatClock();
  return raw
    .filter((m) => m && typeof m.content === 'string' && m.content.trim().length > 0)
    .map((m, idx) => ({
      id: `dom_${Date.now()}_${idx}`,
      role: m.role === 'user' ? 'user' : 'assistant',
      content: m.content || '',
      model: m.role === 'user' ? undefined : modelLabel || 'gemini-web',
      time: now,
    }));
}

export function applyAutoMcpPrefix(rawPrompt: string, enabled: boolean, mcpName: string): string {
  const cleanName = mcpName.trim().replace(/^@+/, '');
  if (!enabled || !cleanName) return rawPrompt;
  const escaped = cleanName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const alreadyPrefixed = new RegExp(`^@${escaped}(?:\\s|$)`, 'i');
  if (alreadyPrefixed.test(rawPrompt)) return rawPrompt;
  return `@${cleanName} ${rawPrompt}`;
}

export function isNeedReloadTabError(errText: string): boolean {
  return /内容脚本尚未注入|刷新.*gemini\.google\.com|Receiving end does not exist|Could not establish connection/i.test(
    errText
  );
}

export function makeThread(mode: 'extension' | 'sidecar', title = '新会话'): ChatThread {
  return {
    id: `th_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
    mode,
    title,
    updatedAt: formatClock(),
    messages: [],
  };
}

export function loadStoredThreads(): ChatThread[] {
  try {
    const raw = localStorage.getItem(THREADS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as ChatThread[];
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((t) => t && typeof t.id === 'string' && Array.isArray(t.messages))
      .slice(0, MAX_THREADS)
      .map((t) => ({
        ...t,
        mode: t.mode === 'sidecar' ? 'sidecar' : 'extension',
        messages: t.messages.slice(-MAX_MSGS_PER_THREAD).map((m) => ({ ...m, streaming: false })),
      }));
  } catch {
    return [];
  }
}

export function saveStoredThreads(threads: ChatThread[]): void {
  try {
    const trimmed = threads.slice(0, MAX_THREADS).map((t) => ({
      ...t,
      messages: t.messages.slice(-MAX_MSGS_PER_THREAD).map((m) => ({ ...m, streaming: false })),
    }));
    localStorage.setItem(THREADS_STORAGE_KEY, JSON.stringify(trimmed));
  } catch {
    // Ignore storage quota errors
  }
}
