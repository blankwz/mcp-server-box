import { AuditRecord } from '../../api';
import { ToolNameBadge } from '../../components/ToolNameBadge';
import {
  Banner,
  CodeBlock,
  DetailDrawer,
  KeyValueList,
  RelativeTime,
  Section,
  StatusChip,
} from '../../components/ui';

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

export function AuditDetailDrawer({ record, onClose }: AuditDetailDrawerProps) {
  const statusTone =
    record?.status === 'ok'
      ? 'success'
      : record?.status === 'blocked'
        ? 'danger'
        : 'warning';

  return (
    <DetailDrawer
      open={!!record}
      onClose={onClose}
      size="md"
      title={record ? `活动详情 #${record.id}` : '活动详情'}
      statusChip={
        record ? (
          <StatusChip tone={statusTone} dot>
            {record.status}
          </StatusChip>
        ) : undefined
      }
    >
      {record && (
        <div className="mb-stack-20">
          {record.error_message && (
            <Banner tone="danger">
              <strong>拦截 / 错误详情：</strong> {record.error_message}
            </Banner>
          )}

          <Section title="调用元信息">
            <div className="mb-subtle-box">
              <KeyValueList
                columns={2}
                items={[
                  {
                    key: 'time',
                    label: '调用时间',
                    value: (
                      <span className="mb-row-wrap">
                        <RelativeTime value={record.timestamp} />
                        <span className="mb-mono mb-text-xs mb-muted">{record.timestamp}</span>
                      </span>
                    ),
                  },
                  {
                    key: 'duration',
                    label: '执行耗时',
                    value: `${record.duration_ms} ms`,
                    mono: true,
                  },
                  {
                    key: 'token',
                    label: '调用连接',
                    value: record.token_name,
                  },
                  {
                    key: 'ip',
                    label: '客户端 IP',
                    value: record.client_ip,
                    mono: true,
                    copyText: record.client_ip,
                  },
                  {
                    key: 'ws',
                    label: '项目文件夹',
                    value: record.workspace || '全局 / 系统',
                  },
                  {
                    key: 'host',
                    label: '访问域名',
                    value: record.request_host || '—',
                    mono: Boolean(record.request_host),
                  },
                  {
                    key: 'tool',
                    label: '调用工具',
                    value: <ToolNameBadge name={record.tool_name} />,
                  },
                  {
                    key: 'via',
                    label: '转发链路',
                    value: record.forward_via || '直连',
                    mono: Boolean(record.forward_via),
                  },
                ]}
              />
            </div>
          </Section>

          <Section title="调用参数">
            <CodeBlock
              code={formatJsonPretty(record.args_summary)}
              language="json"
              title="args.json"
              maxHeight={420}
            />
          </Section>
        </div>
      )}
    </DetailDrawer>
  );
}
