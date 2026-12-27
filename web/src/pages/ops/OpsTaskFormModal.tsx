import type { Dispatch, SetStateAction } from 'react';
import { Col, Input, InputNumber, Modal, Row, Select, Switch } from 'antd';
import { StatusChip } from '../../components/ui';
import styles from '../devPages.module.css';
import wbStyles from '../plugins/pluginWorkbench.module.css';
import type { OpsScheduleKind, OpsTaskKind, TaskFormState } from './opsTypes';

const { TextArea } = Input;

export interface OpsTaskFormModalProps {
  open: boolean;
  editingTaskId: string | null;
  taskForm: TaskFormState;
  setTaskForm: Dispatch<SetStateAction<TaskFormState>>;
  savingTask: boolean;
  defaultModel?: string;
  onCancel: () => void;
  onSave: () => void;
}

export function OpsTaskFormModal({
  open,
  editingTaskId,
  taskForm,
  setTaskForm,
  savingTask,
  defaultModel,
  onCancel,
  onSave,
}: OpsTaskFormModalProps) {
  return (
    <Modal
      title={editingTaskId ? '编辑运维任务' : '新建运维任务'}
      open={open}
      onCancel={onCancel}
      onOk={onSave}
      confirmLoading={savingTask}
      okText="保存"
      cancelText="取消"
      width={680}
    >
      <div className="mb-stack-12">
        <div className={wbStyles.previewPillBox}>
          <div className="mb-row-wrap">
            <StatusChip tone={taskForm.enabled ? 'success' : 'neutral'}>
              {taskForm.enabled ? '将启用' : '暂不启用'}
            </StatusChip>
            <StatusChip tone="accent">
              {taskForm.schedule_kind === 'manual'
                ? '仅手动或 MCP 触发'
                : taskForm.schedule_kind === 'daily'
                  ? `每天 ${taskForm.schedule_time || '03:00'} 自动执行`
                  : `每隔 ${taskForm.interval_minutes || 60} 分钟自动执行`}
            </StatusChip>
          </div>
          <span className="mb-text-xs mb-muted">
            {taskForm.kind === 'approved_script' ? '审批脚本模式' : 'AI 提示词分析模式'}
          </span>
        </div>
        <Row gutter={12}>
          <Col span={16}>
            <span className="mb-text-xs mb-muted">任务名称 *</span>
            <Input
              placeholder="例如：每日日志异常流量探测"
              value={taskForm.name}
              onChange={(e) => setTaskForm((f) => ({ ...f, name: e.target.value }))}
            />
          </Col>
          <Col span={8}>
            <span className="mb-text-xs mb-muted">启用状态</span>
            <div className={styles.mt4}>
              <Switch
                checked={taskForm.enabled}
                onChange={(checked) => setTaskForm((f) => ({ ...f, enabled: checked }))}
                checkedChildren="启用"
                unCheckedChildren="禁用"
              />
            </div>
          </Col>
        </Row>

        <div>
          <span className="mb-text-xs mb-muted">任务描述</span>
          <Input
            placeholder="简短说明该运维任务的用途"
            value={taskForm.description}
            onChange={(e) => setTaskForm((f) => ({ ...f, description: e.target.value }))}
          />
        </div>

        <Row gutter={12}>
          <Col span={12}>
            <span className="mb-text-xs mb-muted">执行模式</span>
            <Select
              className={styles.fullWidth}
              value={taskForm.kind}
              onChange={(v: OpsTaskKind) => setTaskForm((f) => ({ ...f, kind: v }))}
              options={[
                { value: 'prompt_analysis', label: 'AI 提示词分析（自动采集+大模型分析）' },
                { value: 'approved_script', label: 'AI 审批脚本（生成脚本→人工批准→定时执行）' },
              ]}
            />
          </Col>
          <Col span={12}>
            <span className="mb-text-xs mb-muted">
              作用范围（留空=全局主机，或工作区名 / 工作区:相对路径）
            </span>
            <Input
              placeholder="如 default 或 myproj:logs"
              value={taskForm.scope}
              onChange={(e) => setTaskForm((f) => ({ ...f, scope: e.target.value }))}
            />
          </Col>
        </Row>

        <Row gutter={12}>
          <Col span={8}>
            <span className="mb-text-xs mb-muted">定时调度</span>
            <Select
              className={styles.fullWidth}
              value={taskForm.schedule_kind}
              onChange={(v: OpsScheduleKind) => setTaskForm((f) => ({ ...f, schedule_kind: v }))}
              options={[
                { value: 'manual', label: '仅手动 / MCP 触发' },
                { value: 'daily', label: '每日定时' },
                { value: 'interval_minutes', label: '固定间隔（分钟）' },
              ]}
            />
          </Col>
          {taskForm.schedule_kind === 'daily' && (
            <Col span={8}>
              <span className="mb-text-xs mb-muted">每日执行时间 (HH:MM)</span>
              <Input
                placeholder="03:00"
                value={taskForm.schedule_time}
                onChange={(e) => setTaskForm((f) => ({ ...f, schedule_time: e.target.value }))}
              />
            </Col>
          )}
          {taskForm.schedule_kind === 'interval_minutes' && (
            <Col span={8}>
              <span className="mb-text-xs mb-muted">间隔分钟数 (5 ~ 10080)</span>
              <InputNumber
                className={styles.fullWidth}
                min={5}
                max={10080}
                value={taskForm.interval_minutes}
                onChange={(v) =>
                  setTaskForm((f) => ({ ...f, interval_minutes: Number(v) || 60 }))
                }
              />
            </Col>
          )}
          <Col span={8}>
            <span className="mb-text-xs mb-muted">指定模型（留空用 Magpie 默认）</span>
            <Input
              placeholder={defaultModel || '默认模型'}
              value={taskForm.model}
              onChange={(e) => setTaskForm((f) => ({ ...f, model: e.target.value }))}
            />
          </Col>
        </Row>

        <div>
          <span className="mb-text-xs mb-muted">运维提示词 / 需求描述（Ctrl/Cmd+Enter 快捷保存）</span>
          <TextArea
            rows={4}
            placeholder="描述你需要分析的异常指标、或希望 AI 生成的确定性运维脚本需求..."
            value={taskForm.prompt}
            onChange={(e) => setTaskForm((f) => ({ ...f, prompt: e.target.value }))}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                e.preventDefault();
                onSave();
              }
            }}
          />
        </div>

        {taskForm.kind === 'approved_script' && (
          <>
            <Row gutter={12}>
              <Col span={10}>
                <span className="mb-text-xs mb-muted">脚本语言</span>
                <Select
                  className={styles.fullWidth}
                  value={taskForm.script_lang}
                  onChange={(v) => setTaskForm((f) => ({ ...f, script_lang: v }))}
                  options={[
                    { value: 'powershell', label: 'PowerShell (.ps1)' },
                    { value: 'bash', label: 'Bash (.sh)' },
                    { value: 'python', label: 'Python (.py)' },
                  ]}
                />
              </Col>
            </Row>
            <div>
              <span className="mb-text-xs mb-muted">
                脚本内容（可先留空保存后点击「脚本/审批」由 AI 生成；任何修改都将重置人工审批状态）
              </span>
              <TextArea
                rows={5}
                className={styles.monoTextarea}
                placeholder="待 AI 生成或手动粘贴脚本..."
                value={taskForm.generated_script}
                onChange={(e) =>
                  setTaskForm((f) => ({ ...f, generated_script: e.target.value }))
                }
              />
            </div>
          </>
        )}

        <Row gutter={12}>
          <Col span={16}>
            <span className="mb-text-xs mb-muted">
              报告接收邮箱（留空则使用 SMTP 默认收件人）
            </span>
            <Input
              placeholder="ops@example.com"
              value={taskForm.notify_email}
              onChange={(e) => setTaskForm((f) => ({ ...f, notify_email: e.target.value }))}
            />
          </Col>
          <Col span={8}>
            <span className="mb-text-xs mb-muted">同步推送 Webhook</span>
            <div className={styles.mt4}>
              <Switch
                checked={taskForm.notify_webhook}
                onChange={(checked) => setTaskForm((f) => ({ ...f, notify_webhook: checked }))}
              />
            </div>
          </Col>
        </Row>
      </div>
    </Modal>
  );
}
