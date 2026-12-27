import { Badge, Tag } from 'antd';

export type OpsTaskKind = 'prompt_analysis' | 'approved_script';
export type OpsScheduleKind = 'manual' | 'daily' | 'interval_minutes';

export interface OpsTaskConfig {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  kind: OpsTaskKind;
  scope: string;
  prompt: string;
  model: string;
  script_lang: string;
  generated_script: string;
  script_approved: boolean;
  approved_at?: string | null;
  schedule_kind: OpsScheduleKind;
  schedule_time: string;
  interval_minutes: number;
  notify_email: string;
  notify_webhook: boolean;
  last_run_at?: string | null;
  last_status: string;
}

export interface OpsSmtpView {
  enabled: boolean;
  host: string;
  port: number;
  username: string;
  password: string;
  has_password: boolean;
  from_email: string;
  default_to: string;
  use_starttls: boolean;
}

export interface OpsReportRow {
  category: string;
  target: string;
  severity: string;
  count: string;
  detail: string;
  recommendation: string;
}

export interface OpsReportRecord {
  id: number;
  created_at: string;
  task_id: string;
  task_name: string;
  task_kind: string;
  scope: string;
  trigger_source: string;
  status: string;
  risk_level: string;
  summary: string;
  rows: OpsReportRow[];
  raw_output: string;
  duration_ms: number;
  notified_email: boolean;
  notified_webhook: boolean;
}

export interface OpsOverviewResp {
  plugin_enabled: boolean;
  magpie_enabled: boolean;
  magpie_default_model: string;
  tasks: OpsTaskConfig[];
  smtp: OpsSmtpView;
  webhook_url: string;
  reports: OpsReportRecord[];
}

export interface TaskFormState {
  name: string;
  description: string;
  enabled: boolean;
  kind: OpsTaskKind;
  scope: string;
  prompt: string;
  model: string;
  script_lang: string;
  generated_script: string;
  schedule_kind: OpsScheduleKind;
  schedule_time: string;
  interval_minutes: number;
  notify_email: string;
  notify_webhook: boolean;
}

export const DEFAULT_TASK_FORM: TaskFormState = {
  name: '',
  description: '',
  enabled: true,
  kind: 'prompt_analysis',
  scope: '',
  prompt: '',
  model: '',
  script_lang: 'powershell',
  generated_script: '',
  schedule_kind: 'manual',
  schedule_time: '03:00',
  interval_minutes: 60,
  notify_email: '',
  notify_webhook: false,
};

export const PRESET_TEMPLATES: Array<{ key: string; label: string; preset: Partial<TaskFormState> }> = [
  {
    key: 'log_scan',
    label: '每日日志漏扫 / 异常流量分析',
    preset: {
      name: '每日日志异常流量与漏扫探测',
      description: '分析近期访问/安全日志，识别高频 404/403 扫描、暴力破解与异常 UA',
      kind: 'prompt_analysis',
      scope: '',
      schedule_kind: 'daily',
      schedule_time: '03:00',
      prompt:
        '请分析采集到的最近日志与系统状态，重点识别：1) 高频异常来源 IP 或路径扫描（如 /.env, /wp-admin, SQLi/XSS 探测）；2) 5xx 服务端错误突增；3) 登录爆破或鉴权失败。按严重程度输出结构化明细表格，并给出可直接执行的封禁或加固建议。',
      notify_webhook: true,
    },
  },
  {
    key: 'temp_clean',
    label: '每日临时文件清理脚本',
    preset: {
      name: '每日临时文件与旧日志清理',
      description: 'AI 生成确定性清理脚本，人工审批后每日定时安全清理过期临时文件',
      kind: 'approved_script',
      scope: '',
      script_lang: 'powershell',
      schedule_kind: 'daily',
      schedule_time: '03:30',
      prompt:
        '编写一个安全的清理脚本：检查当前目录或临时目录中超过 7 天的 .tmp / .log.old 文件，统计清理前后的文件数量和释放空间（MB），严禁删除源代码或配置文件，最后以 JSON 或简洁表格格式输出清理摘要。',
      notify_webhook: false,
    },
  },
  {
    key: 'host_health',
    label: '主机资源周期巡检',
    preset: {
      name: '主机 CPU / 内存 / 磁盘巡检',
      description: '每小时检查主机负载、内存水位与磁盘剩余空间，高风险自动告警',
      kind: 'prompt_analysis',
      scope: '',
      schedule_kind: 'interval_minutes',
      interval_minutes: 60,
      prompt:
        '请检查当前主机的 CPU 使用率、内存/Swap 占用、磁盘分区剩余空间以及异常高占用进程。若内存 > 85% 或磁盘剩余 < 15% 标记为 high/critical，并给出释放资源或扩容建议。',
      notify_webhook: true,
    },
  },
];

export function severityTag(sev: string) {
  const s = (sev || 'low').toLowerCase();
  if (s === 'critical') return <Tag color="magenta">严重</Tag>;
  if (s === 'high') return <Tag color="red">高危</Tag>;
  if (s === 'medium') return <Tag color="orange">中危</Tag>;
  return <Tag color="blue">低危</Tag>;
}

export function statusBadge(st: string) {
  const s = (st || 'never').toLowerCase();
  if (s === 'ok') return <Badge status="success" text="正常" />;
  if (s === 'warning') return <Badge status="warning" text="告警" />;
  if (s === 'error') return <Badge status="error" text="失败" />;
  return <Badge status="default" text="未执行" />;
}

export function scheduleLabel(task: OpsTaskConfig): string {
  if (task.schedule_kind === 'daily') {
    return `每日 ${task.schedule_time || '03:00'}`;
  }
  if (task.schedule_kind === 'interval_minutes') {
    return `每 ${task.interval_minutes || 60} 分钟`;
  }
  return '仅手动 / MCP';
}
