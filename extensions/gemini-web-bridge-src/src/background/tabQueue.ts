// Per-tab FIFO serial queue with depth tracking so concurrent clicks/messages
// on the same browser tab never race over DOM state.

const tabQueues = new Map<number, Promise<unknown>>();
const tabQueueDepths = new Map<number, number>();

export function getTabQueueDepth(tabId: number): number {
  return tabQueueDepths.get(tabId) || 0;
}

export function enqueueTabOp<T>(tabId: number, fn: () => Promise<T>): Promise<T> {
  const prevDepth = tabQueueDepths.get(tabId) || 0;
  tabQueueDepths.set(tabId, prevDepth + 1);
  const prev = tabQueues.get(tabId) || Promise.resolve();
  const run = prev.then(fn, fn);
  const settled = run.finally(() => {
    const nextDepth = Math.max(0, (tabQueueDepths.get(tabId) || 1) - 1);
    if (nextDepth === 0) {
      tabQueueDepths.delete(tabId);
    } else {
      tabQueueDepths.set(tabId, nextDepth);
    }
    if (tabQueues.get(tabId) === settled) {
      tabQueues.delete(tabId);
    }
  });
  tabQueues.set(tabId, settled);
  return run;
}
