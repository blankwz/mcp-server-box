import { useEffect } from 'react';
import { Button } from 'antd';
import styles from './ui.module.css';

export interface StickySaveBarProps {
  open: boolean;
  count?: number;
  summary?: string;
  saving?: boolean;
  saveText?: string;
  discardText?: string;
  onSave: () => void;
  onDiscard: () => void;
}

export function StickySaveBar({
  open,
  count,
  summary,
  saving = false,
  saveText = '保存',
  discardText = '放弃',
  onSave,
  onDiscard,
}: StickySaveBarProps) {
  useEffect(() => {
    if (!open || typeof document === 'undefined') return;
    document.body.dataset.mbSavebar = '1';
    return () => {
      delete document.body.dataset.mbSavebar;
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = '';
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        if (!saving) {
          onSave();
        }
      }
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('beforeunload', onBeforeUnload);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open, saving, onSave]);

  if (!open) return null;

  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform || '');
  const saveShortcut = isMac ? '⌘S' : 'Ctrl+S';
  const label =
    summary || (count !== undefined && count > 0 ? `有 ${count} 项改动未保存` : '有未保存的改动');

  return (
    <div className={styles.saveBar} role="region" aria-label="未保存改动操作栏" aria-live="polite">
      <span className={styles.saveBarText}>{label}</span>
      <div className={styles.saveBarActions}>
        <Button onClick={onDiscard} disabled={saving}>
          {discardText}
        </Button>
        <Button type="primary" loading={saving} onClick={onSave}>
          <span>{saveText}</span>
          {!saving && <kbd className={styles.saveBarKbd}>{saveShortcut}</kbd>}
        </Button>
      </div>
    </div>
  );
}
