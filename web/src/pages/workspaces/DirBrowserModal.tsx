import { useEffect, useState } from 'react';
import { Button, Input, Modal, Space, Tooltip, message } from 'antd';
import {
  ArrowUpOutlined,
  BranchesOutlined,
  FileOutlined,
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
  mode?: 'dir' | 'file';
  onCancel: () => void;
  onConfirm: (selectedPath: string) => void;
}

export function DirBrowserModal({
  open,
  initialPath,
  mode = 'dir',
  onCancel,
  onConfirm,
}: DirBrowserModalProps) {
  const isFileMode = mode === 'file';
  const [loading, setLoading] = useState(false);
  const [data, setData] = useState<BrowseFsResponse | null>(null);
  const [pathInput, setPathInput] = useState('');
  const [selectedDir, setSelectedDir] = useState('');
  const [selectedFile, setSelectedFile] = useState('');

  const loadDir = async (targetPath?: string) => {
    setLoading(true);
    try {
      const params = new URLSearchParams();
      if (targetPath) params.set('path', targetPath);
      if (isFileMode) params.set('include_files', 'true');
      const qs = params.toString() ? `?${params.toString()}` : '';
      const res = await apiFetch<BrowseFsResponse>(`/api/admin/fs/browse${qs}`);
      setData(res);
      const cur = res.current_path === '__drives__' ? '' : res.current_path;
      setPathInput(cur);
      setSelectedDir(cur);
      setSelectedFile('');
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

  const activeSelection = isFileMode ? selectedFile : selectedDir;

  const handleConfirm = () => {
    if (!activeSelection || activeSelection === '__drives__') {
      message.warning(isFileMode ? '请先选择一个文件' : '请先选择一个有效目录');
      return;
    }
    onConfirm(activeSelection);
  };

  const entries = data?.entries || [];

  return (
    <Modal
      title={
        <span className="mb-row">
          <FolderOpenOutlined />
          <span>{isFileMode ? '选择本机文件' : '选择本机目录'}</span>
        </span>
      }
      open={open}
      onCancel={onCancel}
      width={620}
      footer={
        <div className="mb-row-between">
          <span className="mb-mono mb-text-xs mb-muted mb-truncate" title={activeSelection}>
            已选：{activeSelection || '未选择'}
          </span>
          <div className="mb-row">
            <Button onClick={onCancel}>取消</Button>
            <Button type="primary" disabled={!activeSelection} onClick={handleConfirm}>
              {isFileMode ? '选择此文件' : '选择此目录'}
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
              title={isFileMode ? '当前目录下没有文件或子文件夹' : '当前目录下没有子文件夹'}
              description={
                isFileMode
                  ? '请切换上级目录或直接输入路径跳转。'
                  : '可直接点击右下角「选择此目录」使用当前打开的目录。'
              }
            />
          ) : (
            entries.map((ent: BrowseFsEntry) => {
              const entryIsDir = ent.is_dir !== false;
              const isSelected = activeSelection === ent.path;
              return (
                <div
                  key={ent.path}
                  className={
                    isSelected
                      ? `${styles.dirRow} ${styles.dirRowSelected} mb-row-between`
                      : `${styles.dirRow} mb-row-between`
                  }
                  onClick={() => {
                    if (isFileMode) {
                      if (!entryIsDir) setSelectedFile(ent.path);
                    } else {
                      setSelectedDir(ent.path);
                    }
                  }}
                  onDoubleClick={() => {
                    if (entryIsDir) {
                      void loadDir(ent.path);
                    } else if (isFileMode) {
                      onConfirm(ent.path);
                    }
                  }}
                >
                  <div className="mb-row">
                    {entryIsDir ? (
                      <FolderOutlined className="mb-warning" />
                    ) : (
                      <FileOutlined className="mb-muted" />
                    )}
                    <span className={isSelected ? 'mb-text-sm mb-fw-600 mb-accent' : 'mb-text-sm'}>
                      {ent.name}
                    </span>
                    {ent.has_git && (
                      <StatusChip tone="accent" icon={<BranchesOutlined />}>
                        Git
                      </StatusChip>
                    )}
                  </div>
                  {entryIsDir && (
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
                  )}
                </div>
              );
            })
          )}
        </div>

        <span className="mb-text-xs mb-muted">
          {isFileMode
            ? '双击或点击「进入」打开子目录，单击选中文件，双击文件可直接确认。'
            : '单击选中，双击或点击「进入」打开子目录。'}
        </span>
      </div>
    </Modal>
  );
}
