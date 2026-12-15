import React, { useEffect, useState } from 'react';
import { Button, Input, List, Modal, Skeleton, Space, Tag, Tooltip, Typography, message } from 'antd';
import {
  ArrowUpOutlined,
  BranchesOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  HomeOutlined,
} from '@ant-design/icons';
import { BrowseFsEntry, BrowseFsResponse, apiFetch } from '../../api';

export interface DirBrowserModalProps {
  open: boolean;
  initialPath?: string;
  onCancel: () => void;
  onConfirm: (dirPath: string) => void;
}

export const DirBrowserModal: React.FC<DirBrowserModalProps> = ({
  open,
  initialPath,
  onCancel,
  onConfirm,
}) => {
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
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (open) {
      loadDir(initialPath || undefined);
    }
  }, [open, initialPath]);

  const handleConfirm = () => {
    if (!selectedDir || selectedDir === '__drives__') {
      message.warning('请先选择一个有效目录');
      return;
    }
    onConfirm(selectedDir);
  };

  return (
    <Modal
      title={
        <Space>
          <FolderOpenOutlined />
          <span>选择服务器目录</span>
        </Space>
      }
      open={open}
      onCancel={onCancel}
      width={620}
      footer={
        <div
          style={{
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center',
            gap: 12,
          }}
        >
          <Typography.Text
            type="secondary"
            ellipsis={{ tooltip: selectedDir }}
            className="text-12 font-mono"
            style={{ maxWidth: 380, textAlign: 'left' }}
          >
            已选：{selectedDir || '未选择'}
          </Typography.Text>
          <Space>
            <Button onClick={onCancel}>取消</Button>
            <Button type="primary" disabled={!selectedDir} onClick={handleConfirm}>
              选择此目录
            </Button>
          </Space>
        </div>
      }
    >
      <Space direction="vertical" size={12} style={{ width: '100%' }}>
        <Space.Compact style={{ width: '100%' }}>
          <Tooltip title="返回上级目录">
            <Button
              icon={<ArrowUpOutlined />}
              disabled={!data?.parent_path}
              onClick={() => data?.parent_path && loadDir(data.parent_path)}
            />
          </Tooltip>
          <Tooltip title="回到默认目录">
            <Button icon={<HomeOutlined />} onClick={() => loadDir(undefined)} />
          </Tooltip>
          <Input
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            onPressEnter={() => loadDir(pathInput)}
            placeholder="输入绝对路径后按回车跳转"
          />
          <Button onClick={() => loadDir(pathInput)}>跳转</Button>
        </Space.Compact>

        <div
          style={{
            border: '1px solid var(--border-secondary)',
            borderRadius: 8,
            height: 320,
            overflowY: 'auto',
            padding: 4,
          }}
        >
          {loading ? (
            <div style={{ padding: 12 }}>
              <Skeleton active paragraph={{ rows: 5 }} />
            </div>
          ) : (
            <List
              size="small"
              dataSource={data?.entries || []}
              locale={{ emptyText: '此目录下没有子文件夹（可直接点击右下角选择当前目录）' }}
              renderItem={(ent: BrowseFsEntry) => {
                const isSelected = selectedDir === ent.path;
                return (
                  <List.Item
                    className="clickable-row"
                    onClick={() => setSelectedDir(ent.path)}
                    onDoubleClick={() => loadDir(ent.path)}
                    style={{
                      padding: '8px 12px',
                      borderRadius: 6,
                      background: isSelected ? 'var(--color-primary-bg)' : undefined,
                    }}
                    actions={[
                      <Button
                        key="enter"
                        size="small"
                        type="link"
                        onClick={(e) => {
                          e.stopPropagation();
                          loadDir(ent.path);
                        }}
                      >
                        进入
                      </Button>,
                    ]}
                  >
                    <Space size={8}>
                      <FolderOutlined className="text-warning text-16" />
                      <span className={isSelected ? 'fw-600 text-accent' : 'text-primary'}>
                        {ent.name}
                      </span>
                      {ent.has_git && (
                        <Tag color="purple" icon={<BranchesOutlined />} style={{ margin: 0 }}>
                          Git
                        </Tag>
                      )}
                    </Space>
                  </List.Item>
                );
              }}
            />
          )}
        </div>
        <div className="text-12 text-secondary">
          单击文件夹选中，双击或点击「进入」浏览子目录；也可直接选择当前打开的目录。
        </div>
      </Space>
    </Modal>
  );
};
