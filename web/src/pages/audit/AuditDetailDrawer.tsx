import React from 'react';
import { Descriptions, Drawer, Space } from 'antd';
import { AuditRecord } from '../../api';
import { ToolNameBadge } from '../../components/ToolNameBadge';
import { CodeBlock, RelativeTime, StatusDot } from '../../components/ui';

export interface AuditDetailDrawerProps {
  record: AuditRecord | null;
  onClose: () => void;
}

function formatJsonPretty(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

export const AuditDetailDrawer: React.FC<AuditDetailDrawerProps> = ({ record, onClose }) => {
  return (
    <Drawer
      title={record ? `活动详情 #${record.id}` : '活动详情'}
      open={!!record}
      onClose={onClose}
      width={640}
    >
      {record && (
        <Space direction="vertical" size={16} style={{ width: '100%' }}>
          <Descriptions size="small" bordered column={2}>
            <Descriptions.Item label="调用时间" span={2}>
              <Space size={8}>
                <RelativeTime value={record.timestamp} className="text-13 text-primary" />
                <span className="font-mono text-12 text-secondary">{record.timestamp}</span>
              </Space>
            </Descriptions.Item>
            <Descriptions.Item label="调用凭证">{record.token_name}</Descriptions.Item>
            <Descriptions.Item label="客户端 IP">
              <span className="font-mono text-12">{record.client_ip}</span>
            </Descriptions.Item>
            <Descriptions.Item label="访问域名">
              {record.request_host ? (
                <span className="font-mono text-12">{record.request_host}</span>
              ) : (
                <span className="text-secondary">-</span>
              )}
            </Descriptions.Item>
            <Descriptions.Item label="转发链路">
              {record.forward_via ? (
                <span className="font-mono text-12">{record.forward_via}</span>
              ) : (
                <span className="text-secondary">-</span>
              )}
            </Descriptions.Item>
            <Descriptions.Item label="工作空间">
              {record.workspace || <span className="text-secondary">全局 / 系统</span>}
            </Descriptions.Item>
            <Descriptions.Item label="执行耗时">
              <span className="font-mono">{record.duration_ms} ms</span>
            </Descriptions.Item>
            <Descriptions.Item label="工具名称" span={2}>
              <ToolNameBadge name={record.tool_name} />
            </Descriptions.Item>
            <Descriptions.Item label="执行状态" span={2}>
              <StatusDot
                status={
                  record.status === 'ok'
                    ? 'ok'
                    : record.status === 'blocked'
                      ? 'error'
                      : 'warn'
                }
                label={record.status}
              />
            </Descriptions.Item>
          </Descriptions>

          {record.error_message && (
            <div className="surface-error">
              <div className="text-12 fw-600 text-error" style={{ marginBottom: 4 }}>
                拦截 / 错误详情
              </div>
              <div className="text-13 text-primary">{record.error_message}</div>
            </div>
          )}

          <div>
            <div className="text-13 fw-600 text-primary" style={{ marginBottom: 8 }}>
              调用参数
            </div>
            <CodeBlock
              code={formatJsonPretty(record.args_summary)}
              language="json"
              title="args.json"
              maxHeight={420}
            />
          </div>
        </Space>
      )}
    </Drawer>
  );
};
