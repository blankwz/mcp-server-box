import { createContext, useContext } from 'react';
import type {
  ChatHubAvailability,
  ChatHubChannel,
  ChatHubSection,
} from '../../utils/chatHubPluginsMeta';
import type { BotBlueprintItem } from '../bots/botFactoryTypes';
import type { BridgeModalName } from './hooks/useGeminiBridgeRuntime';

export interface ChatHubContextValue {
  availability: ChatHubAvailability;
  section: ChatHubSection;
  setSection: (next: ChatHubSection) => void;
  activeChannel: ChatHubChannel;
  setActiveChannel: (next: ChatHubChannel) => void;
  needsYouCount: number;
  leftSidebarOpen: boolean;
  setLeftSidebarOpen: (open: boolean) => void;
  openBridgeModal: (name: BridgeModalName) => void;
  openBotSettings: (tab?: 'bots' | 'schedule' | 'diagnostics' | 'cards') => void;
  startBotSyncChat: (bot: BotBlueprintItem) => void;
}

export const ChatHubContext = createContext<ChatHubContextValue | null>(null);

export function useChatHub(): ChatHubContextValue {
  const ctx = useContext(ChatHubContext);
  if (!ctx) {
    throw new Error('useChatHub must be used within ChatHubContext.Provider');
  }
  return ctx;
}
