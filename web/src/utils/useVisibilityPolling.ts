import { useEffect, useRef } from 'react';

/**
 * Visibility-aware background polling hook.
 * - Runs `callback` every `intervalMs` only when `enabled` is true and `document.visibilityState === 'visible'`.
 * - Prevents overlapping invocations when an async poll is still in-flight.
 * - Immediately catches up once when the browser tab becomes visible again after >= `intervalMs`.
 */
export function useVisibilityPolling(
  callback: () => Promise<void> | void,
  intervalMs = 20_000,
  enabled = true
) {
  const cbRef = useRef(callback);
  cbRef.current = callback;

  const inFlightRef = useRef(false);
  const lastRunRef = useRef(Date.now());

  useEffect(() => {
    if (!enabled || intervalMs <= 0) return;

    const tick = async () => {
      if (document.visibilityState !== 'visible' || inFlightRef.current) return;
      inFlightRef.current = true;
      lastRunRef.current = Date.now();
      try {
        await cbRef.current();
      } finally {
        inFlightRef.current = false;
      }
    };

    const timer = window.setInterval(() => {
      void tick();
    }, intervalMs);

    const onVisibility = () => {
      if (document.visibilityState === 'visible' && Date.now() - lastRunRef.current >= intervalMs) {
        void tick();
      }
    };

    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [intervalMs, enabled]);
}
