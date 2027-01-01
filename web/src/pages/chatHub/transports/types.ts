import type { ExecutedToolItem, PendingApproval } from '../../chat/chatTypes';
import type { ExtChatAttachment, ExtTabInfo } from '../../geminiWeb/geminiWebTypes';
import type {
  DirectTransportKind,
  TransportCapabilities,
  UnifiedTurnMessage,
} from '../hubTypes';

export interface TransportSendPayload {
  sessionId: string;
  transportKind: DirectTransportKind;
  prompt: string;
  model?: string;
  workspace?: string;
  mode?: 'ask' | 'agent';
  systemPrompt?: string;
  temperature?: number;
  sessionKey?: string;
  threadId?: string;
  mentions?: { files: string[]; task_ids: string[] };
  bridgeOptions?: {
    accountId?: string;
    thinking?: string;
    extTab?: ExtTabInfo | null;
    extTabKey?: string | null;
    newTabSession?: boolean;
    asyncQueueMode?: boolean;
    autoPullAsync?: boolean;
    autoMcpEnabled?: boolean;
    autoMcpName?: string;
    attachments?: ExtChatAttachment[];
  };
  signal: AbortSignal;
  onMeta?: (meta: { sessionKey?: string; threadId?: string; model?: string }) => void;
  onDelta: (patch: {
    contentDelta?: string;
    replaceContent?: string;
    reasoningDelta?: string;
    model?: string;
  }) => void;
  onToolEvent?: (evt: {
    type: 'start' | 'done';
    toolName: string;
    payload?: ExecutedToolItem;
  }) => void;
}

export interface TransportResumeApprovalArgs {
  sessionKey?: string;
  threadId: string;
  approval: PendingApproval;
  approved: boolean;
  model?: string;
  workspace?: string;
  signal: AbortSignal;
}

export interface ChatTransportAdapter {
  kind: DirectTransportKind;
  capabilities: TransportCapabilities;
  send: (payload: TransportSendPayload) => Promise<UnifiedTurnMessage>;
  resumeApproval?: (args: TransportResumeApprovalArgs) => Promise<UnifiedTurnMessage>;
  abort?: (ctx?: { extTab?: ExtTabInfo | null }) => Promise<void> | void;
}
