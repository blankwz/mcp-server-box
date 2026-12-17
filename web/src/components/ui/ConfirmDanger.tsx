import React, { useEffect, useState } from 'react';
import { Input, Modal } from 'antd';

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

export const ConfirmDanger: React.FC<ConfirmDangerProps> = ({
  open,
  title,
  description,
  confirmWord,
  okText = '确认执行',
  loading = false,
  onCancel,
  onConfirm,
}) => {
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
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <div className="text-13 text-secondary">{description}</div>
        <div className="text-13">
          请输入 <code className="font-mono fw-600 text-error">{confirmWord}</code> 以确认此操作：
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
};
