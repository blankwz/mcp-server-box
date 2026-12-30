const stateBadge = document.getElementById('stateBadge');
const wsUrlEl = document.getElementById('wsUrl');
const tokenEl = document.getElementById('token');
const saveBtn = document.getElementById('saveBtn');
const errorBox = document.getElementById('errorBox');
const tabCount = document.getElementById('tabCount');
const tabList = document.getElementById('tabList');

function render(res) {
  if (!res) return;
  wsUrlEl.value = res.wsUrl || 'ws://127.0.0.1:18787/ws/gemini-web-ext';
  tokenEl.value = res.token || '';
  if (res.state === 'connected') {
    stateBadge.textContent = '已连接';
    stateBadge.className = 'badge ok';
  } else if (res.state === 'connecting') {
    stateBadge.textContent = '连接中';
    stateBadge.className = 'badge warn';
  } else {
    stateBadge.textContent = '未连接';
    stateBadge.className = 'badge err';
  }
  errorBox.textContent = res.lastError || '';
  const tabs = Array.isArray(res.tabs) ? res.tabs : [];
  tabCount.textContent = String(tabs.length);
  tabList.innerHTML = '';
  if (tabs.length === 0) {
    tabList.textContent = '请先打开 https://gemini.google.com 并登录';
    return;
  }
  for (const t of tabs) {
    const div = document.createElement('div');
    div.className = 'tab-item';
    const title = document.createElement('div');
    title.textContent = `#${t.tab_id} ${t.title || 'Gemini'}`;
    const meta = document.createElement('div');
    meta.className = 'tab-meta';
    meta.textContent = `模型: ${t.model || 'gemini-web'} · ${t.busy ? '忙碌' : '空闲'}`;
    div.appendChild(title);
    div.appendChild(meta);
    tabList.appendChild(div);
  }
}

function refresh() {
  chrome.runtime.sendMessage({ type: 'popup_status' }, render);
}

saveBtn.addEventListener('click', () => {
  saveBtn.disabled = true;
  chrome.runtime.sendMessage(
    {
      type: 'popup_save_and_connect',
      wsUrl: wsUrlEl.value.trim(),
      token: tokenEl.value.trim(),
    },
    () => {
      setTimeout(() => {
        saveBtn.disabled = false;
        refresh();
      }, 600);
    }
  );
});

refresh();
