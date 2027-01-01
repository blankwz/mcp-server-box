import { apiFetch } from '../../../api';
import { GEMINI_SIDECAR_CAPABILITIES, type UnifiedTurnMessage } from '../hubTypes';
import type { ChatTransportAdapter, TransportSendPayload } from './types';

export const geminiSidecarTransport: ChatTransportAdapter = {
  kind: 'gemini-sidecar',
  capabilities: GEMINI_SIDECAR_CAPABILITIES,

  async send(payload: TransportSendPayload): Promise<UnifiedTurnMessage> {
    const t0 = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const res = await apiFetch<{
      model: string;
      finish_reason: string;
      content: string;
      reasoning_content?: string | null;
    }>('/api/admin/gemini-web/chat', {
      method: 'POST',
      signal: payload.signal,
      body: JSON.stringify({
        prompt: payload.prompt,
        model: payload.model?.trim() || undefined,
        reasoning_effort: payload.bridgeOptions?.thinking?.trim() || undefined,
        account_id: payload.bridgeOptions?.accountId?.trim() || undefined,
      }),
    });

    const elapsed =
      typeof performance !== 'undefined' ? performance.now() - t0 : Date.now() - t0;
    const latencyMs = Math.max(1, Math.round(elapsed));

    payload.onMeta?.({ model: res.model });

    return {
      id: `a_${Date.now()}`,
      role: 'assistant',
      content: res.content || '',
      reasoning: res.reasoning_content ?? undefined,
      model: res.model || payload.model || 'gemini-auto',
      finishReason: res.finish_reason,
      latencyMs,
      createdAt: new Date().toISOString(),
      streaming: false,
      usage: {
        duration_ms: latencyMs,
      },
    };
  },
};
