// mcp-server-box Gemini Web Bridge — Content Script (isolated world on gemini.google.com)

let isBusy = false;

function findInputEl() {
  const selectors = [
    'rich-textarea .ql-editor[contenteditable="true"]',
    'div.ql-editor[contenteditable="true"]',
    'rich-textarea [contenteditable="true"]',
    '[role="textbox"][contenteditable="true"]',
    'textarea[aria-label*="prompt" i]',
  ];
  for (const sel of selectors) {
    const el = document.querySelector(sel);
    if (el) return el;
  }
  return null;
}

function findSendButton() {
  const selectors = [
    'button.send-button',
    'button[aria-label*="Send message" i]',
    'button[aria-label*="Send" i]',
    'button[aria-label*="发送"]',
    'button[data-test-id="send-button"]',
  ];
  for (const sel of selectors) {
    const btn = document.querySelector(sel);
    if (btn && !btn.disabled && btn.getAttribute('aria-disabled') !== 'true') {
      return btn;
    }
  }
  return null;
}

function isGenerating() {
  const stopSelectors = [
    'button[aria-label*="Stop generating" i]',
    'button[aria-label*="Stop response" i]',
    'button[aria-label*="停止"]',
    'button.stop-button',
    '.response-streaming',
  ];
  return stopSelectors.some((sel) => Boolean(document.querySelector(sel)));
}

function detectModelLabel() {
  const selectors = [
    '[data-test-id="bard-mode-menu-button"]',
    'button.gds-mode-switch-button',
    'bard-mode-switcher button',
    'button.logo-pill-btn',
  ];
  const blocked = /^(menu|main menu|google apps|account|settings|菜单|主菜单|账号|设置)$/i;
  for (const sel of selectors) {
    const el = document.querySelector(sel);
    const txt = (el && el.textContent ? el.textContent : '').replace(/\s+/g, ' ').trim();
    if (txt && txt.length <= 48 && !blocked.test(txt)) {
      return txt;
    }
  }
  return 'gemini-web';
}

function getResponseNodes() {
  const candidates = [
    'model-response .model-response-text',
    'model-response message-content',
    'model-response .markdown',
    'message-content .markdown',
    'model-response',
  ];
  for (const sel of candidates) {
    const list = Array.from(document.querySelectorAll(sel));
    if (list.length > 0) return list;
  }
  return [];
}

function extractNodeText(node) {
  if (!node) return '';
  return (node.innerText || node.textContent || '').trim();
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function setPromptText(el, text) {
  el.focus();
  if (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') {
    el.value = text;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return;
  }
  // Contenteditable / Quill editor on gemini.google.com — preserve multiline paragraphs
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
}

async function clickNewChatIfRequested(newChat) {
  if (!newChat) return;
  const selectors = [
    'a[aria-label*="New chat" i]',
    'button[aria-label*="New chat" i]',
    'a[aria-label*="新对话"]',
    'button[aria-label*="新对话"]',
    '[data-test-id="new-chat-button"]',
  ];
  for (const sel of selectors) {
    const btn = document.querySelector(sel);
    if (btn) {
      btn.click();
      // Wait for Angular router to clear old conversation nodes (up to 1.5s)
      for (let i = 0; i < 10; i++) {
        await sleep(150);
        if (getResponseNodes().length === 0) break;
      }
      return;
    }
  }
}

async function runChat(prompt, requestId, newChat, timeoutSecs) {
  if (isBusy) {
    return { ok: false, error: '当前标签页正在执行另一条对话，请稍候或打开新标签页' };
  }
  isBusy = true;
  try {
    await clickNewChatIfRequested(newChat);
    const input = findInputEl();
    if (!input) {
      return { ok: false, error: '未找到 Gemini 输入框，请确认页面已完全加载且已登录' };
    }

    const beforeNodes = getResponseNodes();
    const beforeCount = beforeNodes.length;
    const beforeLastText = beforeCount > 0 ? extractNodeText(beforeNodes[beforeCount - 1]) : '';

    await setPromptText(input, prompt);
    let sendBtn = null;
    for (let i = 0; i < 5; i++) {
      await sleep(120);
      sendBtn = findSendButton();
      if (sendBtn) break;
    }
    if (sendBtn) {
      sendBtn.click();
    } else {
      input.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true })
      );
    }

    const waitMs = Math.min(600, Math.max(15, Number(timeoutSecs) || 180)) * 1000;
    const deadline = Date.now() + waitMs;
    let lastText = '';
    let stableSince = 0;
    let sawProgress = false;

    while (Date.now() < deadline) {
      await sleep(400);
      const nodes = getResponseNodes();
      const generating = isGenerating();
      if (generating) sawProgress = true;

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
        const delta = currentText.startsWith(lastText)
          ? currentText.slice(lastText.length)
          : '';
        if (delta) {
          chrome.runtime.sendMessage({ type: 'content_delta', request_id: requestId, text: delta });
        }
        lastText = currentText;
        stableSince = Date.now();
        sawProgress = true;
      }

      if (sawProgress && !generating && lastText.length > 0) {
        if (stableSince > 0 && Date.now() - stableSince >= 1200) {
          return { ok: true, content: lastText, model: detectModelLabel() };
        }
      }
    }

    if (lastText) {
      return { ok: true, content: lastText, model: detectModelLabel() };
    }
    return { ok: false, error: `等待 Gemini 网页响应超时（${Math.round(waitMs / 1000)}s）` };
  } finally {
    isBusy = false;
  }
}

function clickStopButton() {
  const stopSelectors = [
    'button[aria-label*="Stop generating" i]',
    'button[aria-label*="Stop response" i]',
    'button[aria-label*="停止"]',
    'button.stop-button',
  ];
  for (const sel of stopSelectors) {
    const btn = document.querySelector(sel);
    if (btn) {
      btn.click();
      return true;
    }
  }
  return false;
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg.type === 'probe') {
    sendResponse({
      model: detectModelLabel(),
      busy: isBusy || isGenerating(),
      ready: Boolean(findInputEl()),
    });
    return false;
  }
  if (msg.type === 'run_chat') {
    void runChat(
      msg.prompt || '',
      msg.request_id || '',
      Boolean(msg.new_chat),
      msg.timeout_secs
    ).then(sendResponse);
    return true;
  }
  if (msg.type === 'stop_chat') {
    const clicked = clickStopButton();
    sendResponse({ ok: clicked, error: clicked ? '' : '当前没有正在生成的回答' });
    return false;
  }
  if (msg.type === 'new_chat') {
    void clickNewChatIfRequested(true).then(() => sendResponse({ ok: true }));
    return true;
  }
  return false;
});
