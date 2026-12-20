import React from 'react';
import { CopyText } from './CopyText';
import styles from './ui.module.css';

export interface KeyValueItem {
  key: string;
  label: React.ReactNode;
  value: React.ReactNode;
  copyText?: string;
  mono?: boolean;
  spanFull?: boolean;
}

export interface KeyValueListProps {
  items: KeyValueItem[];
  columns?: 1 | 2 | 3;
}

export function KeyValueList({ items, columns = 2 }: KeyValueListProps) {
  return (
    <div
      className={styles.kvGrid}
      style={{ ['--kv-cols' as string]: columns }}
    >
      {items.map((item) => (
        <div
          key={item.key}
          className={item.spanFull ? `${styles.kvItem} ${styles.kvItemFull}` : styles.kvItem}
        >
          <span className={styles.kvLabel}>{item.label}</span>
          <div className={item.mono ? `${styles.kvVal} mb-mono` : styles.kvVal}>
            {item.copyText ? (
              <CopyText
                text={item.copyText}
                displayText={typeof item.value === 'string' ? item.value : undefined}
                mono={item.mono ?? true}
              />
            ) : (
              item.value
            )}
          </div>
        </div>
      ))}
    </div>
  );
}
