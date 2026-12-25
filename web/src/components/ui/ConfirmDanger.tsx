import React, { useEffect, useState } from 'react';
import { Input, Modal } from 'antd';
import { CheckCircleOutlined } from '@ant-design/icons';
import styles from './ui.module.css';

export interface ConfirmDangerProps {
  open: boolean;
  title: string;
  description: React.ReactNode;
  confirmWord: string;
  okText?: string;
  loading?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

export function ConfirmDanger({
  open,
  title,
  description,
  confirmWord,
  okText = '确认执行',
  loading = false,
  onCancel,
  onConfirm,
}: ConfirmDangerProps) {
  const [input, setInput] = useState('');

  useEffect(() => {
    if (!open) {
      setInput('');
    }
  }, [open]);

  const trimmed = input.trim();
  const matched = trimmed === confirmWord;
  const mismatch = trimmed.length > 0 && !confirmWord.startsWith(trimmed);

  return (
    <Modal
      open={open}
      title={title}
      okText={okText}
      cancelText="取消"
      okButtonProps={{
        danger: true,
        disabled: !matched,
        loading,
      }}
      onCancel={onCancel}
      onOk={onConfirm}
      destroyOnClose
    >
      <div className={styles.confirmStack}>
        <div className="mb-text-sm mb-muted">{description}</div>
        <div className="mb-text-sm">
          请输入 <code className="mb-mono mb-fw-600 mb-danger">{confirmWord}</code> 以确认此操作：
        </div>
        <Input
          value={input}
          status={mismatch ? 'error' : undefined}
          suffix={
            matched ? (
              <CheckCircleOutlined className={`mb-success ${styles.copyCheckPop}`} />
            ) : undefined
          }
          onChange={(e) => setInput(e.target.value)}
          onPressEnter={() => {
            if (matched && !loading) {
              onConfirm();
            }
          }}
          placeholder={`输入 ${confirmWord}`}
          autoFocus
        />
        {matched && (
          <div className="mb-text-xs mb-success">已匹配确认词，可直接按 Enter 执行</div>
        )}
      </div>
    </Modal>
  );
}
