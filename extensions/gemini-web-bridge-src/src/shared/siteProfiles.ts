export interface WebAiProfileSelectors {
  input: string[];
  send_button: string[];
  stop_button: string[];
  user_query: string[];
  model_response: string[];
  model_label: string[];
  model_switcher: string[];
  model_menu_items: string[];
  new_chat_button: string[];
  sidebar_toggle: string[];
  sidebar_links: string[];
  sidebar_title?: string[];
  forbidden_ancestors: string[];
}

export interface WebAiProfileBehavior {
  input_mode: 'quill_paragraphs' | 'textarea' | 'contenteditable_text' | string;
  submit_fallback_enter: boolean;
  stable_ms: number;
  poll_interval_ms: number;
  click_verify_hit: boolean;
  response_format: 'markdown_dom' | 'inner_text' | string;
  model_filter_regex?: string;
}

export interface WebAiSiteProfile {
  id: string;
  name: string;
  enabled: boolean;
  host_patterns: string[];
  ignore_path_regex: string;
  conversation_id_regex: string;
  selectors: WebAiProfileSelectors;
  behavior: WebAiProfileBehavior;
  notes?: string;
}

export const SITE_PROFILES_STORAGE_KEY = 'webAiSiteProfiles';

export const DEFAULT_GEMINI_PROFILE: WebAiSiteProfile = {
  id: 'gemini',
  name: 'Google Gemini Web',
  enabled: true,
  host_patterns: ['gemini.google.com'],
  ignore_path_regex: '/usage(?:/|$)',
  conversation_id_regex: '/(?:u/\\d+/)?app/([a-zA-Z0-9_-]+)',
  selectors: {
    input: [
      'rich-textarea .ql-editor[contenteditable="true"]',
      'div.ql-editor[contenteditable="true"]',
      'rich-textarea [contenteditable="true"]',
      '[role="textbox"][contenteditable="true"]',
      'textarea[aria-label*="prompt" i]',
    ],
    send_button: [
      'button.send-button',
      'button[aria-label*="Send message" i]',
      'button[aria-label*="Send" i]',
      'button[aria-label*="发送"]',
      'button[data-test-id="send-button"]',
    ],
    stop_button: [
      'button[aria-label*="Stop generating" i]',
      'button[aria-label*="Stop response" i]',
      'button[aria-label*="停止"]',
      'button.stop-button',
      '.response-streaming',
    ],
    user_query: [
      'user-query .query-text',
      'user-query .user-query-text',
      'user-query',
    ],
    model_response: [
      'model-response .model-response-text',
      'model-response message-content',
      'model-response .markdown',
      'message-content .markdown',
      'model-response',
    ],
    model_label: [
      '[data-test-id="bard-mode-menu-button"]',
      'button.gds-mode-switch-button',
      'bard-mode-switcher button',
      'button.logo-pill-btn',
    ],
    model_switcher: [
      '[data-test-id="bard-mode-menu-button"]',
      '[data-test-id*="model-picker" i]',
      'button.gds-mode-switch-button',
      'bard-mode-switcher button',
      'button[aria-label*="Select model" i]',
      'button[aria-label*="选择模型"]',
      'button.logo-pill-btn',
    ],
    model_menu_items: [
      '.cdk-overlay-container button.bard-mode-list-button',
      '.cdk-overlay-container [data-test-id^="bard-mode-option"]',
      'button.bard-mode-list-button',
      '[data-test-id^="bard-mode-option"]',
      '.cdk-overlay-container .mat-mdc-menu-panel [role="menuitem"]',
      '.cdk-overlay-container [role="listbox"] [role="option"]',
    ],
    new_chat_button: [
      '[data-test-id="new-chat-button"]',
      'a[aria-label*="New chat" i]',
      'button[aria-label*="New chat" i]',
      'a[aria-label*="新对话"]',
      'button[aria-label*="新对话"]',
    ],
    sidebar_toggle: [
      '[data-test-id="side-nav-menu-button"]',
      'button.side-nav-menu-button',
      'button[aria-label*="Main menu" i]',
      'button[aria-label*="主菜单"]',
      'button[aria-label*="Navigation menu" i]',
      'button[aria-label*="导航菜单"]',
    ],
    sidebar_links: [
      '[data-test-id="conversations-list"] a[href*="/app/"]',
      'conversations-list a[href*="/app/"]',
      'bard-sidenav a[href*="/app/"]',
      'mat-sidenav a[href*="/app/"]',
      'nav a[href*="/app/"]',
      'aside a[href*="/app/"]',
    ],
    sidebar_title: [
      '.conversation-title',
      '[data-test-id="conversation-title"]',
      '.gds-label-l',
      'span',
    ],
    forbidden_ancestors: [
      'footer',
      '[role="contentinfo"]',
      '[class*="account" i]',
      '[class*="footer" i]',
      '[data-test-id*="settings" i]',
      '[data-test-id*="account" i]',
    ],
  },
  behavior: {
    input_mode: 'quill_paragraphs',
    submit_fallback_enter: true,
    stable_ms: 1200,
    poll_interval_ms: 400,
    click_verify_hit: true,
    response_format: 'markdown_dom',
  },
};

export async function loadStoredSiteProfiles(): Promise<WebAiSiteProfile[]> {
  try {
    const data = await chrome.storage.local.get([SITE_PROFILES_STORAGE_KEY]);
    const list = data[SITE_PROFILES_STORAGE_KEY];
    if (Array.isArray(list) && list.length > 0) {
      return list as WebAiSiteProfile[];
    }
  } catch {
    // ignore storage errors
  }
  return [DEFAULT_GEMINI_PROFILE];
}

export async function saveStoredSiteProfiles(profiles: WebAiSiteProfile[]): Promise<void> {
  if (!Array.isArray(profiles) || profiles.length === 0) return;
  try {
    await chrome.storage.local.set({ [SITE_PROFILES_STORAGE_KEY]: profiles });
  } catch {
    // ignore storage errors
  }
}

export function matchSiteProfile(
  urlStr: string,
  profiles: WebAiSiteProfile[]
): WebAiSiteProfile | null {
  if (!urlStr) return null;
  let parsed: URL;
  try {
    parsed = new URL(urlStr);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'https:') return null;
  const host = parsed.hostname.toLowerCase();
  const pathname = parsed.pathname || '/';

  for (const p of profiles) {
    if (!p || !p.enabled) continue;
    const hosts = Array.isArray(p.host_patterns) ? p.host_patterns : [];
    const hostMatched = hosts.some((h) => {
      const pattern = String(h || '').trim().toLowerCase();
      if (!pattern) return false;
      if (pattern.startsWith('*.')) {
        const suffix = pattern.slice(1); // '.example.com'
        return host.endsWith(suffix) && host.length > suffix.length;
      }
      return pattern === host;
    });
    if (!hostMatched) continue;
    if (p.ignore_path_regex) {
      try {
        if (new RegExp(p.ignore_path_regex, 'i').test(pathname)) {
          return null;
        }
      } catch {
        // ignore invalid regex
      }
    }
    return p;
  }
  return null;
}
