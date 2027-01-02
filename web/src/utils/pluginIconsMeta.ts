export type PluginIconKey =
  | 'chat-hub'
  | 'ai-chat'
  | 'bot-factory'
  | 'sessions-usage'
  | 'magpie-gateway'
  | 'quick-phrases'
  | 'tunnel'
  | 'protocol-bridge'
  | 'rustxng'
  | 'ops-toolbox'
  | 'channels'
  | 'gemini-api'
  | 'gemini-web'
  | 'batch-pipeline'
  | 'feishu'
  | 'free-tokens'
  | 'word-guard'
  | 'plugin-tools'
  | 'plugin-provider'
  | 'plugin-default';

export type PluginIconTone =
  | 'indigo'
  | 'violet'
  | 'emerald'
  | 'amber'
  | 'sky'
  | 'teal'
  | 'rose';

const TONE_BY_KEY: Record<PluginIconKey, PluginIconTone> = {
  'chat-hub': 'indigo',
  'ai-chat': 'indigo',
  'bot-factory': 'violet',
  'sessions-usage': 'emerald',
  'magpie-gateway': 'violet',
  'quick-phrases': 'amber',
  tunnel: 'sky',
  'protocol-bridge': 'teal',
  rustxng: 'sky',
  'ops-toolbox': 'emerald',
  channels: 'teal',
  'gemini-api': 'amber',
  'gemini-web': 'indigo',
  'batch-pipeline': 'violet',
  feishu: 'sky',
  'free-tokens': 'amber',
  'word-guard': 'rose',
  'plugin-tools': 'teal',
  'plugin-provider': 'violet',
  'plugin-default': 'indigo',
};

export function resolvePluginIconKey(
  icon?: string | null,
  kind?: string | null,
  idOrSpec?: string | null
): PluginIconKey {
  const slug = (idOrSpec || '')
    .trim()
    .toLowerCase()
    .replace(/^builtin:/, '')
    .replace(/^@magpie-community\//, '');

  if (slug === 'chat-hub') return 'chat-hub';
  if (slug === 'bridge-console' || slug.includes('gemini-web')) return 'gemini-web';
  if (slug === 'ai-chat' || slug === 'page-chat' || slug.endsWith('-chat')) return 'ai-chat';
  if (slug.includes('bot-factory') || slug.includes('bot')) return 'bot-factory';
  if (slug.includes('sessions-usage') || slug.includes('usage')) return 'sessions-usage';
  if (slug.includes('magpie-gateway') || slug.includes('gateway')) return 'magpie-gateway';
  if (slug.includes('quick-phrases') || slug.includes('phrase')) return 'quick-phrases';
  if (slug.includes('tunnel')) return 'tunnel';
  if (slug.includes('protocol-bridge') || slug.includes('openapi')) return 'protocol-bridge';
  if (slug.includes('rustxng') || slug.includes('search')) return 'rustxng';
  if (slug.includes('ops-toolbox') || slug.startsWith('ops')) return 'ops-toolbox';
  if (slug.includes('feishu') || slug.includes('lark')) return 'feishu';
  if (slug.includes('channels') || slug.includes('channel')) return 'channels';
  if (slug.includes('gemini-api')) return 'gemini-api';
  if (slug.includes('batch-pipeline') || slug.includes('pipeline')) return 'batch-pipeline';
  if (slug.includes('free-tokens') || slug.includes('token')) return 'free-tokens';
  if (slug.includes('word-guard') || slug.includes('guard')) return 'word-guard';

  const rawIcon = (icon || '').trim().toLowerCase();
  switch (rawIcon) {
    case 'chat-hub':
      return 'chat-hub';
    case 'ai-chat':
      return 'ai-chat';
    case 'bot-factory':
    case 'robot':
      return 'bot-factory';
    case 'sessions-usage':
    case 'bar-chart':
      return 'sessions-usage';
    case 'magpie-gateway':
    case 'cloud-server':
      return 'magpie-gateway';
    case 'quick-phrases':
    case 'copy':
      return 'quick-phrases';
    case 'tunnel':
    case 'global':
      return 'tunnel';
    case 'protocol-bridge':
      return 'protocol-bridge';
    case 'rustxng':
    case 'search':
      return 'rustxng';
    case 'ops-toolbox':
    case 'tool':
      return 'ops-toolbox';
    case 'channels':
    case 'message':
      return 'channels';
    case 'gemini-api':
    case 'thunderbolt':
      return 'gemini-api';
    case 'gemini-web':
    case 'api':
      return 'gemini-web';
    case 'batch-pipeline':
    case 'apartment':
      return 'batch-pipeline';
    case 'feishu':
      return 'feishu';
    case 'free-tokens':
      return 'free-tokens';
    case 'word-guard':
    case 'shield':
      return 'word-guard';
    default:
      break;
  }

  const k = (kind || '').trim().toLowerCase();
  if (k === 'middleware' || k === 'privacy') return 'word-guard';
  if (k === 'provider') return 'plugin-provider';
  if (k === 'agent') return 'bot-factory';
  if (k === 'tools') return 'plugin-tools';
  return 'plugin-default';
}

export function getPluginIconTone(
  icon?: string | null,
  kind?: string | null,
  idOrSpec?: string | null
): PluginIconTone {
  return TONE_BY_KEY[resolvePluginIconKey(icon, kind, idOrSpec)];
}
