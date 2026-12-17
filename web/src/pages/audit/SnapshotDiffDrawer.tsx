import React from 'react';
import { Button, Descriptions, Drawer, Popconfirm, Skeleton, Space, Tabs, Tag } from 'antd';
import { RollbackOutlined } from '@ant-design/icons';
import { SnapshotDiffResponse } from '../../api';
import { DiffViewer } from '../../components/DiffViewer';
import { CodeBlock, EmptyState, RelativeTime } from '../../components/ui';

const OP_COLOR: Record<string, string> = {
  write: 'geekblue',
  patch: 'orange',
  delete: 'red',
};

export interface SnapshotDiffDrawerProps {
  open: boolean;
  loading: boolean;
  data: SnapshotDiffResponse | null;
  onClose: () => void;
  onRollback?: (id: number) => void;
}

export const SnapshotDiffDrawer: React.FC<SnapshotDiffDrawerProps> = ({
  open,
  loading,
  data,
  onClose,
  onRollback,
}) => {
  return (
    <Drawer
      title={data ? `变更对比 · ${data.summary.rel_path}` : '文件变更 Diff 预览'}
      open={open}
      onClose={onClose}
      width={720}
      extra={
        data && onRollback && (
          <Popconfirm
            title={`确认将 ${data.summary.rel_path} 回滚到操作前状态？`}
            onConfirm={() => onRollback(data.summary.id)}
          >
            <Button type="primary" danger icon={<RollbackOutlined />}>
              回滚此文件
            </Button>
          </Popconfirm>
        )
      }
    >
      {loading ? (
        <Skeleton active paragraph={{ rows: 8 }} />
      ) : data ? (
        <Space direction="vertical" size={16} style={{ width: '100%' }}>
          <Descriptions size="small" bordered column={2}>
            <Descriptions.Item label="工作空间">{data.summary.workspace}</Descriptions.Item>
            <Descriptions.Item label="操作类型">
              <Tag color={OP_COLOR[data.summary.operation]}>{data.summary.operation}</Tag>
            </Descriptions.Item>
            <Descriptions.Item label="操作者">{data.summary.token_name}</Descriptions.Item>
            <Descriptions.Item label="批次 ID">
              <code className="font-mono text-12">{data.summary.batch_id}</code>
            </Descriptions.Item>
            <Descriptions.Item label="记录时间" span={2}>
              <RelativeTime value={data.summary.timestamp} className="text-13 text-primary" />
            </Descriptions.Item>
          </Descriptions>

          <Tabs
            size="small"
            items={[
              {
                key: 'diff',
                label: '行级变更对比（操作前 → 当前磁盘）',
                children: <DiffViewer data={data} />,
              },
              {
                key: 'orig',
                label: '操作前原内容',
                children: (
                  <CodeBlock
                    code={
                      data.summary.existed
                        ? data.original_text
                        : '（操作前该文件不存在，回滚将删除此新建文件）'
                    }
                    title={data.summary.rel_path}
                    maxHeight={460}
                  />
                ),
              },
            ]}
          />
        </Space>
      ) : (
        <EmptyState title="无法加载 Diff 内容" />
      )}
    </Drawer>
  );
};
