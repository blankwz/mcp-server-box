import React from 'react';
import { Button, Dropdown, Tooltip } from 'antd';
import type { MenuProps } from 'antd';
import { MoreOutlined } from '@ant-design/icons';

export interface ActionMenuItem {
  key: string;
  label: React.ReactNode;
  icon?: React.ReactNode;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

export interface ActionMenuProps {
  items: ActionMenuItem[];
  ariaLabel?: string;
  size?: 'small' | 'middle';
}

/**
 * Standard `⋯` row/detail overflow menu.
 * Automatically places `danger` items at the bottom separated by a divider.
 */
export function ActionMenu({
  items,
  ariaLabel = '更多操作',
  size = 'small',
}: ActionMenuProps) {
  if (items.length === 0) return null;

  const normal = items.filter((i) => !i.danger);
  const dangerous = items.filter((i) => i.danger);

  const menuItems: MenuProps['items'] = [
    ...normal.map((item) => ({
      key: item.key,
      label: item.label,
      icon: item.icon,
      disabled: item.disabled,
      onClick: (info: { domEvent: React.MouseEvent | React.KeyboardEvent }) => {
        info.domEvent.stopPropagation();
        item.onClick();
      },
    })),
    ...(normal.length > 0 && dangerous.length > 0 ? [{ type: 'divider' as const }] : []),
    ...dangerous.map((item) => ({
      key: item.key,
      label: item.label,
      icon: item.icon,
      danger: true,
      disabled: item.disabled,
      onClick: (info: { domEvent: React.MouseEvent | React.KeyboardEvent }) => {
        info.domEvent.stopPropagation();
        item.onClick();
      },
    })),
  ];

  return (
    <Dropdown menu={{ items: menuItems }} trigger={['click']} placement="bottomRight">
      <Tooltip title={ariaLabel}>
        <Button
          type="text"
          size={size}
          icon={<MoreOutlined />}
          aria-label={ariaLabel}
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
        />
      </Tooltip>
    </Dropdown>
  );
}
