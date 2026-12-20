import { Button, Collapse, Form, Input, Modal, Select, Switch } from 'antd';
import type { FormInstance } from 'antd';
import { FolderOpenOutlined } from '@ant-design/icons';
import { WorkspaceItem } from '../../api';
import { DirBrowserModal } from './DirBrowserModal';
import styles from './workspaces.module.css';

const IGNORE_TEMPLATES = ['.env', '*.pem', 'node_modules/', 'secrets/', '.git/'];

export interface WorkspaceModalsProps {
  form: FormInstance;
  addOpen: boolean;
  editingWs: WorkspaceItem | null;
  onCancelAdd: () => void;
  onSaveAdd: () => void;
  browseOpen: boolean;
  onOpenBrowse: () => void;
  onCancelBrowse: () => void;
  onConfirmBrowse: (dir: string) => void;
  ignoreModal: { name: string; content: string } | null;
  onChangeIgnore: (content: string) => void;
  onCancelIgnore: () => void;
  onSaveIgnore: () => void;
  deleteTarget: WorkspaceItem | null;
  onCancelDelete: () => void;
  onConfirmDelete: (name: string) => void;
}

export function WorkspaceModals({
  form,
  addOpen,
  editingWs,
  onCancelAdd,
  onSaveAdd,
  browseOpen,
  onOpenBrowse,
  onCancelBrowse,
  onConfirmBrowse,
  ignoreModal,
  onChangeIgnore,
  onCancelIgnore,
  onSaveIgnore,
  deleteTarget,
  onCancelDelete,
  onConfirmDelete,
}: WorkspaceModalsProps) {
  return (
    <>
      <Modal
        open={addOpen}
        title={editingWs ? `编辑项目「${editingWs.name}」` : '添加项目文件夹'}
        okText={editingWs ? '保存修改' : '添加文件夹'}
        cancelText="取消"
        onCancel={onCancelAdd}
        onOk={onSaveAdd}
        destroyOnClose
      >
        <Form form={form} layout="vertical">
          <Form.Item
            name="path"
            label="选择本机文件夹"
            rules={[{ required: true, message: '请选择或输入目录路径' }]}
            extra={<span className="mb-text-xs mb-muted">未添加的目录 AI 完全看不到</span>}
          >
            <Input
              placeholder="例如 G:\Projects\my-app"
              addonAfter={
                <span className="mb-row" onClick={onOpenBrowse} role="button" tabIndex={0}>
                  <FolderOpenOutlined />
                  <span>浏览</span>
                </span>
              }
              onChange={(e) => {
                if (!editingWs && !form.getFieldValue('name')) {
                  const base = e.target.value
                    .replace(/[\\/]+$/, '')
                    .split(/[\\/]/)
                    .filter(Boolean)
                    .pop();
                  if (base) form.setFieldValue('name', base);
                }
              }}
            />
          </Form.Item>

          <Form.Item
            name="allowWrite"
            label="允许 AI 修改文件"
            valuePropName="checked"
            extra={<span className="mb-text-xs mb-muted">开启后每次改动都会自动保留可撤销记录</span>}
          >
            <Switch />
          </Form.Item>

          <Collapse
            size="small"
            items={[
              {
                key: 'optional',
                label: '让 AI 更好地找到它（可选）',
                children: (
                  <>
                    <Form.Item
                      name="name"
                      label="项目名称"
                      extra={<span className="mb-text-xs mb-muted">留空将根据目录名自动生成</span>}
                    >
                      <Input disabled={!!editingWs} placeholder="例如 gTool" />
                    </Form.Item>
                    <Form.Item
                      name="aliases"
                      label="别名"
                      extra={<span className="mb-text-xs mb-muted">AI 可用这些名字指代该文件夹</span>}
                    >
                      <Select mode="tags" open={false} placeholder="输入别名后按回车" />
                    </Form.Item>
                    <Form.Item name="description" label="项目说明">
                      <Input placeholder="一句简短说明" />
                    </Form.Item>
                  </>
                ),
              },
            ]}
          />
        </Form>
      </Modal>

      <DirBrowserModal
        open={browseOpen}
        initialPath={form.getFieldValue('path')}
        onCancel={onCancelBrowse}
        onConfirm={onConfirmBrowse}
      />

      <Modal
        open={!!ignoreModal}
        title={ignoreModal ? `对 AI 隐藏的文件 — ${ignoreModal.name}` : ''}
        okText="保存规则"
        cancelText="取消"
        width={600}
        onCancel={onCancelIgnore}
        onOk={onSaveIgnore}
      >
        {ignoreModal && (
          <div className="mb-stack-12">
            <div className="mb-row-wrap">
              <span className="mb-text-xs mb-muted">常用模板：</span>
              {IGNORE_TEMPLATES.map((tpl) => (
                <Button
                  key={tpl}
                  size="small"
                  onClick={() => {
                    const lines = ignoreModal.content.split('\n').map((l) => l.trim());
                    if (!lines.includes(tpl)) {
                      const sep =
                        ignoreModal.content && !ignoreModal.content.endsWith('\n') ? '\n' : '';
                      onChangeIgnore(`${ignoreModal.content}${sep}${tpl}\n`);
                    }
                  }}
                >
                  + {tpl}
                </Button>
              ))}
            </div>
            <Input.TextArea
              rows={10}
              className={styles.monoTextarea}
              value={ignoreModal.content}
              onChange={(e) => onChangeIgnore(e.target.value)}
              placeholder="每行一条规则，写法与 .gitignore 相同，例如 .env"
            />
          </div>
        )}
      </Modal>

      <Modal
        open={!!deleteTarget}
        title={deleteTarget ? `移除项目文件夹「${deleteTarget.name}」？` : ''}
        okText="移除，AI 将无法访问"
        cancelText="取消"
        okButtonProps={{ danger: true }}
        onCancel={onCancelDelete}
        onOk={() => deleteTarget && onConfirmDelete(deleteTarget.name)}
      >
        <p className="mb-text-sm mb-muted">
          移除后 AI 将无法再访问此目录，但不会删除本机上的任何真实文件。
        </p>
      </Modal>
    </>
  );
}
