/**
 * Adapted from LodyAI/Lody (Apache-2.0):
 * - packages/components/src/components/chat/attachment-add-menu.tsx
 * - packages/components/src/components/chat/composer-image-peek.tsx
 */
import { useState } from 'react';
import { Popover, Tag, Tooltip } from 'antd';
import {
  FileTextOutlined,
  PaperClipOutlined,
  PictureOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { BotBlueprintItem } from '../../bots/botFactoryTypes';
import type { LocalAttachmentDraft } from './fileDrop';
import styles from '../chatWorkspace.module.css';

export interface ComposerAddMenuProps {
  disabled?: boolean;
  hasWorkspace: boolean;
  activeBot: BotBlueprintItem | null;
  onPickLocalFiles: () => void;
  onOpenMentions: () => void;
  onToggleSlash: () => void;
  onRunBotPrompt?: (bot: BotBlueprintItem) => void;
}

export function ComposerAddMenu({
  disabled = false,
  hasWorkspace,
  activeBot,
  onPickLocalFiles,
  onOpenMentions,
  onToggleSlash,
  onRunBotPrompt,
}: ComposerAddMenuProps) {
  const [open, setOpen] = useState(false);

  const menuContent = (
    <div className={styles.addMenuPopover}>
      <button
        type="button"
        className={styles.selectorFooterAction}
        onClick={() => {
          setOpen(false);
          onPickLocalFiles();
        }}
      >
        <PaperClipOutlined className={styles.selectorOptionIcon} />
        <span className={styles.selectorOptionMain}>添加本地文件 / 图片</span>
      </button>
      <button
        type="button"
        className={styles.selectorFooterAction}
        disabled={!hasWorkspace}
        onClick={() => {
          setOpen(false);
          onOpenMentions();
        }}
      >
        <FileTextOutlined className={styles.selectorOptionIcon} />
        <span className={styles.selectorOptionMain}>
          {hasWorkspace ? '@提及项目文件与任务' : '@提及（需先在上方绑定项目）'}
        </span>
      </button>
      <button
        type="button"
        className={styles.selectorFooterAction}
        onClick={() => {
          setOpen(false);
          onToggleSlash();
        }}
      >
        <ThunderboltOutlined className={styles.selectorOptionIcon} />
        <span className={styles.selectorOptionMain}>插入 / 快捷指令模板</span>
      </button>
      {activeBot && activeBot.prompt && onRunBotPrompt && (
        <>
          <div className={styles.selectorDivider} />
          <button
            type="button"
            className={styles.selectorFooterAction}
            onClick={() => {
              setOpen(false);
              onRunBotPrompt(activeBot);
            }}
          >
            <PlayCircleOutlined className={styles.selectorOptionIcon} />
            <span className={styles.selectorOptionMain}>
              执行 Bot「{activeBot.name}」默认任务
            </span>
          </button>
        </>
      )}
    </div>
  );

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (!disabled) setOpen(next);
      }}
      content={menuContent}
      trigger="click"
      placement="topLeft"
      arrow={false}
      overlayClassName={styles.selectorPopoverOverlay}
    >
      <Tooltip title={open ? undefined : '添加文件、提及上下文或快捷指令'}>
        <button
          type="button"
          disabled={disabled}
          aria-label="添加附件或快捷操作"
          className={styles.lodyGhostIconBtn}
        >
          <PlusOutlined />
        </button>
      </Tooltip>
    </Popover>
  );
}

export interface ComposerImagePeekChipProps {
  attachment: LocalAttachmentDraft;
  onRemove: (id: string) => void;
}

export function ComposerImagePeekChip({
  attachment,
  onRemove,
}: ComposerImagePeekChipProps) {
  const [dims, setDims] = useState<{ w: number; h: number } | null>(null);
  const sizeLabel =
    attachment.size >= 1024 * 1024
      ? `${(attachment.size / (1024 * 1024)).toFixed(1)} MB`
      : `${Math.max(1, Math.round(attachment.size / 1024))} KB`;

  if (attachment.kind !== 'image' || !attachment.previewUrl) {
    return (
      <Tag
        closable
        color="cyan"
        icon={<PaperClipOutlined />}
        onClose={() => onRemove(attachment.id)}
      >
        {attachment.name} ({sizeLabel})
      </Tag>
    );
  }

  const previewCard = (
    <div className={styles.imagePeekPanel}>
      <img
        src={attachment.previewUrl}
        alt={attachment.name}
        className={styles.imagePeekImg}
        onLoad={(e) =>
          setDims({
            w: e.currentTarget.naturalWidth,
            h: e.currentTarget.naturalHeight,
          })
        }
      />
      <div className={styles.imagePeekCaption}>
        <span className={styles.imagePeekName}>{attachment.name}</span>
        <span className={styles.imagePeekSize}>
          {dims ? `${dims.w}×${dims.h} · ` : ''}
          {sizeLabel}
        </span>
      </div>
    </div>
  );

  return (
    <Popover
      content={previewCard}
      trigger="hover"
      placement="topLeft"
      arrow={false}
      overlayClassName={styles.selectorPopoverOverlay}
    >
      <Tag
        closable
        color="green"
        icon={<PictureOutlined />}
        className={styles.pointerTag}
        onClose={(e) => {
          e.stopPropagation();
          onRemove(attachment.id);
        }}
      >
        {attachment.name}
      </Tag>
    </Popover>
  );
}
