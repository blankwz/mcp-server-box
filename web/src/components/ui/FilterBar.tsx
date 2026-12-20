import React from 'react';
import { Button, Input } from 'antd';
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
  return (
    <div className={styles.filterBar}>
      <div className={styles.filterLeft}>
        {onSearchChange && (
          <div className={styles.filterSearch}>
            <Input
              allowClear
              prefix={<SearchOutlined className="mb-tertiary" />}
              placeholder={searchPlaceholder}
              value={searchValue}
              onChange={(e) => onSearchChange(e.target.value)}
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
