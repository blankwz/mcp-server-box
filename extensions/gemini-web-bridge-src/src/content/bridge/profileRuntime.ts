import {
  DEFAULT_GEMINI_PROFILE,
  type WebAiProfileBehavior,
  type WebAiProfileSelectors,
  type WebAiSiteProfile,
} from '../../shared/siteProfiles';

let activeProfile: WebAiSiteProfile = DEFAULT_GEMINI_PROFILE;

export function getActiveProfile(): WebAiSiteProfile {
  return activeProfile;
}

export function setActiveProfile(profile: WebAiSiteProfile): void {
  activeProfile = profile;
}

export function getSel(key: keyof WebAiProfileSelectors, fallback: string[]): string[] {
  const list = activeProfile?.selectors?.[key];
  return Array.isArray(list) && list.length > 0 ? list : fallback;
}

export function getBehavior(): WebAiProfileBehavior {
  return activeProfile?.behavior || DEFAULT_GEMINI_PROFILE.behavior;
}

export function cleanModelTitle(raw: string): string {
  return String(raw || '')
    .replace(/\b(keyboard_arrow_down|arrow_drop_down|expand_more|check|done)\b/gi, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

export function findInputEl(): HTMLElement | null {
  const selectors = getSel('input', DEFAULT_GEMINI_PROFILE.selectors.input);
  for (const sel of selectors) {
    const el = document.querySelector<HTMLElement>(sel);
    if (el) return el;
  }
  return null;
}

export function findSendButton(): HTMLButtonElement | null {
  const selectors = getSel('send_button', DEFAULT_GEMINI_PROFILE.selectors.send_button);
  for (const sel of selectors) {
    const btn = document.querySelector<HTMLButtonElement>(sel);
    if (btn && !btn.disabled && btn.getAttribute('aria-disabled') !== 'true') {
      return btn;
    }
  }
  return null;
}

export function isGenerating(): boolean {
  const stopSelectors = getSel('stop_button', DEFAULT_GEMINI_PROFILE.selectors.stop_button);
  return stopSelectors.some((sel) => Boolean(document.querySelector(sel)));
}

export function detectModelLabel(): string {
  const selectors = getSel('model_label', DEFAULT_GEMINI_PROFILE.selectors.model_label);
  const blocked = /^(menu|main menu|google apps|account|settings|菜单|主菜单|账号|设置)$/i;
  for (const sel of selectors) {
    const el = document.querySelector(sel);
    const txt = cleanModelTitle(el && el.textContent ? el.textContent : '');
    if (txt && txt.length <= 48 && !blocked.test(txt)) {
      return txt;
    }
  }
  return activeProfile?.id === 'gemini' ? 'gemini-web' : activeProfile?.id || 'web-ai';
}

export function extractConversationId(url: string): string {
  const pattern = activeProfile?.conversation_id_regex || DEFAULT_GEMINI_PROFILE.conversation_id_regex;
  try {
    const m = String(url || '').match(new RegExp(pattern));
    return m && m[1] ? m[1] : '';
  } catch {
    const m = String(url || '').match(/\/(?:u\/\d+\/)?app\/([a-zA-Z0-9_-]+)/);
    return m ? m[1] : '';
  }
}

export function getUserQueryNodes(): Element[] {
  const candidates = getSel('user_query', DEFAULT_GEMINI_PROFILE.selectors.user_query);
  for (const sel of candidates) {
    const list = Array.from(document.querySelectorAll(sel));
    if (list.length > 0) return list;
  }
  return [];
}

export function getResponseNodes(): Element[] {
  const candidates = getSel('model_response', DEFAULT_GEMINI_PROFILE.selectors.model_response);
  for (const sel of candidates) {
    const list = Array.from(document.querySelectorAll(sel));
    if (list.length > 0) return list;
  }
  return [];
}

export function isInsideForbiddenFooter(el: Element): boolean {
  const list = getSel('forbidden_ancestors', DEFAULT_GEMINI_PROFILE.selectors.forbidden_ancestors);
  try {
    return Boolean(el.closest(list.join(', ')));
  } catch {
    return Boolean(
      el.closest(
        'footer, [class*="account" i], [class*="footer" i], [data-test-id*="settings" i], [data-test-id*="account" i], [role="contentinfo"]'
      )
    );
  }
}

export function probeActiveSelectors(): {
  ok: boolean;
  profile_id: string;
  report: Record<string, { matched: number; winning_selector: string }>;
} {
  const selectors = activeProfile?.selectors || DEFAULT_GEMINI_PROFILE.selectors;
  const report: Record<string, { matched: number; winning_selector: string }> = {};
  for (const [key, list] of Object.entries(selectors)) {
    const arr = Array.isArray(list) ? list : [];
    let matched = 0;
    let winning = '';
    for (const sel of arr) {
      try {
        const count = document.querySelectorAll(sel).length;
        if (count > 0) {
          matched = count;
          winning = sel;
          break;
        }
      } catch {
        // ignore invalid selector
      }
    }
    report[key] = { matched, winning_selector: winning };
  }
  return {
    ok: true,
    profile_id: activeProfile?.id || 'gemini',
    report,
  };
}
