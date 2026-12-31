import { DEFAULT_GEMINI_PROFILE } from '../../shared/siteProfiles';
import { isChatBusy, requestSessionSwitchAbort } from './chatRunner';
import { dismissCdkOverlay, simulatePixelClick, sleep } from './domActions';
import { extractCleanQueryText, extractNodeText } from './domMarkdown';
import {
  cleanModelTitle,
  detectModelLabel,
  extractConversationId,
  getBehavior,
  getSel,
  isInsideForbiddenFooter,
} from './profileRuntime';

export interface WebSessionItem {
  id: string;
  title: string;
  url: string;
  active: boolean;
}

export interface WebSessionMessage {
  role: 'user' | 'assistant';
  content: string;
}

const DEFAULT_NON_MODEL_PATTERN =
  /(上传|云端|文件|图片|照片|导入|相机|画布|工具|麦克风|设置|删除|重命名|固定|分享|导出|新对话|帮助|反馈|升级|订阅|了解更多|管理|upload|drive|file|photo|image|import|camera|canvas|tools|mic|settings|delete|rename|pin|share|export|new chat|help|feedback|upgrade|subscribe|learn more|manage)/i;

function getNonModelRegex(): RegExp {
  const custom = (getBehavior().model_filter_regex || '').trim();
  if (custom) {
    try {
      return new RegExp(custom, 'i');
    } catch {
      // fall back to default
    }
  }
  return DEFAULT_NON_MODEL_PATTERN;
}

function findModelSwitcherButton(): HTMLElement | null {
  const selectors = getSel('model_switcher', DEFAULT_GEMINI_PROFILE.selectors.model_switcher);
  const forbidden =
    /(上传|添加|文件|云端|工具|麦克风|设置|账号|菜单|upload|attach|add|drive|tools|mic|settings|account|menu)/i;
  for (const sel of selectors) {
    const nodes = Array.from(document.querySelectorAll<HTMLElement>(sel));
    for (const el of nodes) {
      if (isInsideForbiddenFooter(el)) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      const hint = `${el.getAttribute('aria-label') || ''} ${el.textContent || ''}`.trim();
      if (forbidden.test(hint)) continue;
      return el;
    }
  }
  return null;
}

function isModelOptionLocked(el: HTMLElement): boolean {
  if (
    el.hasAttribute('disabled') ||
    el.getAttribute('aria-disabled') === 'true' ||
    el.classList.contains('disabled')
  ) {
    return true;
  }
  const icons = Array.from(
    el.querySelectorAll('mat-icon, [fonticon], .google-symbols, .material-icons')
  );
  for (const ic of icons) {
    const t = `${ic.getAttribute('fonticon') || ''} ${ic.textContent || ''}`.trim().toLowerCase();
    if (t === 'lock' || t === 'lock_outline' || t === 'locked') {
      return true;
    }
  }
  return false;
}

function collectModelMenuItems(): Array<{ label: string; fullText: string; el: HTMLElement }> {
  const menuSelectors = getSel(
    'model_menu_items',
    DEFAULT_GEMINI_PROFILE.selectors.model_menu_items
  );
  const nonModelPattern = getNonModelRegex();
  const seen = new Set<string>();
  const items: Array<{ label: string; fullText: string; el: HTMLElement }> = [];
  for (const sel of menuSelectors) {
    const nodes = Array.from(document.querySelectorAll<HTMLElement>(sel));
    for (const el of nodes) {
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      if (isModelOptionLocked(el)) continue;
      const titleEl =
        el.querySelector(
          '.title-and-description .gds-label-l, .mode-title, [data-test-id="mode-title"], .gds-label-l, span'
        ) || el;
      const raw = cleanModelTitle(titleEl.textContent || el.textContent || '');
      const firstLine = raw.split(/\n/)[0].trim();
      const label = firstLine.length > 48 ? firstLine.slice(0, 48).trim() : firstLine;
      const fullText = cleanModelTitle(el.textContent || '');
      if (!label || label.length < 2 || nonModelPattern.test(label)) continue;
      const key = label.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      items.push({ label, fullText, el });
    }
  }
  return items;
}

export async function listWebModels() {
  if (isChatBusy()) {
    return {
      ok: false,
      error: '当前标签页正在生成回复，请稍后再读取模型列表',
      current: detectModelLabel(),
      models: [] as string[],
    };
  }
  const switcher = findModelSwitcherButton();
  if (!switcher) {
    return { ok: true, current: detectModelLabel(), models: [] as string[] };
  }
  const clicked = await simulatePixelClick(switcher, { scroll: false, verifyHit: true });
  if (!clicked) switcher.click();
  let items: Array<{ label: string; fullText: string; el: HTMLElement }> = [];
  for (let i = 0; i < 6; i++) {
    await sleep(120);
    items = collectModelMenuItems();
    if (items.length > 0) break;
  }
  dismissCdkOverlay();
  await sleep(100);
  return {
    ok: true,
    current: detectModelLabel(),
    models: items.map((i) => i.label),
  };
}

export async function switchWebModel(targetName: string) {
  if (isChatBusy()) {
    return { ok: false, error: '当前标签页正在生成回复，请稍后再切换模型' };
  }
  const want = String(targetName || '').trim().toLowerCase();
  if (!want) {
    return { ok: false, error: '目标模型名不能为空' };
  }
  const switcher = findModelSwitcherButton();
  if (!switcher) {
    return { ok: false, error: '当前网页未发现模型切换按钮（可能处于任务模式或自动模型模式）' };
  }
  const clicked = await simulatePixelClick(switcher, { scroll: false, verifyHit: true });
  if (!clicked) switcher.click();
  let items: Array<{ label: string; fullText: string; el: HTMLElement }> = [];
  for (let i = 0; i < 6; i++) {
    await sleep(120);
    items = collectModelMenuItems();
    if (items.length > 0) break;
  }
  const match =
    items.find((i) => i.label.toLowerCase() === want) ||
    items.find(
      (i) => i.label.toLowerCase().includes(want) || i.fullText.toLowerCase().includes(want)
    );
  if (!match) {
    dismissCdkOverlay();
    return {
      ok: false,
      error: `未在网页模型菜单中找到「${targetName}」`,
      models: items.map((i) => i.label),
    };
  }
  const picked = await simulatePixelClick(match.el, { scroll: true, verifyHit: true });
  if (!picked) match.el.click();
  await sleep(400);
  return {
    ok: true,
    model: detectModelLabel(),
    models: items.map((i) => i.label),
  };
}

function scrapeSidebarSessions(): WebSessionItem[] {
  const currentCid = extractConversationId(window.location.href);
  const containerSelectors = getSel('sidebar_links', DEFAULT_GEMINI_PROFILE.selectors.sidebar_links);
  const titleSelectors = getSel(
    'sidebar_title',
    DEFAULT_GEMINI_PROFILE.selectors.sidebar_title || [
      '.conversation-title',
      '[data-test-id="conversation-title"]',
      '.gds-label-l',
      'span',
    ]
  );
  let links: HTMLAnchorElement[] = [];
  for (const sel of containerSelectors) {
    const found = Array.from(document.querySelectorAll<HTMLAnchorElement>(sel));
    if (found.length > 0) {
      links = found;
      break;
    }
  }
  const seen = new Set<string>();
  const sessions: WebSessionItem[] = [];
  const titleQuery = titleSelectors.join(', ');
  for (const a of links) {
    if (isInsideForbiddenFooter(a)) continue;
    const rawHref = a.getAttribute('href') || '';
    const cid = extractConversationId(rawHref);
    if (!cid || seen.has(cid)) continue;
    seen.add(cid);
    let titleEl: Element = a;
    if (titleQuery) {
      try {
        titleEl = a.querySelector(titleQuery) || a;
      } catch {
        titleEl = a;
      }
    }
    const rawTitle = (titleEl.textContent || a.textContent || '').replace(/\s+/g, ' ').trim();
    const title = rawTitle ? rawTitle.slice(0, 80) : `会话 ${cid.slice(0, 8)}`;
    let fullUrl = '';
    try {
      fullUrl = new URL(rawHref, window.location.origin).href;
    } catch {
      fullUrl = `${window.location.origin}/app/${cid}`;
    }
    const active =
      (currentCid.length > 0 && cid === currentCid) ||
      a.classList.contains('selected') ||
      a.getAttribute('aria-current') === 'page';
    sessions.push({ id: cid, title, url: fullUrl, active });
    if (sessions.length >= 60) break;
  }
  return sessions;
}

function isSidebarExpanded(): boolean {
  const linkSels = getSel('sidebar_links', DEFAULT_GEMINI_PROFILE.selectors.sidebar_links);
  const probeLinks: HTMLAnchorElement[] = [];
  for (const sel of linkSels.slice(0, 3)) {
    try {
      const nodes = document.querySelectorAll<HTMLAnchorElement>(sel);
      for (let i = 0; i < nodes.length; i++) {
        probeLinks.push(nodes[i]);
      }
    } catch {
      // ignore invalid selector
    }
  }
  for (const a of probeLinks) {
    if (isInsideForbiddenFooter(a)) continue;
    const rect = a.getBoundingClientRect();
    if (rect.width > 40 && rect.height > 12 && rect.right > 60 && rect.left >= -5) {
      return true;
    }
  }
  return false;
}

function findSessionLinkInSidebar(targetCid: string): HTMLAnchorElement | null {
  const containerSelectors = getSel('sidebar_links', DEFAULT_GEMINI_PROFILE.selectors.sidebar_links);
  for (const sel of containerSelectors) {
    const links = Array.from(document.querySelectorAll<HTMLAnchorElement>(sel));
    const match = links.find(
      (a) =>
        !isInsideForbiddenFooter(a) &&
        extractConversationId(a.getAttribute('href') || '') === targetCid
    );
    if (match) return match;
  }
  return null;
}

function findSidebarToggleButton(): HTMLElement | null {
  const selectors = getSel('sidebar_toggle', DEFAULT_GEMINI_PROFILE.selectors.sidebar_toggle);
  const forbiddenLabel =
    /(account|profile|settings|upgrade|location|help|账号|账户|设置|升级|位置|帮助|登录)/i;
  for (const sel of selectors) {
    const nodes = Array.from(document.querySelectorAll<HTMLElement>(sel));
    for (const el of nodes) {
      if (isInsideForbiddenFooter(el)) continue;
      const label = `${el.getAttribute('aria-label') || ''} ${el.textContent || ''}`.trim();
      if (forbiddenLabel.test(label)) continue;
      const rect = el.getBoundingClientRect();
      if (
        rect.width >= 20 &&
        rect.width <= 88 &&
        rect.height >= 20 &&
        rect.height <= 88 &&
        rect.top >= 0 &&
        rect.top < 120 &&
        rect.left >= 0 &&
        rect.left < 120
      ) {
        return el;
      }
    }
  }
  return null;
}

export async function listWebSessions() {
  let sessions = scrapeSidebarSessions();
  let toggled = false;
  let toggleBtn: HTMLElement | null = null;
  if (sessions.length === 0 && !isChatBusy()) {
    toggleBtn = findSidebarToggleButton();
    if (toggleBtn) {
      await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
      toggled = true;
      for (let i = 0; i < 6; i++) {
        await sleep(150);
        sessions = scrapeSidebarSessions();
        if (sessions.length > 0) break;
      }
    }
  }
  if (toggled && toggleBtn) {
    await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
    await sleep(120);
  }
  return {
    ok: true,
    sessions,
    current_cid: extractConversationId(window.location.href),
    current_url: window.location.href,
  };
}

export function readCurrentSessionMessages(): {
  ok: boolean;
  cid: string;
  url: string;
  title: string;
  messages: WebSessionMessage[];
} {
  const turns = Array.from(document.querySelectorAll('user-query, model-response'));
  const messages: WebSessionMessage[] = [];
  for (const node of turns) {
    const tag = node.tagName.toLowerCase();
    if (tag === 'user-query') {
      const qEl = node.querySelector('.query-text, .user-query-text') || node;
      const txt = extractCleanQueryText(qEl);
      if (txt) {
        messages.push({ role: 'user', content: txt });
      }
    } else if (tag === 'model-response') {
      const rEl =
        node.querySelector('.model-response-text, message-content, .markdown') || node;
      const md = extractNodeText(rEl);
      if (md) {
        messages.push({ role: 'assistant', content: md });
      }
    }
  }
  return {
    ok: true,
    cid: extractConversationId(window.location.href),
    url: window.location.href,
    title: document.title || '',
    messages,
  };
}

export async function openWebSession(targetUrl: string) {
  if (isChatBusy()) {
    requestSessionSwitchAbort();
    for (let i = 0; i < 6; i++) {
      await sleep(100);
      if (!isChatBusy()) break;
    }
  }
  const targetCid = extractConversationId(targetUrl);
  if (!targetCid) {
    return { ok: false, error: '无效的会话地址' };
  }
  const currentCid = extractConversationId(window.location.href);
  if (currentCid === targetCid) {
    return readCurrentSessionMessages();
  }

  let toggled = false;
  let toggleBtn: HTMLElement | null = null;
  if (!isSidebarExpanded()) {
    toggleBtn = findSidebarToggleButton();
    if (toggleBtn) {
      await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
      toggled = true;
      for (let i = 0; i < 6; i++) {
        await sleep(150);
        if (isSidebarExpanded()) break;
      }
    }
  }

  const matchLink = findSessionLinkInSidebar(targetCid);
  if (!matchLink) {
    if (toggled && toggleBtn) {
      await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
    }
    return { ok: false, need_tab_navigate: true, url: targetUrl };
  }

  const prevFirstText = (
    document.querySelector('user-query, model-response')?.textContent || ''
  ).trim();

  const clicked = await simulatePixelClick(matchLink, { scroll: true, verifyHit: true });
  if (toggled && toggleBtn) {
    await sleep(150);
    await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
  }
  if (!clicked) {
    return { ok: false, need_tab_navigate: true, url: targetUrl };
  }

  let urlMatchedAt = 0;
  for (let i = 0; i < 20; i++) {
    await sleep(180);
    if (extractConversationId(window.location.href) === targetCid) {
      if (!urlMatchedAt) urlMatchedAt = Date.now();
      const firstNode = document.querySelector('user-query, model-response');
      const curFirstText = (firstNode?.textContent || '').trim();
      if (curFirstText && curFirstText !== prevFirstText) {
        await sleep(300);
        break;
      }
      if (Date.now() - urlMatchedAt >= 1500 && firstNode) {
        break;
      }
    }
  }

  if (extractConversationId(window.location.href) !== targetCid) {
    return { ok: false, need_tab_navigate: true, url: targetUrl };
  }

  return readCurrentSessionMessages();
}
