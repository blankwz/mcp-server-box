import React from 'react';
import { Alert, Button, Card, Descriptions, Drawer, Empty, Modal, Space, Table, Typography, message } from 'antd';
import {
  CheckCircleOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  StopOutlined,
} from '@ant-design/icons';
import type { ColumnsType } from 'antd/es/table';
import { CodeBlock } from '../../components/ui';
import styles from '../devPages.module.css';

const { Paragraph } = Typography;

export interface OpsReviewTaskView {
  id: string;
  name: string;
  scope: string;
  script_lang: string;
  generated_script: string;
  script_approved: boolean;
  approved_at?: string | null;
}

export interface OpsReportRowItem {
  category: string;
  target: string;
  severity: string;
  count: string;
  detail: string;
  recommendation: string;
}

export interface OpsReportDetailView {
  id: number;
  created_at: string;
  task_name: string;
  task_kind: string;
  trigger_source: string;
  status: string;
  risk_level: string;
  duration_ms: number;
  notified_email: boolean;
  notified_webhook: boolean;
  summary: string;
  rows?: OpsReportRowItem[];
  raw_output?: string;
}

export interface OpsScriptReviewModalProps {
  task: OpsReviewTaskView | null;
  generatingId: string | null;
  approvingId: string | null;
  onClose: () => void;
  onGenerateScript: () => void;
  onApproveScript: (approve: boolean) => void;
}

export function OpsScriptReviewModal({
  task,
  generatingId,
  approvingId,
  onClose,
  onGenerateScript,
  onApproveScript,
}: OpsScriptReviewModalProps) {
  return (
    <Modal
      title={
        <Space>
          <SafetyCertificateOutlined />
          <span>脚本审核与人工审批 — {task?.name}</span>
        </Space>
      }
      open={!!task}
      onCancel={onClose}
      width={760}
      footer={
        task ? (
          <div className="mb-row-between">
            <Button
              icon={<RobotOutlined />}
              loading={generatingId === task.id}
              onClick={onGenerateScript}
            >
              {task.generated_script ? 'AI 重新生成脚本' : 'AI 生成脚本'}
            </Button>
            <Space>
              <Button onClick={onClose}>关闭</Button>
              {task.script_approved ? (
                <Button
                  danger
                  icon={<StopOutlined />}
                  loading={approvingId === task.id}
                  onClick={() => onApproveScript(false)}
                >
                  撤销批准
                </Button>
              ) : (
                <Button
                  type="primary"
                  icon={<CheckCircleOutlined />}
                  disabled={!task.generated_script.trim()}
                  loading={approvingId === task.id}
                  onClick={() => onApproveScript(true)}
                >
                  确认无误，人工批准启用
                </Button>
              )}
            </Space>
          </div>
        ) : null
      }
    >
      {task && (
        <div className="mb-stack-12">
          <Alert
            type={task.script_approved ? 'success' : 'warning'}
            showIcon
            message={
              task.script_approved
                ? `该脚本已于 ${task.approved_at?.replace('T', ' ').slice(0, 19) || ''} 通过人工审批`
                : '安全拦截：脚本尚未通过人工审批，定时调度与 MCP 执行均会自动跳过'
            }
            description="请仔细逐行检查脚本中是否存在非预期的删除、网络外联或提权操作，确认安全后再点击「人工批准启用」。"
          />
          <div>
            <span className="mb-text-xs mb-muted">
              脚本语言：{task.script_lang} ｜ 作用范围：{task.scope || '全局主机'}
            </span>
            <CodeBlock
              code={task.generated_script || '（尚未生成脚本，请点击左下角「AI 生成脚本」）'}
              language={task.script_lang || 'text'}
            />
          </div>
        </div>
      )}
    </Modal>
  );
}

export interface OpsReportDetailDrawerProps {
  report: OpsReportDetailView | null;
  onClose: () => void;
  rowColumns: ColumnsType<OpsReportRowItem>;
  renderSeverityTag: (level: string) => React.ReactNode;
  renderStatusBadge: (status: string) => React.ReactNode;
}

export function OpsReportDetailDrawer({
  report,
  onClose,
  rowColumns,
  renderSeverityTag,
  renderStatusBadge,
}: OpsReportDetailDrawerProps) {
  return (
    <Drawer
      title={report ? `运维报告 #${report.id} — ${report.task_name}` : '运维报告'}
      open={!!report}
      onClose={onClose}
      extra={
        report ? (
          <Button
            size="small"
            onClick={() => {
              const lines = [
                `## 运维报告 #${report.id} — ${report.task_name}`,
                `- 时间: ${report.created_at.replace('T', ' ').slice(0, 19)}`,
                `- 状态: ${report.status} | 风险: ${report.risk_level} | 耗时: ${report.duration_ms} ms`,
                `- 摘要: ${report.summary || '无'}`,
              ];
              if (report.rows?.length) {
                lines.push('', '### 明细');
                for (const row of report.rows.slice(0, 30)) {
                  lines.push(`- [${row.severity}] ${row.category} / ${row.target}: ${row.detail}`);
                }
              }
              void navigator.clipboard?.writeText(lines.join('\n'));
              message.success('已复制 Markdown 运维报告摘要');
            }}
          >
            复制 Markdown 摘要
          </Button>
        ) : undefined
      }
      width={820}
    >
      {report && (
        <div className="mb-stack-16">
          <Descriptions size="small" bordered column={2}>
            <Descriptions.Item label="执行时间">
              {report.created_at.replace('T', ' ').slice(0, 19)}
            </Descriptions.Item>
            <Descriptions.Item label="风险 / 状态">
              <Space>
                {renderSeverityTag(report.risk_level)}
                {renderStatusBadge(report.status)}
              </Space>
            </Descriptions.Item>
            <Descriptions.Item label="模式 / 来源">
              {report.task_kind} / {report.trigger_source}
            </Descriptions.Item>
            <Descriptions.Item label="耗时 / 通知">
              {report.duration_ms} ms ｜ 邮件:{report.notified_email ? '已发' : '未发'} ｜ Webhook:
              {report.notified_webhook ? '已推' : '未推'}
            </Descriptions.Item>
          </Descriptions>

          <Card size="small" title="巡检摘要">
            <Paragraph className={styles.m0}>{report.summary}</Paragraph>
          </Card>

          <Card size="small" title={`结构化巡检明细 (${report.rows?.length || 0} 条)`}>
            <Table
              rowKey={(_, idx) => String(idx)}
              size="small"
              dataSource={report.rows || []}
              columns={rowColumns}
              pagination={false}
              locale={{ emptyText: <Empty description="无明细条目" /> }}
            />
          </Card>

          {report.raw_output && (
            <Card size="small" title="原始输出">
              <CodeBlock code={report.raw_output} language="text" />
            </Card>
          )}
        </div>
      )}
    </Drawer>
  );
}
