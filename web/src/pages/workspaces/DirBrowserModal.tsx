import { useEffect, useState } from 'react';
import { Button, Input, Modal, Space, Tooltip, message } from 'antd';
import {
  ArrowUpOutlined,
  BranchesOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  HomeOutlined,
} from '@ant-design/icons';
import { BrowseFsEntry, BrowseFsResponse, apiFetch } from '../../api';
import { EmptyState, ListSkeleton, StatusChip } from '../../components/ui';
import styles from './workspaces.module.css';

export interface DirBrowserModalProps {
  open: boolean;
  initialPath?: string;
  onCancel: () => void;
  onConfirm: (dirPath: string) => void;
}

export function DirBrowserModal({
  open,
  initialPath,
  onCancel,
  onConfirm,
}: DirBrowserModalProps) {
  const [loading, setLoading] = useState(false);
  const [data, setData] = useState<BrowseFsResponse | null>(null);
  const [pathInput, setPathInput] = useState('');
  const [selectedDir, setSelectedDir] = useState('');

  const loadDir = async (targetPath?: string) => {
    setLoading(true);
    try {
      const qs = targetPath ? `?path=${encodeURIComponent(targetPath)}` : '';
      const res = await apiFetch<BrowseFsResponse>(`/api/admin/fs/browse${qs}`);
      setData(res);
      const cur = res.current_path === '__drives__' ? '' : res.current_path;
      setPathInput(cur);
      setSelectedDir(cur);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取目录失败');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (open) {
      void loadDir(initialPath || undefined);
    }
  }, [open, initialPath]);

  const handleConfirm = () => {
    if (!selectedDir || selectedDir === '__drives__') {
      message.warning('请先选择一个有效目录');
      return;
    }
    onConfirm(selectedDir);
  };

  const entries = data?.entries || [];

  return (
    <Modal
      title={
        <span className="mb-row">
          <FolderOpenOutlined />
          <span>选择本机目录</span>
        </span>
      }
      open={open}
      onCancel={onCancel}
      width={620}
      footer={
        <div className="mb-row-between">
          <span className="mb-mono mb-text-xs mb-muted mb-truncate" title={selectedDir}>
            已选：{selectedDir || '未选择'}
          </span>
          <div className="mb-row">
            <Button onClick={onCancel}>取消</Button>
            <Button type="primary" disabled={!selectedDir} onClick={handleConfirm}>
              选择此目录
            </Button>
          </div>
        </div>
      }
    >
      <div className="mb-stack-12">
        <Space.Compact className={styles.fullWidth}>
          <Tooltip title="返回上级目录">
            <Button
              icon={<ArrowUpOutlined />}
              disabled={!data?.parent_path}
              onClick={() => data?.parent_path && void loadDir(data.parent_path)}
            />
          </Tooltip>
          <Tooltip title="回到默认目录">
            <Button icon={<HomeOutlined />} onClick={() => void loadDir(undefined)} />
          </Tooltip>
          <Input
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            onPressEnter={() => void loadDir(pathInput)}
            placeholder="输入绝对路径后按回车跳转"
          />
          <Button onClick={() => void loadDir(pathInput)}>跳转</Button>
        </Space.Compact>

        <div className={styles.dirList}>
          {loading ? (
            <ListSkeleton rows={4} />
          ) : entries.length === 0 ? (
            <EmptyState
              title="当前目录下没有子文件夹"
              description="可直接点击右下角「选择此目录」使用当前打开的目录。"
            />
          ) : (
            entries.map((ent: BrowseFsEntry) => {
              const isSelected = selectedDir === ent.path;
              return (
                <div
                  key={ent.path}
                  className={
                    isSelected
                      ? `${styles.dirRow} ${styles.dirRowSelected} mb-row-between`
                      : `${styles.dirRow} mb-row-between`
                  }
                  onClick={() => setSelectedDir(ent.path)}
                  onDoubleClick={() => void loadDir(ent.path)}
                >
                  <div className="mb-row">
                    <FolderOutlined className="mb-warning" />
                    <span className={isSelected ? 'mb-text-sm mb-fw-600 mb-accent' : 'mb-text-sm'}>
                      {ent.name}
                    </span>
                    {ent.has_git && (
                      <StatusChip tone="accent" icon={<BranchesOutlined />}>
                        Git
                      </StatusChip>
                    )}
                  </div>
                  <Button
                    size="small"
                    type="link"
                    onClick={(e) => {
                      e.stopPropagation();
                      void loadDir(ent.path);
                    }}
                  >
                    进入
                  </Button>
                </div>
              );
            })
          )}
        </div>

        <span className="mb-text-xs mb-muted">
          单击选中，双击或点击「进入」打开子目录。
        </span>
      </div>
    </Modal>
  );
}
