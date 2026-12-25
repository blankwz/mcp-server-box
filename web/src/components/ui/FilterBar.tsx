import React, { useEffect, useRef } from 'react';
import { Button, Input } from 'antd';
import type { InputRef } from 'antd';
import { SearchOutlined } from '@ant-design/icons';
import styles from './ui.module.css';

export interface FilterChipOption {
  key: string;
  label: string;
  count?: number;
}

export interface FilterBarProps {
  searchValue?: string;
  searchPlaceholder?: string;
  onSearchChange?: (val: string) => void;
  chips?: FilterChipOption[];
  activeChip?: string;
  onChipChange?: (key: string) => void;
  filters?: React.ReactNode;
  resultCount?: number;
  resultUnit?: string;
  hasActiveFilter?: boolean;
  onClear?: () => void;
  extra?: React.ReactNode;
}

export function FilterBar({
  searchValue,
  searchPlaceholder = '搜索…',
  onSearchChange,
  chips,
  activeChip,
  onChipChange,
  filters,
  resultCount,
  resultUnit = '项',
  hasActiveFilter = false,
  onClear,
  extra,
}: FilterBarProps) {
  const inputRef = useRef<InputRef>(null);

  useEffect(() => {
    if (!onSearchChange) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== '/' || e.metaKey || e.ctrlKey || e.altKey) return;
      const active = document.activeElement;
      if (
        active &&
        (active.tagName === 'INPUT' ||
          active.tagName === 'TEXTAREA' ||
          active.tagName === 'SELECT' ||
          (active as HTMLElement).isContentEditable)
      ) {
        return;
      }
      if (document.querySelector('.ant-drawer-open, .ant-modal-wrap:not([style*="display: none"])')) {
        return;
      }
      e.preventDefault();
      inputRef.current?.focus();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onSearchChange]);

  return (
    <div className={styles.filterBar}>
      <div className={styles.filterLeft}>
        {onSearchChange && (
          <div className={styles.filterSearch}>
            <Input
              ref={inputRef}
              allowClear
              prefix={<SearchOutlined className="mb-tertiary" />}
              suffix={!searchValue ? <kbd className={styles.searchHintKbd}>/</kbd> : undefined}
              placeholder={searchPlaceholder}
              value={searchValue}
              onChange={(e) => onSearchChange(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  if (searchValue) {
                    e.stopPropagation();
                    onSearchChange('');
                  } else {
                    inputRef.current?.blur();
                  }
                }
              }}
            />
          </div>
        )}

        {chips && chips.length > 0 && (
          <div className={styles.filterChips} role="tablist">
            {chips.map((c) => {
              const active = c.key === activeChip;
              return (
                <button
                  key={c.key}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={
                    active ? `${styles.filterChip} ${styles.filterChipActive}` : styles.filterChip
                  }
                  onClick={() => onChipChange?.(c.key)}
                >
                  <span>{c.label}</span>
                  {c.count !== undefined && (
                    <span className={styles.filterChipCount}>{c.count}</span>
                  )}
                </button>
              );
            })}
          </div>
        )}

        {filters}

        {hasActiveFilter && onClear && (
          <Button type="link" size="small" onClick={onClear}>
            清空筛选
          </Button>
        )}
      </div>

      <div className={styles.filterRight}>
        {resultCount !== undefined && (
          <span className={styles.filterCount}>
            共 {resultCount} {resultUnit}
          </span>
        )}
        {extra}
      </div>
    </div>
  );
}
