/**
 * Pure metadata and routing helpers for the unified Chat Hub workbench.
 * Zero DOM / browser / API dependencies so `node --test` can import directly.
 */

export const CHAT_HUB_VIRTUAL_ID = 'chat-hub' as const;

export const BRIDGE_CONSOLE_VIRTUAL_ID = 'gemini-web-console' as const;

export const CHAT_HUB_PLUGIN_IDS = ['ai-chat', 'gemini-web', 'bot-factory'] as const;

export type ChatHubPluginId = (typeof CHAT_HUB_PLUGIN_IDS)[number];

export type ChatHubSection = 'direct' | 'bot';

export type ChatHubChannel = 'magpie' | 'gemini-web';

export interface PluginLike {
  id?: string;
  spec?: string;
  enabled?: boolean;
}

const CHAT_HUB_ROUTE_ID_SET = new Set<string>([
  CHAT_HUB_VIRTUAL_ID,
  'ai-chat',
  'builtin:ai-chat',
  'gemini-web',
  'builtin:gemini-web',
  'bot-factory',
  'builtin:bot-factory',
]);

export function canonicalChatHubPluginId(raw?: string | null): ChatHubPluginId | null {
  if (!raw) return null;
  const trimmed = raw.trim().replace(/^builtin:/, '');
  if (trimmed === 'ai-chat' || trimmed === 'gemini-web' || trimmed === 'bot-factory') {
    return trimmed;
  }
  return null;
}

export function isChatHubPlugin(plugin: PluginLike | string | null | undefined): boolean {
  if (!plugin) return false;
  if (typeof plugin === 'string') {
    return canonicalChatHubPluginId(plugin) !== null;
  }
  return (
    canonicalChatHubPluginId(plugin.id) !== null || canonicalChatHubPluginId(plugin.spec) !== null
  );
}

export function isChatHubRouteId(id?: string | null): boolean {
  if (!id) return false;
  return CHAT_HUB_ROUTE_ID_SET.has(id.trim());
}

export function isBridgeConsoleRouteId(id?: string | null): boolean {
  if (!id) return false;
  return id.trim() === BRIDGE_CONSOLE_VIRTUAL_ID;
}

/**
 * Normalizes AppShell `transitionKey` so navigating between `chat-hub`, `ai-chat`,
 * `gemini-web`, and `bot-factory` never remounts `ChatHubPage`.
 */
export function normalizePluginTransitionKey(
  page: string,
  folder?: string,
  pluginId?: string
): string {
  const normalizedId =
    page === 'plugin' && isChatHubRouteId(pluginId) ? CHAT_HUB_VIRTUAL_ID : pluginId || '';
  return `${page}:${folder || ''}:${normalizedId}`;
}

export interface ChatHubAvailability {
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  botFactoryEnabled: boolean;
  anyEnabled: boolean;
  directEnabled: boolean;
  showSectionSwitcher: boolean;
  defaultSection: ChatHubSection;
  defaultChannel: ChatHubChannel;
  enabledPluginIds: ChatHubPluginId[];
  disabledPluginIds: ChatHubPluginId[];
}

export function computeChatHubAvailability(
  plugins: ReadonlyArray<PluginLike>
): ChatHubAvailability {
  const enabledSet = new Set<ChatHubPluginId>();
  for (const p of plugins) {
    if (!p || !p.enabled) continue;
    const cid = canonicalChatHubPluginId(p.id) || canonicalChatHubPluginId(p.spec);
    if (cid) enabledSet.add(cid);
  }

  const aiChatEnabled = enabledSet.has('ai-chat');
  const geminiWebEnabled = enabledSet.has('gemini-web');
  const botFactoryEnabled = enabledSet.has('bot-factory');
  const directEnabled = aiChatEnabled || geminiWebEnabled;
  const anyEnabled = directEnabled || botFactoryEnabled;
  const showSectionSwitcher = directEnabled && botFactoryEnabled;

  const defaultSection: ChatHubSection = directEnabled ? 'direct' : 'bot';
  const defaultChannel: ChatHubChannel = aiChatEnabled ? 'magpie' : 'gemini-web';

  const enabledPluginIds = CHAT_HUB_PLUGIN_IDS.filter((id) => enabledSet.has(id));
  const disabledPluginIds = CHAT_HUB_PLUGIN_IDS.filter((id) => !enabledSet.has(id));

  return {
    aiChatEnabled,
    geminiWebEnabled,
    botFactoryEnabled,
    anyEnabled,
    directEnabled,
    showSectionSwitcher,
    defaultSection,
    defaultChannel,
    enabledPluginIds,
    disabledPluginIds,
  };
}

export interface ChatHubRouteIntentParams {
  id?: string;
  section?: string;
  channel?: string;
  open?: string;
}

export interface ResolvedChatHubIntent {
  section: ChatHubSection;
  channel: ChatHubChannel;
  degradedFrom?: ChatHubPluginId;
  openModal?: string;
}

/**
 * Resolves deep-link params against the 8+1 plugin availability matrix.
 * Never dead-ends when at least one of the 3 plugins is enabled; reports `degradedFrom`
 * when a legacy deep link targets a currently disabled sub-plugin.
 */
export function resolveChatHubRouteIntent(
  params: ChatHubRouteIntentParams,
  availability: ChatHubAvailability,
  options?: { magpieGatewayEnabled?: boolean }
): ResolvedChatHubIntent {
  const canonicalId = canonicalChatHubPluginId(params.id);
  const openModal = params.open?.trim() || undefined;

  let desiredSection: ChatHubSection | null = null;
  let desiredChannel: ChatHubChannel | null = null;

  if (params.section === 'direct' || params.section === 'bot') {
    desiredSection = params.section;
  }
  if (params.channel === 'magpie' || params.channel === 'gemini-web') {
    desiredChannel = params.channel;
  }

  if (canonicalId === 'ai-chat') {
    desiredSection = desiredSection || 'direct';
    desiredChannel = desiredChannel || 'magpie';
  } else if (canonicalId === 'gemini-web') {
    desiredSection = desiredSection || 'direct';
    desiredChannel = desiredChannel || 'gemini-web';
  } else if (canonicalId === 'bot-factory') {
    desiredSection = desiredSection || 'bot';
  }

  // Case: requested bot-factory specifically or section=bot
  if (desiredSection === 'bot') {
    if (availability.botFactoryEnabled) {
      return {
        section: 'bot',
        channel: availability.defaultChannel,
        openModal,
      };
    }
    return {
      section: availability.defaultSection,
      channel: availability.defaultChannel,
      degradedFrom: canonicalId === 'bot-factory' ? 'bot-factory' : undefined,
      openModal,
    };
  }

  // Case: requested direct section or specific direct channel
  if (desiredSection === 'direct') {
    if (!availability.directEnabled) {
      return {
        section: 'bot',
        channel: availability.defaultChannel,
        degradedFrom:
          canonicalId === 'ai-chat' || canonicalId === 'gemini-web' ? canonicalId : undefined,
        openModal,
      };
    }
    if (desiredChannel === 'magpie') {
      if (availability.aiChatEnabled) {
        return { section: 'direct', channel: 'magpie', openModal };
      }
      return {
        section: 'direct',
        channel: 'gemini-web',
        degradedFrom: canonicalId === 'ai-chat' ? 'ai-chat' : undefined,
        openModal,
      };
    }
    if (desiredChannel === 'gemini-web') {
      if (availability.geminiWebEnabled) {
        return { section: 'direct', channel: 'gemini-web', openModal };
      }
      return {
        section: 'direct',
        channel: 'magpie',
        degradedFrom: canonicalId === 'gemini-web' ? 'gemini-web' : undefined,
        openModal,
      };
    }
    // No explicit channel requested
    const preferGeminiWhenMagpieOff =
      options?.magpieGatewayEnabled === false && availability.geminiWebEnabled;
    return {
      section: 'direct',
      channel: preferGeminiWhenMagpieOff ? 'gemini-web' : availability.defaultChannel,
      openModal,
    };
  }

  // Generic `#/plugin?id=chat-hub` with no explicit section/channel
  const preferGeminiWhenMagpieOff =
    availability.defaultSection === 'direct' &&
    options?.magpieGatewayEnabled === false &&
    availability.geminiWebEnabled;

  return {
    section: availability.defaultSection,
    channel: preferGeminiWhenMagpieOff ? 'gemini-web' : availability.defaultChannel,
    openModal,
  };
}

export type AggregatedNavEntry<T> =
  | {
      kind: 'chat-hub';
      id: typeof CHAT_HUB_VIRTUAL_ID;
      label: string;
      plugins: T[];
    }
  | {
      kind: 'plugin';
      id: string;
      plugin: T;
    };

/**
 * Collapses 1..3 enabled Chat Hub plugins (`ai-chat`, `gemini-web`, `bot-factory`)
 * into a single virtual navigation entry (`chat-hub`) while preserving order.
 */
export function aggregateNavPlugins<T extends PluginLike & { id: string }>(
  enabledPlugins: readonly T[]
): AggregatedNavEntry<T>[] {
  const chatHubPlugins = enabledPlugins.filter((p) => isChatHubPlugin(p));
  const result: AggregatedNavEntry<T>[] = [];
  let insertedHub = false;

  for (const p of enabledPlugins) {
    if (isChatHubPlugin(p)) {
      if (!insertedHub && chatHubPlugins.length > 0) {
        insertedHub = true;
        result.push({
          kind: 'chat-hub',
          id: CHAT_HUB_VIRTUAL_ID,
          label: '对话工作台',
          plugins: chatHubPlugins,
        });
      }
      continue;
    }
    result.push({
      kind: 'plugin',
      id: p.id,
      plugin: p,
    });
  }

  return result;
}
