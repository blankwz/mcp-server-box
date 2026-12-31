import { enqueueTabOp, getTabQueueDepth } from './tabQueue';
import { getActiveTabsMap, scanWebAiTabs } from './tabScanner';
import { friendlyTabError, type BridgeDispatchDeps } from './tabActions';
import { ensureTabAwake } from './tabWakeup';

export async function handleChatRequest(
  msg: Record<string, unknown>,
  deps: BridgeDispatchDeps
): Promise<void> {
  const request_id = String(msg.request_id || '');
  const tab_id = typeof msg.tab_id === 'number' ? msg.tab_id : undefined;
  const prompt = String(msg.prompt || '');
  const system_prompt = String(msg.system_prompt || '');
  const new_chat = Boolean(msg.new_chat);
  const fire_and_forget = Boolean(msg.fire_and_forget);
  const timeout_secs = Number(msg.timeout_secs) || 180;
  const attachments = Array.isArray(msg.attachments) ? msg.attachments : [];

  const tabs = await scanWebAiTabs();
  let target = tab_id != null ? tabs.find((t) => t.tab_id === tab_id) : undefined;
  if (tab_id == null) {
    target = tabs.find((t) => !t.busy) || tabs[0];
  }
  if (!target) {
    deps.sendJson({
      type: 'chat_error',
      request_id,
      error:
        tab_id != null
          ? `指定的 Chrome 标签页 #${tab_id} 已关闭，请重新选择标签页或切换为自动调度`
          : 'Chrome 中没有打开且已登录的受支持 Web AI 标签页',
    });
    return;
  }

  const targetTab = target;
  const combinedPrompt = system_prompt
    ? `[System Instruction]\n${system_prompt}\n\n[User]\n${prompt}`
    : prompt;

  await enqueueTabOp(targetTab.tab_id, async () => {
    const tabsMap = getActiveTabsMap();
    const liveTab = tabsMap.get(targetTab.tab_id) || targetTab;
    liveTab.busy = true;
    liveTab.queue_depth = getTabQueueDepth(targetTab.tab_id);
    tabsMap.set(targetTab.tab_id, liveTab);
    deps.sendJson({ type: 'tabs_update', tabs: Array.from(tabsMap.values()) });

    try {
      await ensureTabAwake(targetTab.tab_id);
      const res = await chrome.tabs.sendMessage(targetTab.tab_id, {
        type: 'run_chat',
        request_id,
        prompt: combinedPrompt,
        new_chat,
        fire_and_forget,
        timeout_secs,
        attachments,
      });
      if (res && res.ok) {
        deps.sendJson({
          type: 'chat_done',
          request_id,
          content: res.content || '',
          model: res.model || liveTab.model || 'gemini-web',
          tab_id: targetTab.tab_id,
          queued_async: Boolean(res.queued_async),
        });
      } else {
        deps.sendJson({
          type: 'chat_error',
          request_id,
          error: (res && res.error) || '页面执行对话失败',
        });
      }
    } catch (e) {
      deps.sendJson({
        type: 'chat_error',
        request_id,
        error: friendlyTabError(e),
      });
    } finally {
      await deps.pushTabsUpdate();
    }
  });
}
