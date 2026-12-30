import { Button, Drawer, Input, Popconfirm } from 'antd';
import styles from './BotChatroomWorkspace.module.css';

interface Props {
  open: boolean;
  botName?: string;
  memoryDraft: string;
  saving: boolean;
  onClose: () => void;
  onChangeDraft: (val: string) => void;
  onSave: () => void;
}

export function BotMemoryDrawer({
  open,
  botName,
  memoryDraft,
  saving,
  onClose,
  onChangeDraft,
  onSave,
}: Props) {
  return (
    <Drawer
      title={botName ? `Bot 持久记忆 · ${botName}` : 'Bot 持久记忆'}
      open={open}
      onClose={onClose}
      width={520}
      extra={
        <div className={`mb-row ${styles.rowGap8}`}>
          {memoryDraft.trim() && (
            <Popconfirm
              title="确认清空该 Bot 的全部记忆？"
              okText="清空"
              cancelText="保留"
              onConfirm={() => onChangeDraft('')}
            >
              <Button size="small" danger>
                清空
              </Button>
            </Popconfirm>
          )}
          <Button size="small" type="primary" loading={saving} onClick={onSave}>
            保存记忆
          </Button>
        </div>
      }
    >
      <div className="mb-stack-12">
        <div className="mb-text-xs mb-muted">
          每次心跳与派单时，McpHome 都会把这里的记忆内容自动注入给 Bot。你可以直接写入长期项目规范、偏好或禁忌，也可以删掉过时的历史记录（Ctrl/Cmd+Enter 快捷保存）。
        </div>
        <Input.TextArea
          rows={14}
          value={memoryDraft}
          onChange={(e) => onChangeDraft(e.target.value)}
          onKeyDown={(e) => {
            if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !saving) {
              e.preventDefault();
              onSave();
            }
          }}
          placeholder="例如：&#10;- 每次修改代码后必须运行 cargo test --locked 和 npm run build&#10;- 所有 UI 标签与按钮禁止使用 emoji&#10;- 仅做本地 git commit，除非明确要求否则不要 push"
        />
      </div>
    </Drawer>
  );
}
