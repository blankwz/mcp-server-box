import { apiFetch, getAdminToken } from '../../../api';
import type { ExecutedToolItem, PendingApproval } from '../../chat/chatTypes';
import { MAGPIE_CAPABILITIES, type UnifiedTurnMessage } from '../hubTypes';
import type { ChatTransportAdapter, TransportResumeApprovalArgs, TransportSendPayload } from './types';

function buildSseHeaders(): Record<string, string> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    Accept: 'text/event-stream',
  };
  const tok = getAdminToken();
  if (tok) {
    headers['Authorization'] = `Bearer ${tok}`;
    headers['x-admin-token'] = tok;
  }
  return headers;
}

export const magpieTransport: ChatTransportAdapter = {
  kind: 'magpie',
  capabilities: MAGPIE_CAPABILITIES,

  async send(payload: TransportSendPayload): Promise<UnifiedTurnMessage> {
    const resp = await fetch('/api/admin/chat/stream', {
      method: 'POST',
      headers: buildSseHeaders(),
      signal: payload.signal,
      body: JSON.stringify({
        session_key: payload.sessionKey || '',
        thread_id: payload.threadId || '',
        mode: payload.mode || 'agent',
        model: payload.model || '',
        workspace: payload.workspace || '',
        prompt: payload.prompt,
        mentions: payload.mentions || { files: [], task_ids: [] },
        system_prompt: payload.systemPrompt || undefined,
        temperature: payload.temperature,
      }),
    });

    if (!resp.ok || !resp.body) {
      const errText = await resp.text().catch(() => '');
      let errMsg = `HTTP ${resp.status}`;
      try {
        const parsed = JSON.parse(errText) as { error?: string };
        if (parsed?.error) errMsg = parsed.error;
      } catch {
        if (errText) errMsg = errText.slice(0, 200);
      }
      throw new Error(errMsg);
    }

    const reader = resp.body.getReader();
    const decoder = new TextDecoder('utf-8');
    let buffer = '';
    let content = '';
    let reasoning = '';
    let model = payload.model || '';
    const executedTools: ExecutedToolItem[] = [];
    let pendingModeUpgrade: { reason: string; original_prompt: string } | undefined;
    let pendingApproval: PendingApproval | undefined;
    let usage: UnifiedTurnMessage['usage'];
    let streamError: string | null = null;

    const handleSseEvent = (evtName: string, rawData: string) => {
      let data: Record<string, unknown> = {};
      try {
        data = JSON.parse(rawData) as Record<string, unknown>;
      } catch {
        return;
      }
      if (evtName === 'meta') {
        payload.onMeta?.({
          sessionKey: typeof data.session_key === 'string' ? data.session_key : undefined,
          threadId: typeof data.thread_id === 'string' ? data.thread_id : undefined,
          model: typeof data.model === 'string' ? data.model : undefined,
        });
        return;
      }
      if (evtName === 'reasoning' && typeof data.delta === 'string') {
        reasoning += data.delta;
        payload.onDelta({ reasoningDelta: data.delta });
        return;
      }
      if (evtName === 'delta' && typeof data.delta === 'string') {
        content += data.delta;
        payload.onDelta({ contentDelta: data.delta });
        return;
      }
      if (evtName === 'tool_start') {
        const toolName = typeof data.tool_name === 'string' ? data.tool_name : 'tool';
        payload.onToolEvent?.({ type: 'start', toolName });
        return;
      }
      if (evtName === 'tool_done') {
        const item = data as unknown as ExecutedToolItem;
        executedTools.push(item);
        payload.onToolEvent?.({
          type: 'done',
          toolName: item.tool_name || 'tool',
          payload: item,
        });
        return;
      }
      if (evtName === 'done') {
        if (typeof data.session_key === 'string' || typeof data.thread_id === 'string') {
          payload.onMeta?.({
            sessionKey: typeof data.session_key === 'string' ? data.session_key : undefined,
            threadId: typeof data.thread_id === 'string' ? data.thread_id : undefined,
            model: typeof data.model === 'string' ? data.model : undefined,
          });
        }
        if (typeof data.content === 'string' && data.content) {
          content = data.content;
        }
        if (typeof data.reasoning_content === 'string' && data.reasoning_content) {
          reasoning = data.reasoning_content;
        }
        if (typeof data.model === 'string' && data.model) {
          model = data.model;
        }
        if (Array.isArray(data.executed_tools)) {
          executedTools.length = 0;
          executedTools.push(...(data.executed_tools as ExecutedToolItem[]));
        }
        if (data.pending_mode_upgrade && typeof data.pending_mode_upgrade === 'object') {
          const pmu = data.pending_mode_upgrade as { reason?: string };
          pendingModeUpgrade = {
            reason: pmu.reason || '模型建议切换到 Agent 模式以调用工具',
            original_prompt: payload.prompt,
          };
        }
        if (data.pending_approval && typeof data.pending_approval === 'object') {
          pendingApproval = data.pending_approval as PendingApproval;
        }
        if (data.usage && typeof data.usage === 'object') {
          usage = data.usage as UnifiedTurnMessage['usage'];
        }
        return;
      }
      if (evtName === 'error') {
        streamError = typeof data.error === 'string' ? data.error : '未知错误';
      }
    };

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      let sepIdx = buffer.indexOf('\n\n');
      while (sepIdx !== -1) {
        const rawBlock = buffer.slice(0, sepIdx);
        buffer = buffer.slice(sepIdx + 2);
        let currentEvent = 'message';
        const dataLines: string[] = [];
        for (const rawLine of rawBlock.split('\n')) {
          const line = rawLine.replace(/\r$/, '');
          if (line.startsWith('event:')) {
            currentEvent = line.slice(6).trim();
          } else if (line.startsWith('data:')) {
            dataLines.push(line.slice(5).trim());
          }
        }
        if (dataLines.length > 0) {
          handleSseEvent(currentEvent, dataLines.join('\n'));
        }
        sepIdx = buffer.indexOf('\n\n');
      }
    }

    if (streamError) {
      throw new Error(streamError);
    }

    return {
      id: `a_${Date.now()}`,
      role: 'assistant',
      content,
      reasoning: reasoning || undefined,
      mode: payload.mode || 'agent',
      model: model || payload.model,
      createdAt: new Date().toISOString(),
      streaming: false,
      executed_tools: executedTools,
      pending_mode_upgrade: pendingModeUpgrade,
      pending_approval: pendingApproval,
      usage,
    };
  },

  async resumeApproval(args: TransportResumeApprovalArgs): Promise<UnifiedTurnMessage> {
    const res = await apiFetch<{
      content?: string;
      reasoning_content?: string;
      model?: string;
      approval_result?: { tool_name: string; preview?: string };
      executed_tools?: ExecutedToolItem[];
      pending_approval?: PendingApproval;
      usage?: UnifiedTurnMessage['usage'];
    }>('/api/admin/chat/approve', {
      method: 'POST',
      signal: args.signal,
      body: JSON.stringify({
        thread_id: args.threadId,
        tool_call_id: args.approval.tool_call_id,
        tool_name: args.approval.tool_name,
        arguments: args.approval.arguments,
        approved: args.approved,
        model: args.model || '',
        workspace: args.workspace || '',
      }),
    });

    return {
      id: `a_${Date.now()}`,
      role: 'assistant',
      content: res.content || '',
      reasoning: res.reasoning_content || undefined,
      mode: 'agent',
      model: res.model || args.model,
      createdAt: new Date().toISOString(),
      streaming: false,
      executed_tools: [
        ...(res.approval_result
          ? [
              {
                tool_name: `${res.approval_result.tool_name} (${args.approved ? '已批准' : '已拒绝'})`,
                arguments: args.approval.arguments,
                preview: res.approval_result.preview || '',
              },
            ]
          : []),
        ...(res.executed_tools || []),
      ],
      pending_approval: res.pending_approval || undefined,
      usage: res.usage,
    };
  },
};
