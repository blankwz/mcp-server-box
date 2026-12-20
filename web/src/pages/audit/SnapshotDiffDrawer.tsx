import { Button, Popconfirm, Tabs } from 'antd';
import { RollbackOutlined } from '@ant-design/icons';
import { SnapshotDiffResponse } from '../../api';
import { DiffViewer } from '../../components/DiffViewer';
import {
  CodeBlock,
  DetailDrawer,
  DetailSkeleton,
  EmptyState,
  KeyValueList,
  RelativeTime,
  StatusChip,
  StatusChipTone,
} from '../../components/ui';

const OP_TONE: Record<string, StatusChipTone> = {
  write: 'accent',
  patch: 'warning',
  delete: 'danger',
};

export interface SnapshotDiffDrawerProps {
  open: boolean;
  loading: boolean;
  data: SnapshotDiffResponse | null;
  onClose: () => void;
  onRollback?: (id: number) => void;
}

export function SnapshotDiffDrawer({
  open,
  loading,
  data,
  onClose,
  onRollback,
}: SnapshotDiffDrawerProps) {
  return (
    <DetailDrawer
      open={open}
      onClose={onClose}
      size="lg"
      title={data ? `变更对比 · ${data.summary.rel_path}` : '文件变更预览'}
      statusChip={
        data ? (
          <StatusChip tone={OP_TONE[data.summary.operation] || 'neutral'}>
            {data.summary.operation}
          </StatusChip>
        ) : undefined
      }
      headerExtra={
        data && onRollback && !data.summary.rolled_back ? (
          <Popconfirm
            title={`确认将 ${data.summary.rel_path} 回滚到操作前状态？`}
            okText="确认回滚"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => onRollback(data.summary.id)}
          >
            <Button size="small" danger icon={<RollbackOutlined />}>
              回滚此文件
            </Button>
          </Popconfirm>
        ) : undefined
      }
    >
      {loading ? (
        <DetailSkeleton />
      ) : data ? (
        <div className="mb-stack-16">
          <div className="mb-subtle-box">
            <KeyValueList
              columns={2}
              items={[
                { key: 'ws', label: '项目文件夹', value: data.summary.workspace },
                { key: 'tok', label: '操作连接', value: data.summary.token_name },
                {
                  key: 'batch',
                  label: '批次编号',
                  value: data.summary.batch_id,
                  mono: true,
                  copyText: data.summary.batch_id,
                },
                {
                  key: 'time',
                  label: '记录时间',
                  value: <RelativeTime value={data.summary.timestamp} />,
                },
              ]}
            />
          </div>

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
        </div>
      ) : (
        <EmptyState title="无法加载变更对比内容" />
      )}
    </DetailDrawer>
  );
}
