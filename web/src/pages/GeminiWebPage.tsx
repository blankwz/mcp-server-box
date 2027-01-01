import { ChatHubPage } from './chatHub/ChatHubPage';

/**
 * Legacy compatibility forwarder: Gemini Web Bridge is now unified into ChatHubPage.
 */
export function GeminiWebPage() {
  return <ChatHubPage />;
}
