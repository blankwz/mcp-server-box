import { ADMIN_UNAUTHORIZED_EVENT, apiFetch, getAdminToken, setAdminToken } from '../../../api';
import {
  buildExtTabModelId,
  buildExtTabQuery,
  getExtTabKey,
  type ExtChatAttachment,
  type ExtTabInfo,
} from '../../geminiWeb/geminiWebTypes';
import { GEMINI_EXT_CAPABILITIES, type UnifiedTurnMessage } from '../hubTypes';
import type { ChatTransportAdapter, TransportSendPayload } from './types';

export async function sendGeminiExtAsync(args: {
  prompt: string;
  extTab?: ExtTabInfo | null;
  newChat?: boolean;
  attachments?: ExtChatAttachment[];
}): Promise<{ ok: boolean; queued_async?: boolean; model?: string }> {
  const effectiveModel = args.extTab ? buildExtTabModelId(args.extTab) : 'gemini-web-ext';
  return apiFetch<{ ok: boolean; queued_async?: boolean; model?: string }>(
    '/api/admin/gemini-web/chat',
    {
      method: 'POST',
      body: JSON.stringify({
        prompt: args.prompt,
        model: effectiveModel,
        new_chat: Boolean(args.newChat),
        stream: false,
        async_mode: true,
        attachments: args.attachments || [],
      }),
    }
  );
}

export const geminiExtTransport: ChatTransportAdapter = {
  kind: 'gemini-ext',
  capabilities: GEMINI_EXT_CAPABILITIES,

  async send(payload: TransportSendPayload): Promise<UnifiedTurnMessage> {
    const t0 = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const extTab = payload.bridgeOptions?.extTab || null;
    const effectiveModel = extTab ? buildExtTabModelId(extTab) : payload.model || 'gemini-web-ext';

    const token = getAdminToken();
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (token) headers['x-admin-token'] = token;

    const resp = await fetch('/api/admin/gemini-web/chat', {
      method: 'POST',
      headers,
      credentials: 'same-origin',
      signal: payload.signal,
      body: JSON.stringify({
        prompt: payload.prompt,
        model: effectiveModel,
        new_chat: Boolean(payload.bridgeOptions?.newTabSession),
        stream: true,
        attachments: payload.bridgeOptions?.attachments || [],
      }),
    });

    if (resp.status === 401) {
      setAdminToken(null);
      if (typeof window !== 'undefined') {
        window.dispatchEvent(new Event(ADMIN_UNAUTHORIZED_EVENT));
      }
      throw new Error('管理登录已失效，请重新登录');
    }
    if (!resp.ok || !resp.body) {
      let errMsg = `HTTP ${resp.status}`;
      try {
        const errJson = (await resp.json()) as { error?: string | { message?: string } };
        if (typeof errJson.error === 'string') errMsg = errJson.error;
        else if (errJson.error?.message) errMsg = errJson.error.message;
      } catch {
        // fallback to HTTP status
      }
      throw new Error(errMsg);
    }

    const reader = resp.body.getReader();
    const decoder = new TextDecoder('utf-8');
    let buffer = '';
    let content = '';
    let finalModel = extTab?.model || 'gemini-web-ext';
    let streamErr: string | null = null;

    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split(/\r?\n/);
      buffer = lines.pop() || '';
      for (const rawLine of lines) {
        const line = rawLine.trim();
        if (!line.startsWith('data:')) continue;
        const dataStr = line.slice(5).trim();
        if (!dataStr || dataStr === '[DONE]') continue;
        try {
          const chunk = JSON.parse(dataStr) as {
            model?: string;
            replace_content?: string;
            error?: { message?: string } | string;
            choices?: Array<{ delta?: { content?: string }; finish_reason?: string | null }>;
          };
          if (chunk.error) {
            streamErr =
              typeof chunk.error === 'string'
                ? chunk.error
                : chunk.error.message || '流式输出中断';
            continue;
          }
          if (chunk.model) finalModel = chunk.model;
          if (typeof chunk.replace_content === 'string' && chunk.replace_content.length > 0) {
            content = chunk.replace_content;
            payload.onDelta({ replaceContent: content, model: finalModel });
          }
          const delta = chunk.choices?.[0]?.delta?.content;
          if (delta) {
            content += delta;
            payload.onDelta({ contentDelta: delta, model: finalModel });
          }
        } catch {
          // ignore keepalive frames
        }
      }
    }

    const elapsed =
      typeof performance !== 'undefined' ? performance.now() - t0 : Date.now() - t0;
    const latencyMs = Math.max(1, Math.round(elapsed));

    if (streamErr && !content.trim()) {
      throw new Error(streamErr);
    }

    return {
      id: `a_${Date.now()}`,
      role: 'assistant',
      content: content || '（空回复）',
      model: finalModel,
      latencyMs,
      sourceTabKey: extTab ? getExtTabKey(extTab) : undefined,
      createdAt: new Date().toISOString(),
      streaming: false,
      usage: { duration_ms: latencyMs },
    };
  },

  async abort(ctx?: { extTab?: ExtTabInfo | null }): Promise<void> {
    const targetTab = ctx?.extTab;
    if (!targetTab) return;
    try {
      await apiFetch(
        `/api/admin/gemini-web/extension/tabs/${targetTab.tab_id}/stop${buildExtTabQuery(targetTab)}`,
        { method: 'POST' }
      );
    } catch {
      // Best-effort remote stop
    }
  },
};
