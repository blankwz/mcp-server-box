import { ChatHubPage } from './chatHub/ChatHubPage';

/**
 * Legacy compatibility forwarder: Bot Factory is now unified into ChatHubPage.
 */
export function BotFactoryPage() {
  return <ChatHubPage />;
}
