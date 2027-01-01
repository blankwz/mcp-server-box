import type { ExecutedToolItem, PendingApproval } from '../chat/chatTypes';
import type { ExtChatAttachment } from '../geminiWeb/geminiWebTypes';

export type DirectTransportKind = 'magpie' | 'gemini-sidecar' | 'gemini-ext';

export type PersistedDirectTransportKind = Exclude<DirectTransportKind, 'gemini-ext'>;

export interface UnifiedTurnMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  reasoning?: string | null;
  model?: string;
  createdAt: string;
  streaming?: boolean;

  // Magpie-specific extensions
  mode?: 'ask' | 'agent';
  mentions?: { files: string[]; task_ids: string[] };
  executed_tools?: ExecutedToolItem[];
  pending_mode_upgrade?: { reason: string; original_prompt: string };
  pending_approval?: PendingApproval;
  usage?: {
    all_tokens?: number;
    hit_rate?: number | null;
    cost_usd?: number;
    duration_ms?: number;
  };

  // Gemini Web bridge extensions
  finishReason?: string;
  latencyMs?: number;
  targetLabel?: string;
  attachments?: ExtChatAttachment[];
  asyncTaskId?: string;
  sourceTabKey?: string;
}

export interface UnifiedDirectSession {
  id: string;
  title: string;
  transportKind: PersistedDirectTransportKind;
  updatedAt: string; // Strict ISO-8601 string
  pinned?: boolean;

  // Magpie fields
  workspace?: string;
  mode?: 'ask' | 'agent';
  model?: string;
  botId?: string;
  presetId?: string;
  temperature?: number;
  sessionKey?: string;
  threadId?: string;

  // Sidecar bridge fields
  bridgeMeta?: {
    accountId?: string;
    thinking?: string;
    gemId?: string;
  };

  messages: UnifiedTurnMessage[];
}

export interface TransportCapabilities {
  isStreaming: boolean;
  persistsLocally: boolean;
  supportsAskAgentMode: boolean;
  supportsMcpToolsPanel: boolean;
  supportsWorkspaceMentions: boolean;
  supportsPendingPromptQueue: boolean;
  supportsEditAndRegenerate: boolean;
  supportsCompareView: boolean;
  supportsThinkingAndAccount: boolean;
  supportsBrowserTabAndHistory: boolean;
  supportsAttachments: boolean;
  supportsAsyncQueueAndAutoMcp: boolean;
}

export interface ActiveStreamEntry {
  sessionId: string;
  controller: AbortController;
  assistantMsgId: string;
  streamingToolName: string | null;
}

export const MAGPIE_CAPABILITIES: TransportCapabilities = {
  isStreaming: true,
  persistsLocally: true,
  supportsAskAgentMode: true,
  supportsMcpToolsPanel: true,
  supportsWorkspaceMentions: true,
  supportsPendingPromptQueue: true,
  supportsEditAndRegenerate: true,
  supportsCompareView: true,
  supportsThinkingAndAccount: false,
  supportsBrowserTabAndHistory: false,
  supportsAttachments: false,
  supportsAsyncQueueAndAutoMcp: false,
};

export const GEMINI_SIDECAR_CAPABILITIES: TransportCapabilities = {
  isStreaming: false,
  persistsLocally: true,
  supportsAskAgentMode: false,
  supportsMcpToolsPanel: false,
  supportsWorkspaceMentions: false,
  supportsPendingPromptQueue: false,
  supportsEditAndRegenerate: true,
  supportsCompareView: true,
  supportsThinkingAndAccount: true,
  supportsBrowserTabAndHistory: false,
  supportsAttachments: false,
  supportsAsyncQueueAndAutoMcp: false,
};

export const GEMINI_EXT_CAPABILITIES: TransportCapabilities = {
  isStreaming: true,
  persistsLocally: false,
  supportsAskAgentMode: false,
  supportsMcpToolsPanel: false,
  supportsWorkspaceMentions: false,
  supportsPendingPromptQueue: false,
  supportsEditAndRegenerate: false,
  supportsCompareView: false,
  supportsThinkingAndAccount: false,
  supportsBrowserTabAndHistory: true,
  supportsAttachments: true,
  supportsAsyncQueueAndAutoMcp: true,
};

export function getTransportCapabilities(kind: DirectTransportKind): TransportCapabilities {
  switch (kind) {
    case 'magpie':
      return MAGPIE_CAPABILITIES;
    case 'gemini-sidecar':
      return GEMINI_SIDECAR_CAPABILITIES;
    case 'gemini-ext':
      return GEMINI_EXT_CAPABILITIES;
  }
}
