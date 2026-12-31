import { getBehavior } from './profileRuntime';

let uiActionQueue: Promise<unknown> = Promise.resolve();

export function withUiLock<T>(fn: () => Promise<T>): Promise<T> {
  const next = uiActionQueue.then(fn, fn);
  uiActionQueue = next.catch(() => {});
  return next;
}

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function dismissCdkOverlay(): void {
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

function isSameOrDescendant(target: Element, hit: Element | null): boolean {
  if (!hit) return false;
  return hit === target || target.contains(hit) || hit.contains(target);
}

/**
 * Pixel-level human click simulation with viewport scrolling, hit-test occlusion
 * verification, and full PointerEvent + MouseEvent coordinates.
 */
export async function simulatePixelClick(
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

export async function setPromptText(el: HTMLElement, text: string): Promise<void> {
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
