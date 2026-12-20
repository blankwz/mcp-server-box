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
    if (!open) return;
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = '';
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => window.removeEventListener('beforeunload', onBeforeUnload);
  }, [open]);

  if (!open) return null;

  const label =
    summary || (count !== undefined && count > 0 ? `有 ${count} 项改动未保存` : '有未保存的改动');

  return (
    <div className={styles.saveBar} role="region" aria-label="未保存改动操作栏">
      <span className={styles.saveBarText}>{label}</span>
      <div className={styles.saveBarActions}>
        <Button onClick={onDiscard} disabled={saving}>
          {discardText}
        </Button>
        <Button type="primary" loading={saving} onClick={onSave}>
          {saveText}
        </Button>
      </div>
    </div>
  );
}
