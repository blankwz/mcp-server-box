// mcp-server-box Web AI Bridge — Content Script (isolated world, profile-driven)

import {
  DEFAULT_GEMINI_PROFILE,
  loadStoredSiteProfiles,
  matchSiteProfile,
  type WebAiSiteProfile,
} from '../shared/siteProfiles';

let activeProfile: WebAiSiteProfile = DEFAULT_GEMINI_PROFILE;
let isBusy = false;
let stopRequested = false;
let sessionSwitchedAbort = false;
let uiActionQueue: Promise<unknown> = Promise.resolve();

function getSel(key: keyof WebAiSiteProfile['selectors'], fallback: string[]): string[] {
  const list = activeProfile?.selectors?.[key];
  return Array.isArray(list) && list.length > 0 ? list : fallback;
}

function getBehavior() {
  return activeProfile?.behavior || DEFAULT_GEMINI_PROFILE.behavior;
}

function withUiLock<T>(fn: () => Promise<T>): Promise<T> {
  const next = uiActionQueue.then(fn, fn);
  uiActionQueue = next.catch(() => {});
  return next;
}

function dismissCdkOverlay(): void {
  const target = (document.activeElement as HTMLElement) || document.body || document;
  const esc = new KeyboardEvent('keydown', {
    key: 'Escape',
    code: 'Escape',
    keyCode: 27,
    which: 27,
    bubbles: true,
    cancelable: true,
  });
  target.dispatchEvent(esc);
  document.dispatchEvent(esc);
  const backdrop = document.querySelector<HTMLElement>(
    '.cdk-overlay-backdrop.cdk-overlay-backdrop-showing'
  );
  if (backdrop) {
    backdrop.click();
  }
}

function findInputEl(): HTMLElement | null {
  const selectors = getSel('input', DEFAULT_GEMINI_PROFILE.selectors.input);
  for (const sel of selectors) {
    const el = document.querySelector<HTMLElement>(sel);
    if (el) return el;
  }
  return null;
}

function findSendButton(): HTMLButtonElement | null {
  const selectors = getSel('send_button', DEFAULT_GEMINI_PROFILE.selectors.send_button);
  for (const sel of selectors) {
    const btn = document.querySelector<HTMLButtonElement>(sel);
    if (btn && !btn.disabled && btn.getAttribute('aria-disabled') !== 'true') {
      return btn;
    }
  }
  return null;
}

function isGenerating(): boolean {
  const stopSelectors = getSel('stop_button', DEFAULT_GEMINI_PROFILE.selectors.stop_button);
  return stopSelectors.some((sel) => Boolean(document.querySelector(sel)));
}

function cleanModelTitle(raw: string): string {
  return String(raw || '')
    .replace(/\b(keyboard_arrow_down|arrow_drop_down|expand_more|check|done)\b/gi, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function detectModelLabel(): string {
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

function extractConversationId(url: string): string {
  const pattern = activeProfile?.conversation_id_regex || DEFAULT_GEMINI_PROFILE.conversation_id_regex;
  try {
    const m = String(url || '').match(new RegExp(pattern));
    return m && m[1] ? m[1] : '';
  } catch {
    const m = String(url || '').match(/\/(?:u\/\d+\/)?app\/([a-zA-Z0-9_-]+)/);
    return m ? m[1] : '';
  }
}

function getUserQueryNodes(): Element[] {
  const candidates = getSel('user_query', DEFAULT_GEMINI_PROFILE.selectors.user_query);
  for (const sel of candidates) {
    const list = Array.from(document.querySelectorAll(sel));
    if (list.length > 0) return list;
  }
  return [];
}

function extractCleanQueryText(el: Element): string {
  const clone = el.cloneNode(true) as HTMLElement;
  clone
    .querySelectorAll('.cdk-visually-hidden, .sr-only, [aria-hidden="true"]')
    .forEach((n) => n.remove());
  return (clone.innerText || clone.textContent || '').trim();
}

function getUserQueryTexts(): string[] {
  return getUserQueryNodes().map(extractCleanQueryText).filter(Boolean);
}

function promptMatchesQuery(promptHead: string, lastUserHead: string): boolean {
  if (!promptHead || !lastUserHead) return true;
  const probe = promptHead.slice(0, 12);
  const qProbe = lastUserHead.slice(0, 12);
  return (
    lastUserHead.includes(probe) ||
    promptHead.includes(qProbe) ||
    lastUserHead.startsWith(probe) ||
    promptHead.startsWith(qProbe)
  );
}

function normalizePromptHead(text: string): string {
  return String(text || '')
    .replace(/\s+/g, '')
    .toLowerCase()
    .slice(0, 24);
}

function getResponseNodes(): Element[] {
  const candidates = getSel('model_response', DEFAULT_GEMINI_PROFILE.selectors.model_response);
  for (const sel of candidates) {
    const list = Array.from(document.querySelectorAll(sel));
    if (list.length > 0) return list;
  }
  return [];
}

function domToMarkdown(node: Node | null): string {
  if (!node) return '';
  if (node.nodeType === Node.TEXT_NODE) {
    return node.nodeValue || '';
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return '';

  const el = node as HTMLElement;
  const tag = el.tagName.toLowerCase();

  if (
    tag === 'button' ||
    tag === 'svg' ||
    tag === 'style' ||
    tag === 'script' ||
    tag === 'model-thoughts' ||
    el.getAttribute('aria-hidden') === 'true' ||
    el.classList.contains('cdk-visually-hidden') ||
    el.classList.contains('sr-only') ||
    el.classList.contains('code-block-decoration') ||
    el.classList.contains('buttons')
  ) {
    return '';
  }

  if (tag === 'code-block' || tag === 'pre') {
    const codeEl = el.querySelector('code') || el;
    let lang = '';
    const langHeader = el.querySelector(
      '.code-block-decoration span, .language-label, [data-test-id="code-language"]'
    );
    if (langHeader && langHeader.textContent) {
      lang = langHeader.textContent.trim().toLowerCase().replace(/[^a-z0-9_+-]/g, '');
    }
    if (!lang && codeEl.className) {
      const m = String(codeEl.className).match(/language-([a-zA-Z0-9_+-]+)/);
      if (m) lang = m[1].toLowerCase();
    }
    const rawCode = (codeEl.textContent || '').replace(/\r\n/g, '\n').replace(/\n+$/, '');
    return `\n\n\`\`\`${lang}\n${rawCode}\n\`\`\`\n\n`;
  }

  const childrenMd = () => Array.from(el.childNodes).map(domToMarkdown).join('');

  if (tag === 'br') return '\n';
  if (tag === 'hr') return '\n\n---\n\n';
  if (tag === 'code') {
    const txt = (el.textContent || '').replace(/`/g, '\\`');
    return `\`${txt}\``;
  }
  if (tag === 'strong' || tag === 'b') {
    const inner = childrenMd().trim();
    return inner ? `**${inner}**` : '';
  }
  if (tag === 'em' || tag === 'i') {
    const inner = childrenMd().trim();
    return inner ? `*${inner}*` : '';
  }
  if (tag === 'a') {
    const href = el.getAttribute('href') || '';
    const inner = childrenMd().trim() || href;
    return href && /^https?:\/\//i.test(href) ? `[${inner}](${href})` : inner;
  }
  if (/^h[1-6]$/.test(tag)) {
    const level = Number(tag[1]);
    const inner = childrenMd().trim();
    return inner ? `\n\n${'#'.repeat(level)} ${inner}\n\n` : '';
  }
  if (tag === 'blockquote') {
    const inner = childrenMd().trim();
    if (!inner) return '';
    return (
      '\n\n' +
      inner
        .split('\n')
        .map((line) => `> ${line}`)
        .join('\n') +
      '\n\n'
    );
  }
  if (tag === 'ul' || tag === 'ol') {
    const items = Array.from(el.children)
      .filter((c) => c.tagName.toLowerCase() === 'li')
      .map((li, idx) => {
        const prefix = tag === 'ol' ? `${idx + 1}. ` : '- ';
        const body = domToMarkdown(li).trim().replace(/\n+/g, '\n  ');
        return `${prefix}${body}`;
      });
    return items.length ? `\n\n${items.join('\n')}\n\n` : '';
  }
  if (tag === 'li') {
    return childrenMd();
  }
  if (tag === 'table') {
    const rows = Array.from(el.querySelectorAll('tr')).map((tr) =>
      Array.from(tr.children).map((cell) =>
        domToMarkdown(cell).trim().replace(/\n+/g, ' ').replace(/\|/g, '\\|')
      )
    );
    if (rows.length === 0) return '';
    const header = `| ${rows[0].join(' | ')} |`;
    const sep = `| ${rows[0].map(() => '---').join(' | ')} |`;
    const body = rows.slice(1).map((r) => `| ${r.join(' | ')} |`).join('\n');
    return `\n\n${header}\n${sep}${body ? `\n${body}` : ''}\n\n`;
  }
  if (tag === 'p' || tag === 'div' || tag === 'section' || tag === 'article') {
    const inner = childrenMd();
    if (!inner.trim()) return '';
    return tag === 'p' ? `\n\n${inner.trim()}\n\n` : `${inner}\n`;
  }
  return childrenMd();
}

function extractNodeText(node: Element | null): string {
  if (!node) return '';
  if (getBehavior().response_format === 'inner_text') {
    return ((node as HTMLElement).innerText || node.textContent || '').trim();
  }
  try {
    const md = domToMarkdown(node)
      .replace(/\n{3,}/g, '\n\n')
      .trim();
    if (md) return md;
  } catch {
    // Fallback to plain text if DOM structure is unexpected
  }
  return ((node as HTMLElement).innerText || node.textContent || '').trim();
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function isSameOrDescendant(target: Element, hit: Element | null): boolean {
  if (!hit) return false;
  return hit === target || target.contains(hit) || hit.contains(target);
}

/**
 * Pixel-level human click simulation with viewport scrolling, hit-test occlusion
 * verification (prevents clicking bottom-left account/footer overlays), and full
 * PointerEvent + MouseEvent coordinates.
 */
async function simulatePixelClick(
  el: HTMLElement,
  opts: { scroll?: boolean; verifyHit?: boolean } = {}
): Promise<boolean> {
  const { scroll = true, verifyHit = true } = opts;
  if (scroll) {
    try {
      el.scrollIntoView({
        block: 'center',
        inline: 'nearest',
        behavior: 'instant' as ScrollBehavior,
      });
    } catch {
      el.scrollIntoView({ block: 'center', inline: 'nearest' });
    }
    await sleep(90);
  }

  const rect = el.getBoundingClientRect();
  if (
    rect.width < 2 ||
    rect.height < 2 ||
    rect.bottom < 0 ||
    rect.top > window.innerHeight ||
    rect.right < 0 ||
    rect.left > window.innerWidth
  ) {
    return false;
  }

  const probePoints: Array<[number, number]> = [
    [rect.left + rect.width * 0.5, rect.top + rect.height * 0.5],
    [rect.left + Math.min(28, rect.width * 0.3), rect.top + rect.height * 0.5],
    [rect.left + rect.width * 0.5, rect.top + rect.height * 0.3],
  ];

  let cx = probePoints[0][0];
  let cy = probePoints[0][1];
  let hitEl: Element = el;

  if (verifyHit) {
    let matched = false;
    for (const [px, py] of probePoints) {
      if (px < 0 || py < 0 || px > window.innerWidth || py > window.innerHeight) continue;
      const topEl = document.elementFromPoint(px, py);
      if (isSameOrDescendant(el, topEl)) {
        cx = px;
        cy = py;
        hitEl = topEl || el;
        matched = true;
        break;
      }
    }
    if (!matched) {
      return false;
    }
  }

  const sx = Math.round(window.screenX + cx);
  const sy = Math.round(window.screenY + cy);
  const commonMouse: MouseEventInit = {
    bubbles: true,
    cancelable: true,
    composed: true,
    view: window,
    clientX: Math.round(cx),
    clientY: Math.round(cy),
    screenX: sx,
    screenY: sy,
    button: 0,
    detail: 1,
  };
  const commonPointer: PointerEventInit = {
    ...commonMouse,
    pointerId: 1,
    pointerType: 'mouse',
    isPrimary: true,
    width: 1,
    height: 1,
    pressure: 0.5,
  };

  try {
    hitEl.dispatchEvent(new PointerEvent('pointerover', { ...commonPointer, pressure: 0 }));
    hitEl.dispatchEvent(new MouseEvent('mouseover', { ...commonMouse, buttons: 0 }));
    hitEl.dispatchEvent(
      new PointerEvent('pointerenter', { ...commonPointer, bubbles: false, pressure: 0 })
    );
    hitEl.dispatchEvent(
      new MouseEvent('mouseenter', { ...commonMouse, bubbles: false, buttons: 0 })
    );
    hitEl.dispatchEvent(new PointerEvent('pointerdown', { ...commonPointer, buttons: 1 }));
    hitEl.dispatchEvent(new MouseEvent('mousedown', { ...commonMouse, buttons: 1 }));
    if (typeof el.focus === 'function') {
      el.focus({ preventScroll: true });
    }
    await sleep(30);
    hitEl.dispatchEvent(
      new PointerEvent('pointerup', { ...commonPointer, buttons: 0, pressure: 0 })
    );
    hitEl.dispatchEvent(new MouseEvent('mouseup', { ...commonMouse, buttons: 0 }));
    hitEl.dispatchEvent(new MouseEvent('click', { ...commonMouse, buttons: 0 }));
  } catch {
    el.click();
  }
  return true;
}

async function setPromptText(el: HTMLElement, text: string): Promise<void> {
  el.focus();
  const mode = getBehavior().input_mode;
  if (mode === 'textarea' || el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
    const nativeSetter = Object.getOwnPropertyDescriptor(
      window.HTMLTextAreaElement.prototype,
      'value'
    )?.set;
    if (nativeSetter && el.tagName === 'TEXTAREA') {
      nativeSetter.call(el, text);
    } else {
      (el as HTMLTextAreaElement | HTMLInputElement).value = text;
    }
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return;
  }
  if (mode === 'contenteditable_text') {
    el.textContent = text;
    el.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return;
  }
  el.classList.remove('ql-blank');
  el.innerHTML = '';
  const lines = String(text).split(/\r?\n/);
  for (const line of lines) {
    const p = document.createElement('p');
    if (line.length === 0) {
      p.appendChild(document.createElement('br'));
    } else {
      p.textContent = line;
    }
    el.appendChild(p);
  }
  el.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
  el.dispatchEvent(new Event('input', { bubbles: true }));
}

async function clickNewChatIfRequested(newChat: boolean): Promise<void> {
  if (!newChat) return;
  // Already on a fresh empty conversation
  if (!extractConversationId(window.location.href) && getResponseNodes().length === 0) {
    return;
  }
  const selectors = getSel('new_chat_button', DEFAULT_GEMINI_PROFILE.selectors.new_chat_button);
  for (const sel of selectors) {
    const btn = document.querySelector<HTMLElement>(sel);
    if (
      btn &&
      !isInsideForbiddenFooter(btn) &&
      btn.getAttribute('aria-disabled') !== 'true' &&
      !(btn as HTMLButtonElement).disabled
    ) {
      const ok = await simulatePixelClick(btn, { scroll: false, verifyHit: getBehavior().click_verify_hit });
      if (!ok) btn.click();
      for (let i = 0; i < 10; i++) {
        await sleep(150);
        if (getResponseNodes().length === 0) break;
      }
      return;
    }
  }
}

async function runChat(
  prompt: string,
  requestId: string,
  newChat: boolean,
  timeoutSecs?: number,
  fireAndForget?: boolean
): Promise<{
  ok: boolean;
  content?: string;
  model?: string;
  url?: string;
  cid?: string;
  queued_async?: boolean;
  error?: string;
}> {
  if (isBusy) {
    return { ok: false, error: '当前标签页正在执行另一条对话，请稍候或打开新标签页' };
  }
  isBusy = true;
  stopRequested = false;
  sessionSwitchedAbort = false;
  try {
    await clickNewChatIfRequested(newChat);
    const input = findInputEl();
    if (!input) {
      return { ok: false, error: '未找到网页输入框，请确认页面已完全加载且已登录（或更新站点配方）' };
    }

    const beforeNodes = getResponseNodes();
    const beforeCount = beforeNodes.length;
    const beforeLastText = beforeCount > 0 ? extractNodeText(beforeNodes[beforeCount - 1]) : '';
    const beforeUserCount = getUserQueryTexts().length;
    let expectedCid = extractConversationId(window.location.href);
    const promptHead = normalizePromptHead(prompt);

    await setPromptText(input, prompt);
    let sendBtn: HTMLButtonElement | null = null;
    for (let i = 0; i < 5; i++) {
      await sleep(120);
      sendBtn = findSendButton();
      if (sendBtn) break;
    }
    if (sendBtn) {
      const clicked = await simulatePixelClick(sendBtn, { scroll: false, verifyHit: false });
      if (!clicked) sendBtn.click();
    } else if (getBehavior().submit_fallback_enter) {
      input.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true })
      );
    }

    // Fire-and-forget async mode: confirm submission was triggered (up to ~2.4s) then return immediately
    if (fireAndForget) {
      for (let i = 0; i < 12; i++) {
        await sleep(200);
        const curUserCount = getUserQueryTexts().length;
        const inputVal =
          input.tagName === 'TEXTAREA' || input.tagName === 'INPUT'
            ? (input as HTMLTextAreaElement).value.trim()
            : (input.textContent || '').trim();
        if (isGenerating() || curUserCount > beforeUserCount || inputVal.length === 0) {
          break;
        }
      }
      return {
        ok: true,
        content: '',
        model: detectModelLabel(),
        url: window.location.href,
        cid: extractConversationId(window.location.href),
        queued_async: true,
      };
    }

    const behavior = getBehavior();
    const pollMs = Math.max(150, Math.min(2000, Number(behavior.poll_interval_ms) || 400));
    const stableThresholdMs = Math.max(400, Math.min(5000, Number(behavior.stable_ms) || 1200));
    const waitMs = Math.min(600, Math.max(15, Number(timeoutSecs) || 180)) * 1000;
    const deadline = Date.now() + waitMs;
    let lastText = '';
    let stableSince = 0;
    let sawProgress = false;
    const sessionSwitchErr =
      '检测到 Chrome 标签页已切换到其他会话，已中止本次采集以防串话（请在等待回复期间勿切走该标签页会话，或切换为「异步队列」模式）';

    while (Date.now() < deadline) {
      await sleep(pollMs);
      if (sessionSwitchedAbort) {
        return { ok: false, error: sessionSwitchErr };
      }
      const currentCid = extractConversationId(window.location.href);
      const userQueries = getUserQueryTexts();
      const lastUserHead =
        userQueries.length > 0 ? normalizePromptHead(userQueries[userQueries.length - 1]) : '';

      // Session-lock check 1: if we already have a locked conversation ID, any change means user switched sessions
      if (expectedCid) {
        if (currentCid !== expectedCid) {
          return { ok: false, error: sessionSwitchErr };
        }
      } else if (currentCid) {
        // Started on fresh /app without CID; a CID just appeared — verify the last user query matches our prompt
        const queryMatches = promptMatchesQuery(promptHead, lastUserHead);
        if (userQueries.length > 0 && !queryMatches) {
          return { ok: false, error: sessionSwitchErr };
        }
        expectedCid = currentCid;
      }

      const nodes = getResponseNodes();
      // Session-lock check 2: response count shrank below baseline -> DOM was swapped to another session
      if (beforeCount > 0 && nodes.length < beforeCount) {
        return { ok: false, error: sessionSwitchErr };
      }
      // Session-lock check 3: if user queries appeared and the newest one does not match our prompt, abort
      if (
        promptHead &&
        userQueries.length > beforeUserCount &&
        lastUserHead &&
        !promptMatchesQuery(promptHead, lastUserHead)
      ) {
        return { ok: false, error: sessionSwitchErr };
      }

      const generating = isGenerating();
      if (generating) sawProgress = true;

      if (stopRequested && !generating) {
        if (lastText.length > 0) {
          return {
            ok: true,
            content: lastText,
            model: detectModelLabel(),
            url: window.location.href,
            cid: extractConversationId(window.location.href),
          };
        }
        return { ok: false, error: '已手动中止本次生成' };
      }

      let currentText = '';
      if (nodes.length > beforeCount) {
        currentText = extractNodeText(nodes[nodes.length - 1]);
      } else if (nodes.length > 0) {
        const candidate = extractNodeText(nodes[nodes.length - 1]);
        if (candidate && candidate !== beforeLastText) {
          currentText = candidate;
        }
      }

      if (currentText && currentText !== lastText) {
        // Re-check URL before emitting any delta
        const recheckCid = extractConversationId(window.location.href);
        if (expectedCid && recheckCid !== expectedCid) {
          return { ok: false, error: sessionSwitchErr };
        }
        const delta = currentText.startsWith(lastText) ? currentText.slice(lastText.length) : '';
        if (delta) {
          void chrome.runtime
            .sendMessage({ type: 'content_delta', request_id: requestId, text: delta })
            .catch(() => {});
        }
        lastText = currentText;
        stableSince = Date.now();
        sawProgress = true;
      }

      if (sawProgress && !generating && lastText.length > 0) {
        if (stableSince > 0 && Date.now() - stableSince >= stableThresholdMs) {
          const finalCid = extractConversationId(window.location.href);
          if (expectedCid && finalCid !== expectedCid) {
            return { ok: false, error: sessionSwitchErr };
          }
          return {
            ok: true,
            content: lastText,
            model: detectModelLabel(),
            url: window.location.href,
            cid: finalCid,
          };
        }
      }
    }

    const timeoutCid = extractConversationId(window.location.href);
    if (expectedCid && timeoutCid !== expectedCid) {
      return { ok: false, error: sessionSwitchErr };
    }
    if (lastText) {
      return {
        ok: true,
        content: lastText,
        model: detectModelLabel(),
        url: window.location.href,
        cid: timeoutCid,
      };
    }
    return { ok: false, error: `等待 Gemini 网页响应超时（${Math.round(waitMs / 1000)}s）` };
  } finally {
    isBusy = false;
  }
}

function clickStopButton(): boolean {
  stopRequested = true;
  const stopSelectors = getSel('stop_button', DEFAULT_GEMINI_PROFILE.selectors.stop_button);
  for (const sel of stopSelectors) {
    const btn = document.querySelector<HTMLElement>(sel);
    if (btn) {
      const rect = btn.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        btn.click();
        return true;
      }
    }
  }
  return false;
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
  const icons = Array.from(el.querySelectorAll('mat-icon, [fonticon], .google-symbols, .material-icons'));
  for (const ic of icons) {
    const t = `${ic.getAttribute('fonticon') || ''} ${ic.textContent || ''}`.trim().toLowerCase();
    if (t === 'lock' || t === 'lock_outline' || t === 'locked') {
      return true;
    }
  }
  return false;
}

function collectModelMenuItems(): Array<{ label: string; fullText: string; el: HTMLElement }> {
  const menuSelectors = getSel('model_menu_items', DEFAULT_GEMINI_PROFILE.selectors.model_menu_items);
  const nonModelPattern =
    /(上传|云端|文件|图片|照片|导入|相机|画布|工具|麦克风|设置|删除|重命名|固定|分享|导出|新对话|帮助|反馈|升级|订阅|了解更多|管理|upload|drive|file|photo|image|import|camera|canvas|tools|mic|settings|delete|rename|pin|share|export|new chat|help|feedback|upgrade|subscribe|learn more|manage)/i;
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
      const firstLine = raw.split(/\n/)[0].trim().slice(0, 48);
      if (!firstLine || firstLine.length < 2) continue;
      if (nonModelPattern.test(firstLine) || nonModelPattern.test(el.getAttribute('aria-label') || '')) {
        continue;
      }
      const key = firstLine.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      items.push({ label: firstLine, fullText: raw, el });
    }
    if (items.length > 0) break;
  }
  return items;
}

async function listWebModels() {
  if (isBusy) {
    return {
      ok: false,
      error: '当前标签页正在生成回复，暂不操作网页模型菜单',
      models: [] as string[],
      current: detectModelLabel(),
      switcher_found: false,
    };
  }
  const switcher = findModelSwitcherButton();
  if (!switcher) {
    return {
      ok: true,
      models: [] as string[],
      current: detectModelLabel(),
      switcher_found: false,
    };
  }
  const opened = await simulatePixelClick(switcher, { scroll: false, verifyHit: true });
  if (!opened) switcher.click();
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
    models: items.map((i) => i.label),
    current: detectModelLabel(),
    switcher_found: true,
  };
}

async function switchWebModel(targetName: string) {
  if (isBusy) {
    return { ok: false, error: '当前标签页正在生成回复，请等待完成后再切换模型' };
  }
  const want = String(targetName || '').trim().toLowerCase();
  if (!want) {
    return { ok: false, error: '目标模型名称不能为空' };
  }
  const switcher = findModelSwitcherButton();
  if (!switcher) {
    return { ok: false, error: '未找到 Gemini 网页端模型切换按钮' };
  }
  const opened = await simulatePixelClick(switcher, { scroll: false, verifyHit: true });
  if (!opened) switcher.click();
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

interface WebSessionItem {
  id: string;
  title: string;
  url: string;
  active: boolean;
}

interface WebSessionMessage {
  role: 'user' | 'assistant';
  content: string;
}

function scrapeSidebarSessions(): WebSessionItem[] {
  const currentCid = extractConversationId(window.location.href);
  const containerSelectors = getSel('sidebar_links', DEFAULT_GEMINI_PROFILE.selectors.sidebar_links);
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
  for (const a of links) {
    if (isInsideForbiddenFooter(a)) continue;
    const rawHref = a.getAttribute('href') || '';
    const cid = extractConversationId(rawHref);
    if (!cid || seen.has(cid)) continue;
    seen.add(cid);
    const titleEl =
      a.querySelector(
        '.conversation-title, [data-test-id="conversation-title"], .gds-label-l, span'
      ) || a;
    const rawTitle = (titleEl.textContent || a.textContent || '').replace(/\s+/g, ' ').trim();
    const title = rawTitle ? rawTitle.slice(0, 80) : `会话 ${cid.slice(0, 8)}`;
    let fullUrl = '';
    try {
      fullUrl = new URL(rawHref, window.location.origin).href;
    } catch {
      fullUrl = `https://gemini.google.com/app/${cid}`;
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

function isInsideForbiddenFooter(el: Element): boolean {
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

function isSidebarExpanded(): boolean {
  const linkSels = getSel('sidebar_links', DEFAULT_GEMINI_PROFILE.selectors.sidebar_links);
  const probeLinks: HTMLAnchorElement[] = [];
  for (const sel of linkSels.slice(0, 3)) {
    try {
      probeLinks.push(...Array.from(document.querySelectorAll<HTMLAnchorElement>(sel)));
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
  // Strictly target the TOP-LEFT main menu hamburger button; never match bottom-left account/settings cards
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

async function listWebSessions() {
  let sessions = scrapeSidebarSessions();
  let toggled = false;
  let toggleBtn: HTMLElement | null = null;
  if (sessions.length === 0 && !isBusy) {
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

function readCurrentSessionMessages(): {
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
      const qEl =
        node.querySelector('.query-text, .user-query-text') || node;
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

async function openWebSession(targetUrl: string) {
  // Allow switching sessions even while an older runChat() is waiting; signal immediate abort and wait briefly for isBusy to clear.
  if (isBusy) {
    sessionSwitchedAbort = true;
    for (let i = 0; i < 6; i++) {
      await sleep(100);
      if (!isBusy) break;
    }
  }
  const targetCid = extractConversationId(targetUrl);
  if (!targetCid) {
    return { ok: false, error: '无效的 Gemini 会话地址' };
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

  // Scroll into sidebar center and perform hit-tested pixel-level click
  const clicked = await simulatePixelClick(matchLink, { scroll: true, verifyHit: true });
  if (toggled && toggleBtn) {
    await sleep(150);
    await simulatePixelClick(toggleBtn, { scroll: false, verifyHit: true });
  }
  if (!clicked) {
    return { ok: false, need_tab_navigate: true, url: targetUrl };
  }

  // Wait for SPA route & new conversation DOM to render (avoid reading stale previous session nodes)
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

  // If SPA click didn't switch the URL (e.g. Angular ignored click), fall back to direct tab navigation
  if (extractConversationId(window.location.href) !== targetCid) {
    return { ok: false, need_tab_navigate: true, url: targetUrl };
  }

  return readCurrentSessionMessages();
}

export function initGeminiBridgeContent(): void {
  if (/\/usage(?:\/|$)/i.test(window.location.pathname) && window.location.hostname === 'gemini.google.com') {
    return;
  }

  void loadStoredSiteProfiles().then((profiles) => {
    const matched = matchSiteProfile(window.location.href, profiles);
    if (matched) {
      activeProfile = matched;
    }
  });

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg !== 'object') return false;
    if (msg.type === 'profiles_updated' && Array.isArray(msg.profiles)) {
      const matched = matchSiteProfile(window.location.href, msg.profiles as WebAiSiteProfile[]);
      if (matched) {
        activeProfile = matched;
      }
      sendResponse({ ok: true, profile_id: activeProfile?.id || '' });
      return false;
    }
    if (msg.type === 'probe') {
      sendResponse({
        model: detectModelLabel(),
        busy: isBusy || isGenerating(),
        ready: Boolean(findInputEl()),
        site_id: activeProfile?.id || 'gemini',
      });
      return false;
    }
    if (msg.type === 'run_chat') {
      void runChat(
        msg.prompt || '',
        msg.request_id || '',
        Boolean(msg.new_chat),
        msg.timeout_secs,
        Boolean(msg.fire_and_forget)
      ).then(sendResponse);
      return true;
    }
    if (msg.type === 'stop_chat') {
      const clicked = clickStopButton();
      sendResponse({ ok: clicked, error: clicked ? '' : '当前没有正在生成的回答' });
      return false;
    }
    if (msg.type === 'new_chat') {
      void withUiLock(() => clickNewChatIfRequested(true)).then(() => sendResponse({ ok: true }));
      return true;
    }
    if (msg.type === 'list_models') {
      void withUiLock(() => listWebModels()).then(sendResponse);
      return true;
    }
    if (msg.type === 'switch_model') {
      void withUiLock(() => switchWebModel(msg.model || '')).then(sendResponse);
      return true;
    }
    if (msg.type === 'list_sessions') {
      void withUiLock(() => listWebSessions()).then(sendResponse);
      return true;
    }
    if (msg.type === 'read_messages') {
      sendResponse(readCurrentSessionMessages());
      return false;
    }
    if (msg.type === 'open_session') {
      void withUiLock(() => openWebSession(msg.url || '')).then(sendResponse);
      return true;
    }
    return false;
  });
}
