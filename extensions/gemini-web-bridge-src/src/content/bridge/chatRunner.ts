import { DEFAULT_GEMINI_PROFILE } from '../../shared/siteProfiles';
import { setPromptText, simulatePixelClick, sleep } from './domActions';
import {
  extractNodeText,
  getUserQueryTexts,
  normalizePromptHead,
  promptMatchesQuery,
} from './domMarkdown';
import {
  detectModelLabel,
  extractConversationId,
  findInputEl,
  findSendButton,
  getBehavior,
  getResponseNodes,
  getSel,
  isGenerating,
  isInsideForbiddenFooter,
} from './profileRuntime';

let isBusy = false;
let stopRequested = false;
let sessionSwitchedAbort = false;

export function isChatBusy(): boolean {
  return isBusy;
}

export function requestSessionSwitchAbort(): void {
  sessionSwitchedAbort = true;
}

export async function clickNewChatIfRequested(newChat: boolean): Promise<void> {
  if (!newChat) return;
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
      const ok = await simulatePixelClick(btn, {
        scroll: false,
        verifyHit: getBehavior().click_verify_hit,
      });
      if (!ok) btn.click();
      for (let i = 0; i < 10; i++) {
        await sleep(150);
        if (getResponseNodes().length === 0) break;
      }
      return;
    }
  }
}

export function clickStopButton(): boolean {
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

export async function runChat(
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
      return {
        ok: false,
        error: '未找到网页输入框，请确认页面已完全加载且已登录（或更新站点配方）',
      };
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

      if (expectedCid) {
        if (currentCid !== expectedCid) {
          return { ok: false, error: sessionSwitchErr };
        }
      } else if (currentCid) {
        const queryMatches = promptMatchesQuery(promptHead, lastUserHead);
        if (userQueries.length > 0 && !queryMatches) {
          return { ok: false, error: sessionSwitchErr };
        }
        expectedCid = currentCid;
      }

      const nodes = getResponseNodes();
      if (beforeCount > 0 && nodes.length < beforeCount) {
        return { ok: false, error: sessionSwitchErr };
      }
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
    return { ok: false, error: `等待网页响应超时（${Math.round(waitMs / 1000)}s）` };
  } finally {
    isBusy = false;
  }
}
