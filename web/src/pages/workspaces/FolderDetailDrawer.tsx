import React, { useEffect, useState } from 'react';
import { Button, Descriptions, Drawer, Popconfirm, Skeleton, Space, Tag, Typography, message } from 'antd';
import { RollbackOutlined } from '@ant-design/icons';
import {
  PolicyProfile,
  SnapshotDiffResponse,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import { EffectiveAccess, RelativeTime, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';

export interface FolderDetailDrawerProps {
  folder: WorkspaceItem | null;
  connections: TokenItem[];
  policies: PolicyProfile[];
  onClose: () => void;
  onUpdated: () => void;
}

export const FolderDetailDrawer: React.FC<FolderDetailDrawerProps> = ({
  folder,
  connections,
  policies,
  onClose,
  onUpdated,
}) => {
  const { navigate } = useNavigation();
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const loadSnaps = async (wsName: string) => {
    setLoading(true);
    try {
      const data = await apiFetch<SnapshotItem[]>(
        `/api/admin/snapshots?workspace=${encodeURIComponent(wsName)}&limit=10`
      );
      setSnapshots(data);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (folder) {
      loadSnaps(folder.name);
    }
  }, [folder?.name]);

  const activeConnsForFolder = folder
    ? connections.filter(
        (c) =>
          !c.revoked &&
          (!c.allowed_workspaces ||
            c.allowed_workspaces.length === 0 ||
            c.allowed_workspaces.includes(folder.name))
      )
    : [];

  const handleOpenDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      setDiffData(await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`));
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleUndo = async (snap: SnapshotItem) => {
    try {
      await apiFetch(`/api/admin/snapshots/${snap.id}/rollback`, { method: 'POST' });
      message.success(`已撤销对 ${snap.rel_path} 的改动`);
      if (folder) loadSnaps(folder.name);
      onUpdated();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <>
      <Drawer
        title={
          folder ? (
            <Space size={8}>
              <span>{folder.name}</span>
              <Tag color={folder.permission === 'RW' ? 'orange' : 'green'}>
                {folder.permission === 'RW' ? '可修改' : '只读'}
              </Tag>
            </Space>
          ) : (
            '文件夹详情'
          )
        }
        open={!!folder}
        onClose={onClose}
        width={640}
      >
        {folder && (
          <Space direction="vertical" size={24} style={{ width: '100%' }}>
            <Descriptions size="small" bordered column={1}>
              <Descriptions.Item label="本机路径">
                <Typography.Text code copyable className="font-mono text-12">
                  {folder.path}
                </Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="AI 代称">
                {folder.aliases && folder.aliases.length > 0 ? (
                  folder.aliases.join(' / ')
                ) : (
                  <span className="text-secondary">未设置</span>
                )}
              </Descriptions.Item>
              <Descriptions.Item label="项目说明">
                {folder.description || <span className="text-secondary">未填写</span>}
              </Descriptions.Item>
            </Descriptions>

            <div>
              <div className="text-14 fw-600 text-primary" style={{ marginBottom: 8 }}>
                谁能访问及实际权限
              </div>
              <div className="surface-subtle">
                <EffectiveAccess
                  mode="by-connection"
                  folders={[folder]}
                  connections={activeConnsForFolder}
                  policies={policies}
                  onUpdated={onUpdated}
                />
              </div>
            </div>

            <div>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  marginBottom: 8,
                }}
              >
                <span className="text-14 fw-600 text-primary">最近改动</span>
                <Button
                  type="link"
                  size="small"
                  onClick={() => {
                    onClose();
                    navigate('activity', { folder: folder.name });
                  }}
                >
                  查看全部活动 →
                </Button>
              </div>
              {loading ? (
                <Skeleton active paragraph={{ rows: 3 }} />
              ) : snapshots.length === 0 ? (
                <div className="surface-subtle text-12 text-secondary">
                  这个文件夹还没有被 AI 修改过。
                </div>
              ) : (
                <div className="surface-subtle">
                  {snapshots.slice(0, 6).map((snap) => (
                    <div
                      key={snap.id}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 8,
                        padding: '8px 0',
                        borderBottom: '1px solid var(--border-secondary)',
                        flexWrap: 'wrap',
                      }}
                    >
                      <Space size={8} wrap>
                        <RelativeTime value={snap.timestamp} />
                        <code className="font-mono text-12 text-primary">{snap.rel_path}</code>
                        {snap.rolled_back && <StatusDot status="idle" label="已撤销" muted />}
                      </Space>
                      <Space size={4}>
                        <Button size="small" type="link" onClick={() => handleOpenDiff(snap.id)}>
                          查看改动
                        </Button>
                        {!snap.rolled_back && (
                          <Popconfirm
                            title={`确认撤销对 ${snap.rel_path} 的改动？`}
                            description="撤销后将恢复该次修改前的内容，当前内容无法再通过界面还原。"
                            okText="确认撤销"
                            okButtonProps={{ danger: true }}
                            cancelText="取消"
                            onConfirm={() => handleUndo(snap)}
                          >
                            <Button size="small" icon={<RollbackOutlined />}>
                              撤销
                            </Button>
                          </Popconfirm>
                        )}
                      </Space>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </Space>
        )}
      </Drawer>

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
        onRollback={(id) => {
          const target = snapshots.find((s) => s.id === id);
          if (target) handleUndo(target);
        }}
      />
    </>
  );
};
