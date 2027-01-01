import { ChatHubPage } from './chatHub/ChatHubPage';

/**
 * Legacy compatibility forwarder: AI Chat is now unified into ChatHubPage.
 */
export function ChatPage() {
  return <ChatHubPage />;
}
