import React, { useEffect, useState } from 'react';
import { Input, Modal } from 'antd';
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

  return (
    <Modal
      open={open}
      title={title}
      okText={okText}
      cancelText="取消"
      okButtonProps={{
        danger: true,
        disabled: input.trim() !== confirmWord,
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
          onChange={(e) => setInput(e.target.value)}
          onPressEnter={() => {
            if (input.trim() === confirmWord && !loading) {
              onConfirm();
            }
          }}
          placeholder={`输入 ${confirmWord}`}
          autoFocus
        />
      </div>
    </Modal>
  );
}
