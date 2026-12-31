/**
 * Ensures a Chrome tab is awake (not discarded/frozen by Chrome memory saver)
 * before sending content script messages.
 */
export async function ensureTabAwake(tabId: number): Promise<boolean> {
  try {
    const tab = await chrome.tabs.get(tabId);
    if (!tab.discarded) return true;

    await chrome.tabs.reload(tabId);
    let sawLoading = false;
    for (let i = 0; i < 25; i++) {
      await new Promise((r) => setTimeout(r, 300));
      const updated = await chrome.tabs.get(tabId);
      if (updated.status === 'loading') {
        sawLoading = true;
      } else if (updated.status === 'complete' && (sawLoading || i >= 3)) {
        break;
      }
    }

    for (let attempt = 0; attempt < 15; attempt++) {
      await new Promise((r) => setTimeout(r, 400));
      try {
        const info = await chrome.tabs.sendMessage(tabId, { type: 'probe' });
        if (info && typeof info === 'object') {
          return true;
        }
      } catch {
        // Content script still mounting
      }
    }
    return false;
  } catch {
    return false;
  }
}
