import type { BridgeTabInfo } from '../shared/types';
import { enqueueTabOp } from './tabQueue';
import { isAllowedTargetUrl, scanWebAiTabs } from './tabScanner';
import { ensureTabAwake } from './tabWakeup';

export interface BridgeDispatchDeps {
  sendJson: (obj: Record<string, unknown>) => void;
  pushTabsUpdate: () => Promise<void>;
}

export function friendlyTabError(err: unknown): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (
    msg.includes('Receiving end does not exist') ||
    msg.includes('Could not establish connection')
  ) {
    return '页面内容脚本尚未注入，请刷新已打开的 Web AI 标签页后再试';
  }
  return msg;
}

export async function handleTabAction(
  msg: Record<string, unknown>,
  deps: BridgeDispatchDeps
): Promise<void> {
  const request_id = String(msg.request_id || '');
  const tab_id = typeof msg.tab_id === 'number' ? msg.tab_id : undefined;
  const action = String(msg.action || '');
  const model = String(msg.model || '');
  const navUrl = String(msg.url || '');

  const tabs = await scanWebAiTabs();
  const target =
    tab_id != null ? tabs.find((t) => t.tab_id === tab_id) : tabs[0];
  if (!target) {
    deps.sendJson({
      type: 'action_result',
      request_id,
      ok: false,
      error:
        tab_id != null
          ? `未找到目标 Chrome 标签页 #${tab_id}（可能已关闭）`
          : '未找到目标 Web AI 标签页',
    });
    return;
  }
  if (action === 'stop') {
    // Stop bypasses per-tab queue so the user can abort an active generation immediately
    try {
      const res = await chrome.tabs.sendMessage(target.tab_id, { type: 'stop_chat' });
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: Boolean(res && res.ok),
        error: (res && res.error) || '',
        data: {},
      });
    } catch (e) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await deps.pushTabsUpdate();
    }
    return;
  }

  await enqueueTabOp(target.tab_id, async () => {
    await executeQueuedTabAction(target, request_id, action, model, navUrl, deps);
  });
}

async function executeQueuedTabAction(
  target: BridgeTabInfo,
  request_id: string,
  action: string,
  model: string,
  navUrl: string,
  deps: BridgeDispatchDeps
): Promise<void> {
  if (action === 'reload') {
    try {
      await chrome.tabs.reload(target.tab_id);
      let sawLoading = false;
      for (let i = 0; i < 25; i++) {
        await new Promise((r) => setTimeout(r, 300));
        const updated = await chrome.tabs.get(target.tab_id);
        if (updated.status === 'loading') {
          sawLoading = true;
        } else if (updated.status === 'complete' && (sawLoading || i >= 3)) {
          break;
        }
      }
      // Actively probe until the newly injected content script responds
      let scriptReady = false;
      for (let attempt = 0; attempt < 15; attempt++) {
        await new Promise((r) => setTimeout(r, 400));
        try {
          const info = await chrome.tabs.sendMessage(target.tab_id, { type: 'probe' });
          if (info && typeof info === 'object') {
            scriptReady = true;
            break;
          }
        } catch {
          // Content script still mounting
        }
      }
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: true,
        error: '',
        data: { reloaded: true, ready: scriptReady, tab_id: target.tab_id },
      });
    } catch (e) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await deps.pushTabsUpdate();
    }
    return;
  }
  if (action === 'navigate') {
    if (!isAllowedTargetUrl(navUrl)) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: '仅允许跳转到已启用 Web AI 站点配方中的会话地址',
      });
      return;
    }
    try {
      await chrome.tabs.update(target.tab_id, { url: navUrl });
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: true,
        error: '',
        data: { url: navUrl },
      });
    } catch (e) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await deps.pushTabsUpdate();
    }
    return;
  }
  if (action === 'open_session') {
    if (!isAllowedTargetUrl(navUrl)) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: '仅允许打开已启用 Web AI 站点配方中的会话地址',
      });
      return;
    }
    try {
      let res = await chrome.tabs.sendMessage(target.tab_id, {
        type: 'open_session',
        url: navUrl,
      });
      if (res && res.need_tab_navigate) {
        await chrome.tabs.update(target.tab_id, { url: navUrl });
        // Wait for tab load complete (up to 6s) then poll until DOM messages render
        let sawLoading = false;
        for (let i = 0; i < 20; i++) {
          await new Promise((r) => setTimeout(r, 300));
          const updated = await chrome.tabs.get(target.tab_id);
          if (updated.status === 'loading') {
            sawLoading = true;
          } else if (updated.status === 'complete' && (sawLoading || i >= 3)) {
            break;
          }
        }
        let navRes: Record<string, unknown> | null = null;
        let emptyOkCount = 0;
        for (let attempt = 0; attempt < 8; attempt++) {
          await new Promise((r) => setTimeout(r, 550));
          try {
            const polled = await chrome.tabs.sendMessage(target.tab_id, { type: 'read_messages' });
            if (polled && polled.ok) {
              navRes = polled;
              if (Array.isArray(polled.messages) && polled.messages.length > 0) {
                break;
              }
              emptyOkCount += 1;
              if (emptyOkCount >= 3) break;
            }
          } catch {
            // Content script may still be initializing
          }
        }
        res = navRes || { ok: true, cid: '', url: navUrl, title: '', messages: [] };
      }
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: Boolean(res && res.ok),
        error: (res && res.error) || '',
        data: {
          cid: (res && res.cid) || '',
          url: (res && res.url) || navUrl,
          title: (res && res.title) || '',
          messages: Array.isArray(res && res.messages) ? res.messages : [],
        },
      });
    } catch (e) {
      deps.sendJson({
        type: 'action_result',
        request_id,
        ok: false,
        error: friendlyTabError(e),
      });
    } finally {
      await deps.pushTabsUpdate();
    }
    return;
  }
  const msgType =
    action === 'stop'
      ? 'stop_chat'
      : action === 'list_models'
        ? 'list_models'
        : action === 'switch_model'
          ? 'switch_model'
          : action === 'list_sessions'
            ? 'list_sessions'
            : action === 'read_messages'
              ? 'read_messages'
              : action === 'probe_selectors'
                ? 'probe_selectors'
                : 'new_chat';
  try {
    await ensureTabAwake(target.tab_id);
    const res = await chrome.tabs.sendMessage(target.tab_id, {
      type: msgType,
      model,
    });
    deps.sendJson({
      type: 'action_result',
      request_id,
      ok: Boolean(res && res.ok),
      error: (res && res.error) || '',
      data: {
        model: (res && res.model) || '',
        current: (res && res.current) || '',
        models: Array.isArray(res && res.models) ? res.models : [],
        sessions: Array.isArray(res && res.sessions) ? res.sessions : [],
        current_cid: (res && res.current_cid) || '',
        current_url: (res && res.current_url) || '',
        cid: (res && res.cid) || '',
        url: (res && res.url) || '',
        title: (res && res.title) || '',
        messages: Array.isArray(res && res.messages) ? res.messages : [],
        profile_id: (res && res.profile_id) || '',
        report: (res && res.report) || null,
      },
    });
  } catch (e) {
    deps.sendJson({
      type: 'action_result',
      request_id,
      ok: false,
      error: friendlyTabError(e),
    });
  } finally {
    await deps.pushTabsUpdate();
  }
}
