import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Col,
  Descriptions,
  Drawer,
  Empty,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Row,
  Select,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BellOutlined,
  CheckCircleOutlined,
  ClockCircleOutlined,
  CodeOutlined,
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FileTextOutlined,
  MailOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SaveOutlined,
  SendOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { ColumnsType } from 'antd/es/table';
import { apiFetch } from '../api';
import {
  CodeBlock,
  EmptyState,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../components/ui';
import styles from './devPages.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';

const { Text, Paragraph } = Typography;
const { TextArea } = Input;

type OpsTaskKind = 'prompt_analysis' | 'approved_script';
type OpsScheduleKind = 'manual' | 'daily' | 'interval_minutes';

interface OpsTaskConfig {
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

interface OpsSmtpView {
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

interface OpsReportRow {
  category: string;
  target: string;
  severity: string;
  count: string;
  detail: string;
  recommendation: string;
}

interface OpsReportRecord {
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

interface OpsOverviewResp {
  plugin_enabled: boolean;
  magpie_enabled: boolean;
  magpie_default_model: string;
  tasks: OpsTaskConfig[];
  smtp: OpsSmtpView;
  webhook_url: string;
  reports: OpsReportRecord[];
}

interface TaskFormState {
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

const DEFAULT_TASK_FORM: TaskFormState = {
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

const PRESET_TEMPLATES: Array<{ key: string; label: string; preset: Partial<TaskFormState> }> = [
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

function severityTag(sev: string) {
  const s = (sev || 'low').toLowerCase();
  if (s === 'critical') return <Tag color="magenta">严重</Tag>;
  if (s === 'high') return <Tag color="red">高危</Tag>;
  if (s === 'medium') return <Tag color="orange">中危</Tag>;
  return <Tag color="blue">低危</Tag>;
}

function statusBadge(st: string) {
  const s = (st || 'never').toLowerCase();
  if (s === 'ok') return <Badge status="success" text="正常" />;
  if (s === 'warning') return <Badge status="warning" text="告警" />;
  if (s === 'error') return <Badge status="error" text="失败" />;
  return <Badge status="default" text="未执行" />;
}

function scheduleLabel(task: OpsTaskConfig): string {
  if (task.schedule_kind === 'daily') {
    return `每日 ${task.schedule_time || '03:00'}`;
  }
  if (task.schedule_kind === 'interval_minutes') {
    return `每 ${task.interval_minutes || 60} 分钟`;
  }
  return '仅手动 / MCP';
}

export function OpsToolboxPage() {
  const [loading, setLoading] = useState(false);
  const [overview, setOverview] = useState<OpsOverviewResp | null>(null);
  const [activeTab, setActiveTab] = useState<string>('tasks');

  // Task create/edit modal
  const [taskModalOpen, setTaskModalOpen] = useState(false);
  const [editingTaskId, setEditingTaskId] = useState<string | null>(null);
  const [taskForm, setTaskForm] = useState<TaskFormState>(DEFAULT_TASK_FORM);
  const [savingTask, setSavingTask] = useState(false);

  // Script review / approval modal
  const [reviewTask, setReviewTask] = useState<OpsTaskConfig | null>(null);
  const [generatingId, setGeneratingId] = useState<string | null>(null);
  const [approvingId, setApprovingId] = useState<string | null>(null);

  // Run state
  const [runningId, setRunningId] = useState<string | null>(null);

  // Reports filter & detail drawer
  const [taskSearch, setTaskSearch] = useState('');
  const [taskFilterChip, setTaskFilterChip] = useState<'all' | 'enabled' | 'prompt' | 'script' | 'pending_approval'>('all');
  const [reportTaskFilter, setReportTaskFilter] = useState<string>('all');
  const [reportSearch, setReportSearch] = useState('');
  const [reportRiskChip, setReportRiskChip] = useState<'all' | 'high' | 'medium' | 'ok' | 'error'>('all');
  const [detailReport, setDetailReport] = useState<OpsReportRecord | null>(null);
  const [notifyDirty, setNotifyDirty] = useState(false);

  // Notification settings state
  const [smtpForm, setSmtpForm] = useState<OpsSmtpView>({
    enabled: false,
    host: '',
    port: 587,
    username: '',
    password: '',
    has_password: false,
    from_email: '',
    default_to: '',
    use_starttls: true,
  });
  const [webhookUrl, setWebhookUrl] = useState('');
  const [savingNotify, setSavingNotify] = useState(false);
  const [testingChannel, setTestingChannel] = useState<'email' | 'webhook' | null>(null);

  const loadOverview = useCallback(async () => {
    setLoading(true);
    try {
      const data = await apiFetch<OpsOverviewResp>('/api/admin/ops/overview');
      setOverview(data);
      setSmtpForm(data.smtp);
      setWebhookUrl(data.webhook_url || '');
      setNotifyDirty(false);
      // Keep review modal synced if open
      setReviewTask((prev) => (prev ? data.tasks.find((t) => t.id === prev.id) || null : null));
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`加载运维工具箱失败: ${msg}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  const openCreateModal = (preset?: Partial<TaskFormState>) => {
    setEditingTaskId(null);
    setTaskForm({ ...DEFAULT_TASK_FORM, ...preset });
    setTaskModalOpen(true);
  };

  const openEditModal = (task: OpsTaskConfig) => {
    setEditingTaskId(task.id);
    setTaskForm({
      name: task.name,
      description: task.description,
      enabled: task.enabled,
      kind: task.kind,
      scope: task.scope,
      prompt: task.prompt,
      model: task.model,
      script_lang: task.script_lang || 'powershell',
      generated_script: task.generated_script || '',
      schedule_kind: task.schedule_kind,
      schedule_time: task.schedule_time || '03:00',
      interval_minutes: task.interval_minutes || 60,
      notify_email: task.notify_email || '',
      notify_webhook: task.notify_webhook,
    });
    setTaskModalOpen(true);
  };

  const handleSaveTask = async () => {
    if (!taskForm.name.trim()) {
      message.warning('请填写任务名称');
      return;
    }
    setSavingTask(true);
    try {
      if (editingTaskId) {
        await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(editingTaskId)}`, {
          method: 'PUT',
          body: JSON.stringify(taskForm),
        });
        message.success('任务已更新');
      } else {
        await apiFetch('/api/admin/ops/tasks', {
          method: 'POST',
          body: JSON.stringify(taskForm),
        });
        message.success('任务已创建');
      }
      setTaskModalOpen(false);
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`保存失败: ${msg}`);
    } finally {
      setSavingTask(false);
    }
  };

  const handleDeleteTask = async (id: string) => {
    try {
      await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已删除任务');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`删除失败: ${msg}`);
    }
  };

  const handleGenerateScript = async (task: OpsTaskConfig) => {
    setGeneratingId(task.id);
    try {
      const res = await apiFetch<{ ok: boolean; model: string; task: OpsTaskConfig }>(
        `/api/admin/ops/tasks/${encodeURIComponent(task.id)}/generate-script`,
        { method: 'POST', body: JSON.stringify({}) }
      );
      message.success(`脚本已生成（模型: ${res.model}），请人工审核后点击批准启用`);
      await loadOverview();
      setReviewTask(res.task);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`AI 生成脚本失败: ${msg}`);
    } finally {
      setGeneratingId(null);
    }
  };

  const handleApproveScript = async (task: OpsTaskConfig, approved: boolean) => {
    setApprovingId(task.id);
    try {
      await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(task.id)}/approve`, {
        method: 'POST',
        body: JSON.stringify({ approved }),
      });
      message.success(approved ? '脚本已人工批准启用，现可执行与定时调度' : '已撤销脚本批准');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`操作失败: ${msg}`);
    } finally {
      setApprovingId(null);
    }
  };

  const handleRunTask = async (task: OpsTaskConfig) => {
    setRunningId(task.id);
    try {
      const res = await apiFetch<{ ok: boolean; report: OpsReportRecord }>(
        `/api/admin/ops/tasks/${encodeURIComponent(task.id)}/run`,
        { method: 'POST', body: JSON.stringify({}) }
      );
      message.success(`任务「${task.name}」执行完成（状态: ${res.report.status}）`);
      await loadOverview();
      setDetailReport(res.report);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`执行失败: ${msg}`);
    } finally {
      setRunningId(null);
    }
  };

  const handleDeleteReport = async (id: number) => {
    try {
      await apiFetch(`/api/admin/ops/reports/${id}`, { method: 'DELETE' });
      message.success('已删除报告');
      if (detailReport?.id === id) setDetailReport(null);
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`删除失败: ${msg}`);
    }
  };

  const handleSaveNotify = async () => {
    setSavingNotify(true);
    try {
      await apiFetch('/api/admin/ops/notify', {
        method: 'PUT',
        body: JSON.stringify({
          smtp: {
            enabled: smtpForm.enabled,
            host: smtpForm.host,
            port: smtpForm.port,
            username: smtpForm.username,
            password: smtpForm.password,
            from_email: smtpForm.from_email,
            default_to: smtpForm.default_to,
            use_starttls: smtpForm.use_starttls,
          },
          webhook_url: webhookUrl,
        }),
      });
      message.success('通知与邮件配置已保存');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`保存失败: ${msg}`);
    } finally {
      setSavingNotify(false);
    }
  };

  const handleTestNotify = async (channel: 'email' | 'webhook') => {
    setTestingChannel(channel);
    try {
      await apiFetch('/api/admin/ops/notify/test', {
        method: 'POST',
        body: JSON.stringify({
          channel,
          to_email: channel === 'email' ? smtpForm.default_to : undefined,
        }),
      });
      message.success(channel === 'email' ? '测试邮件已发送，请查收收件箱' : '测试 Webhook 已推送');
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`测试发送失败: ${msg}`);
    } finally {
      setTestingChannel(null);
    }
  };

  const tasks = overview?.tasks || [];
  const reports = overview?.reports || [];

  const filteredReports = useMemo(() => {
    if (reportTaskFilter === 'all') return reports;
    return reports.filter((r) => r.task_id === reportTaskFilter);
  }, [reports, reportTaskFilter]);

  const taskColumns: ColumnsType<OpsTaskConfig> = [
    {
      title: '任务名称',
      dataIndex: 'name',
      key: 'name',
      render: (_, t) => (
        <div>
          <Space size={6}>
            <Text strong>{t.name}</Text>
            {!t.enabled && <Tag>已禁用</Tag>}
          </Space>
          {t.description && (
            <div className="mb-text-xs mb-muted">{t.description}</div>
          )}
        </div>
      ),
    },
    {
      title: '执行模式',
      key: 'kind',
      width: 190,
      render: (_, t) => (
        <Space direction="vertical" size={2}>
          {t.kind === 'prompt_analysis' ? (
            <Tag icon={<RobotOutlined />} color="purple">
              AI 提示词分析
            </Tag>
          ) : (
            <Tag icon={<CodeOutlined />} color="geekblue">
              AI 审批脚本 ({t.script_lang || 'powershell'})
            </Tag>
          )}
          {t.kind === 'approved_script' &&
            (t.script_approved ? (
              <Tag icon={<CheckCircleOutlined />} color="success">
                已人工批准
              </Tag>
            ) : (
              <Tag icon={<SafetyCertificateOutlined />} color="warning">
                待人工审批
              </Tag>
            ))}
        </Space>
      ),
    },
    {
      title: '作用范围',
      dataIndex: 'scope',
      key: 'scope',
      width: 150,
      render: (scope: string) =>
        scope ? <Tag>{scope}</Tag> : <Text type="secondary">全局主机</Text>,
    },
    {
      title: '定时调度',
      key: 'schedule',
      width: 130,
      render: (_, t) => (
        <Space size={4}>
          <ClockCircleOutlined className="mb-tertiary" />
          <span className="mb-text-xs">{scheduleLabel(t)}</span>
        </Space>
      ),
    },
    {
      title: '最近执行',
      key: 'last',
      width: 150,
      render: (_, t) => (
        <div>
          {statusBadge(t.last_status)}
          {t.last_run_at && (
            <div className="mb-text-xs mb-tertiary">
              {t.last_run_at.replace('T', ' ').slice(0, 19)}
            </div>
          )}
        </div>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 290,
      render: (_, t) => (
        <Space size={4} wrap>
          <Tooltip
            title={
              t.kind === 'approved_script' && !t.script_approved
                ? '脚本任务需先审核并批准才能执行'
                : '立即执行一次并生成报告'
            }
          >
            <Button
              size="small"
              icon={<PlayCircleOutlined />}
              loading={runningId === t.id}
              disabled={t.kind === 'approved_script' && !t.script_approved}
              onClick={() => handleRunTask(t)}
            >
              执行
            </Button>
          </Tooltip>
          {t.kind === 'approved_script' && (
            <Button
              size="small"
              icon={<SafetyCertificateOutlined />}
              onClick={() => setReviewTask(t)}
            >
              脚本/审批
            </Button>
          )}
          <Button size="small" icon={<EditOutlined />} onClick={() => openEditModal(t)} />
          <Popconfirm
            title={`确认删除运维任务「${t.name}」？`}
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteTask(t.id)}
          >
            <Button size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const reportColumns: ColumnsType<OpsReportRecord> = [
    {
      title: '时间',
      dataIndex: 'created_at',
      key: 'created_at',
      width: 165,
      render: (v: string) => <span className="mb-text-xs mb-tabular">{(v || '').replace('T', ' ').slice(0, 19)}</span>,
    },
    {
      title: '任务',
      key: 'task',
      width: 180,
      render: (_, r) => (
        <div>
          <Text strong>{r.task_name}</Text>
          <div className="mb-text-xs mb-tertiary">
            {r.scope || '全局'} · {r.trigger_source}
          </div>
        </div>
      ),
    },
    {
      title: '风险 / 状态',
      key: 'risk',
      width: 135,
      render: (_, r) => (
        <Space size={4}>
          {severityTag(r.risk_level)}
          {statusBadge(r.status)}
        </Space>
      ),
    },
    {
      title: '巡检摘要',
      dataIndex: 'summary',
      key: 'summary',
      ellipsis: true,
    },
    {
      title: '明细 / 通知',
      key: 'meta',
      width: 130,
      render: (_, r) => (
        <Space size={4}>
          <Tag>{r.rows?.length || 0} 条</Tag>
          {r.notified_email && (
            <Tooltip title="已发邮件">
              <MailOutlined className="mb-success" />
            </Tooltip>
          )}
          {r.notified_webhook && (
            <Tooltip title="已推 Webhook">
              <BellOutlined className="mb-accent" />
            </Tooltip>
          )}
        </Space>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 130,
      render: (_, r) => (
        <Space size={4}>
          <Button size="small" icon={<EyeOutlined />} onClick={() => setDetailReport(r)}>
            详情
          </Button>
          <Popconfirm
            title="确认删除这条运维报告？"
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteReport(r.id)}
          >
            <Button size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const rowColumns: ColumnsType<OpsReportRow> = [
    { title: '类别', dataIndex: 'category', key: 'category', width: 120 },
    { title: '目标', dataIndex: 'target', key: 'target', width: 160 },
    {
      title: '级别',
      dataIndex: 'severity',
      key: 'severity',
      width: 85,
      render: (s: string) => severityTag(s),
    },
    { title: '数量', dataIndex: 'count', key: 'count', width: 80 },
    { title: '详情', dataIndex: 'detail', key: 'detail' },
    { title: '处置建议', dataIndex: 'recommendation', key: 'recommendation' },
  ];

  const filteredTasks = useMemo(() => {
    const q = taskSearch.trim().toLowerCase();
    return tasks.filter((t) => {
      if (taskFilterChip === 'enabled' && !t.enabled) return false;
      if (taskFilterChip === 'prompt' && t.kind !== 'prompt_analysis') return false;
      if (taskFilterChip === 'script' && t.kind !== 'approved_script') return false;
      if (taskFilterChip === 'pending_approval' && !(t.kind === 'approved_script' && !t.script_approved)) {
        return false;
      }
      if (!q) return true;
      return (
        t.name.toLowerCase().includes(q) ||
        (t.description || '').toLowerCase().includes(q) ||
        (t.scope || '').toLowerCase().includes(q)
      );
    });
  }, [tasks, taskSearch, taskFilterChip]);

  const enabledTaskCount = useMemo(() => tasks.filter((t) => t.enabled).length, [tasks]);
  const approvedScriptCount = useMemo(
    () => tasks.filter((t) => t.kind === 'approved_script' && t.script_approved).length,
    [tasks]
  );
  const displayedReports = useMemo(() => {
    const q = reportSearch.trim().toLowerCase();
    return filteredReports.filter((r) => {
      if (reportRiskChip === 'high' && r.risk_level !== 'high' && r.risk_level !== 'critical') {
        return false;
      }
      if (reportRiskChip === 'medium' && r.risk_level !== 'medium' && r.risk_level !== 'warning') {
        return false;
      }
      if (reportRiskChip === 'ok' && r.status !== 'ok') return false;
      if (reportRiskChip === 'error' && r.status === 'ok') return false;
      if (!q) return true;
      return (
        (r.task_name || '').toLowerCase().includes(q) ||
        (r.summary || '').toLowerCase().includes(q) ||
        (r.scope || '').toLowerCase().includes(q)
      );
    });
  }, [filteredReports, reportSearch, reportRiskChip]);

  const highRiskReportCount = useMemo(
    () => reports.filter((r) => r.risk_level === 'high' || r.risk_level === 'critical').length,
    [reports]
  );

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="运维工具箱"
        description="定时巡检主机与项目日志，支持 AI 提示词分析与人工审批脚本双模式，自动渲染 HTML 邮件或 Webhook 告警。"
        actions={
          <>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void loadOverview()}>
              刷新
            </Button>
            <Button size="small" type="primary" icon={<PlusOutlined />} onClick={() => openCreateModal()}>
              新建运维任务
            </Button>
          </>
        }
      />

      <div className={wbStyles.telemetryStrip}>
        <div className={wbStyles.telemetryLeft}>
          <div className={wbStyles.statusHero}>
            <StatusDot status={overview?.plugin_enabled !== false ? 'ok' : 'idle'} />
            <span>{overview?.plugin_enabled !== false ? '调度器就绪' : '插件已停用'}</span>
          </div>
          <MetricRow>
            <MetricInline label="已启用任务" value={`${enabledTaskCount}/${tasks.length}`} />
            <MetricInline label="已审批脚本" value={approvedScriptCount} />
            <MetricInline label="执行报告" value={reports.length} />
            <MetricInline label="高危告警" value={highRiskReportCount} />
          </MetricRow>
        </div>
      </div>

      {overview && !overview.plugin_enabled && (
        <Alert
          type="warning"
          showIcon
          message="运维工具箱插件当前处于禁用状态"
          description="请前往「插件管理」启用运维工具箱后，定时调度器与 MCP 工具（ops_task_list / ops_task_run / ops_report_list）才会生效。"
        />
      )}

      {overview && !overview.magpie_enabled && (
        <Alert
          type="info"
          showIcon
          message="未启用本地 Magpie 网关"
          description="AI 提示词分析与 AI 生成脚本需要启用「Magpie 网关」插件；纯手工填写的审批脚本仍可正常审批并执行。"
        />
      )}

      <Card size="small">
        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          tabBarExtraContent={
            <Space>
              <Button icon={<ReloadOutlined />} loading={loading} onClick={() => void loadOverview()}>
                刷新
              </Button>
              {activeTab === 'tasks' && (
                <Button type="primary" icon={<PlusOutlined />} onClick={() => openCreateModal()}>
                  新建运维任务
                </Button>
              )}
            </Space>
          }
          items={[
            {
              key: 'tasks',
              label: (
                <span>
                  <ThunderboltOutlined /> 运维任务 ({tasks.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <div className={styles.subtleToolbar}>
                    <span className="mb-text-xs mb-muted">快速套用预设模板：</span>
                    {PRESET_TEMPLATES.map((tpl) => (
                      <Button
                        key={tpl.key}
                        size="small"
                        onClick={() => openCreateModal(tpl.preset)}
                      >
                        + {tpl.label}
                      </Button>
                    ))}
                  </div>

                  <FilterBar
                    searchValue={taskSearch}
                    searchPlaceholder="搜索任务名称、描述或作用范围…"
                    onSearchChange={setTaskSearch}
                    chips={[
                      { key: 'all', label: '全部', count: tasks.length },
                      { key: 'enabled', label: '已启用', count: enabledTaskCount },
                      {
                        key: 'prompt',
                        label: 'AI 分析',
                        count: tasks.filter((t) => t.kind === 'prompt_analysis').length,
                      },
                      {
                        key: 'script',
                        label: '审批脚本',
                        count: tasks.filter((t) => t.kind === 'approved_script').length,
                      },
                      {
                        key: 'pending_approval',
                        label: '待审批',
                        count: tasks.filter((t) => t.kind === 'approved_script' && !t.script_approved).length,
                      },
                    ]}
                    activeChip={taskFilterChip}
                    onChipChange={(k) =>
                      setTaskFilterChip(
                        k as 'all' | 'enabled' | 'prompt' | 'script' | 'pending_approval'
                      )
                    }
                    hasActiveFilter={taskFilterChip !== 'all' || Boolean(taskSearch.trim())}
                    onClear={() => {
                      setTaskFilterChip('all');
                      setTaskSearch('');
                    }}
                    resultCount={filteredTasks.length}
                    resultUnit="个任务"
                  />

                  <Table
                    rowKey="id"
                    size="small"
                    loading={loading}
                    dataSource={filteredTasks}
                    columns={taskColumns}
                    pagination={{ pageSize: 10, hideOnSinglePage: true }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title={tasks.length === 0 ? '暂无运维任务' : '没有匹配的运维任务'}
                          description={
                            tasks.length === 0
                              ? '点击上方「新建运维任务」或预设模板快速创建。'
                              : '试试清空筛选条件或调整搜索关键词。'
                          }
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
            {
              key: 'reports',
              label: (
                <span>
                  <FileTextOutlined /> 执行报告 ({reports.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <FilterBar
                    searchValue={reportSearch}
                    searchPlaceholder="搜索报告任务名、摘要或范围…"
                    onSearchChange={setReportSearch}
                    chips={[
                      { key: 'all', label: '全部', count: filteredReports.length },
                      {
                        key: 'high',
                        label: '高危',
                        count: filteredReports.filter(
                          (r) => r.risk_level === 'high' || r.risk_level === 'critical'
                        ).length,
                      },
                      {
                        key: 'medium',
                        label: '中危',
                        count: filteredReports.filter(
                          (r) => r.risk_level === 'medium' || r.risk_level === 'warning'
                        ).length,
                      },
                      {
                        key: 'ok',
                        label: '成功',
                        count: filteredReports.filter((r) => r.status === 'ok').length,
                      },
                      {
                        key: 'error',
                        label: '失败',
                        count: filteredReports.filter((r) => r.status !== 'ok').length,
                      },
                    ]}
                    activeChip={reportRiskChip}
                    onChipChange={(k) =>
                      setReportRiskChip(k as 'all' | 'high' | 'medium' | 'ok' | 'error')
                    }
                    hasActiveFilter={
                      reportRiskChip !== 'all' ||
                      Boolean(reportSearch.trim()) ||
                      reportTaskFilter !== 'all'
                    }
                    onClear={() => {
                      setReportRiskChip('all');
                      setReportSearch('');
                      setReportTaskFilter('all');
                    }}
                    resultCount={displayedReports.length}
                    resultUnit="份报告"
                    extra={
                      <Select
                        size="small"
                        className={styles.w240}
                        value={reportTaskFilter}
                        onChange={setReportTaskFilter}
                        options={[
                          { value: 'all', label: '全部任务' },
                          ...tasks.map((t) => ({ value: t.id, label: t.name })),
                        ]}
                      />
                    }
                  />
                  <Table
                    rowKey="id"
                    size="small"
                    loading={loading}
                    dataSource={displayedReports}
                    columns={reportColumns}
                    pagination={{ pageSize: 15 }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title="暂无匹配的执行报告"
                          description="运行运维任务后会自动生成结构化巡检报告。"
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
            {
              key: 'notify',
              label: (
                <span>
                  <MailOutlined /> 通知与邮件对接
                </span>
              ),
              children: (
                <Row gutter={[16, 16]}>
                  <Col xs={24} lg={14}>
                    <Card
                      size="small"
                      title={
                        <Space>
                          <MailOutlined />
                          <span>SMTP 邮件推送（自动渲染 HTML 巡检表格）</span>
                        </Space>
                      }
                      extra={
                        <Switch
                          checked={smtpForm.enabled}
                          onChange={(checked) => {
                            setSmtpForm((s) => ({ ...s, enabled: checked }));
                            setNotifyDirty(true);
                          }}
                          checkedChildren="已启用"
                          unCheckedChildren="未启用"
                        />
                      }
                    >
                      <div className="mb-stack-12">
                        <Row gutter={12}>
                          <Col span={14}>
                            <span className="mb-text-xs mb-muted">SMTP 服务器地址</span>
                            <Input
                              placeholder="如 smtp.qq.com / smtp.gmail.com"
                              value={smtpForm.host}
                              onChange={(e) => {
                                setSmtpForm((s) => ({ ...s, host: e.target.value }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                          <Col span={5}>
                            <span className="mb-text-xs mb-muted">端口</span>
                            <InputNumber
                              className={styles.fullWidth}
                              min={1}
                              max={65535}
                              value={smtpForm.port}
                              onChange={(v) => {
                                setSmtpForm((s) => ({ ...s, port: Number(v) || 587 }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                          <Col span={5}>
                            <span className="mb-text-xs mb-muted">STARTTLS</span>
                            <div className={styles.mt4}>
                              <Switch
                                checked={smtpForm.use_starttls}
                                onChange={(checked) => {
                                  setSmtpForm((s) => ({ ...s, use_starttls: checked }));
                                  setNotifyDirty(true);
                                }}
                              />
                            </div>
                          </Col>
                        </Row>

                        <Row gutter={12}>
                          <Col span={12}>
                            <span className="mb-text-xs mb-muted">SMTP 用户名</span>
                            <Input
                              placeholder="登录账号 / 邮箱"
                              value={smtpForm.username}
                              onChange={(e) => {
                                setSmtpForm((s) => ({ ...s, username: e.target.value }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                          <Col span={12}>
                            <span className="mb-text-xs mb-muted">
                              密码 / 授权码 {smtpForm.has_password ? '（已加密保存）' : ''}
                            </span>
                            <Input.Password
                              placeholder={
                                smtpForm.has_password ? '留空保持原密码不变' : '请输入授权码或密码'
                              }
                              value={smtpForm.password}
                              onChange={(e) => {
                                setSmtpForm((s) => ({ ...s, password: e.target.value }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                        </Row>

                        <Row gutter={12}>
                          <Col span={12}>
                            <span className="mb-text-xs mb-muted">发件人邮箱 (From)</span>
                            <Input
                              placeholder="留空默认使用用户名"
                              value={smtpForm.from_email}
                              onChange={(e) => {
                                setSmtpForm((s) => ({ ...s, from_email: e.target.value }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                          <Col span={12}>
                            <span className="mb-text-xs mb-muted">默认收件人邮箱 (To)</span>
                            <Input
                              placeholder="ops@example.com（多个用逗号分隔）"
                              value={smtpForm.default_to}
                              onChange={(e) => {
                                setSmtpForm((s) => ({ ...s, default_to: e.target.value }));
                                setNotifyDirty(true);
                              }}
                            />
                          </Col>
                        </Row>

                        <Space>
                          <Button
                            type="primary"
                            icon={<SaveOutlined />}
                            loading={savingNotify}
                            onClick={handleSaveNotify}
                          >
                            保存通知配置
                          </Button>
                          <Button
                            icon={<SendOutlined />}
                            loading={testingChannel === 'email'}
                            onClick={() => handleTestNotify('email')}
                          >
                            发送测试邮件
                          </Button>
                        </Space>
                      </div>
                    </Card>
                  </Col>

                  <Col xs={24} lg={10}>
                    <Card
                      size="small"
                      title={
                        <Space>
                          <BellOutlined />
                          <span>Webhook 推送（飞书 / 钉钉 / 企微 / Slack）</span>
                        </Space>
                      }
                    >
                      <div className="mb-stack-12">
                        <span className="mb-text-xs mb-muted">
                          运维工具箱专用 Webhook URL（留空则自动回退到全局审批 Webhook）
                        </span>
                        <Input
                          placeholder="https://open.feishu.cn/open-apis/bot/v2/hook/..."
                          value={webhookUrl}
                          onChange={(e) => {
                            setWebhookUrl(e.target.value);
                            setNotifyDirty(true);
                          }}
                        />
                        <Space>
                          <Button
                            icon={<SaveOutlined />}
                            loading={savingNotify}
                            onClick={handleSaveNotify}
                          >
                            保存
                          </Button>
                          <Button
                            icon={<SendOutlined />}
                            loading={testingChannel === 'webhook'}
                            onClick={() => handleTestNotify('webhook')}
                          >
                            测试 Webhook
                          </Button>
                        </Space>
                      </div>
                    </Card>
                  </Col>
                </Row>
              ),
            },
          ]}
        />
      </Card>

      {/* Create / Edit Task Modal */}
      <Modal
        title={editingTaskId ? '编辑运维任务' : '新建运维任务'}
        open={taskModalOpen}
        onCancel={() => setTaskModalOpen(false)}
        onOk={handleSaveTask}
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
                placeholder={overview?.magpie_default_model || '默认模型'}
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
                  void handleSaveTask();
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

      {/* Script Review & Human Approval Modal */}
      <Modal
        title={
          <Space>
            <SafetyCertificateOutlined />
            <span>脚本审核与人工审批 — {reviewTask?.name}</span>
          </Space>
        }
        open={!!reviewTask}
        onCancel={() => setReviewTask(null)}
        width={760}
        footer={
          reviewTask ? (
            <div className="mb-row-between">
              <Button
                icon={<RobotOutlined />}
                loading={generatingId === reviewTask.id}
                onClick={() => handleGenerateScript(reviewTask)}
              >
                {reviewTask.generated_script ? 'AI 重新生成脚本' : 'AI 生成脚本'}
              </Button>
              <Space>
                <Button onClick={() => setReviewTask(null)}>关闭</Button>
                {reviewTask.script_approved ? (
                  <Button
                    danger
                    icon={<StopOutlined />}
                    loading={approvingId === reviewTask.id}
                    onClick={() => handleApproveScript(reviewTask, false)}
                  >
                    撤销批准
                  </Button>
                ) : (
                  <Button
                    type="primary"
                    icon={<CheckCircleOutlined />}
                    disabled={!reviewTask.generated_script.trim()}
                    loading={approvingId === reviewTask.id}
                    onClick={() => handleApproveScript(reviewTask, true)}
                  >
                    确认无误，人工批准启用
                  </Button>
                )}
              </Space>
            </div>
          ) : null
        }
      >
        {reviewTask && (
          <div className="mb-stack-12">
            <Alert
              type={reviewTask.script_approved ? 'success' : 'warning'}
              showIcon
              message={
                reviewTask.script_approved
                  ? `该脚本已于 ${reviewTask.approved_at?.replace('T', ' ').slice(0, 19) || ''} 通过人工审批`
                  : '安全拦截：脚本尚未通过人工审批，定时调度与 MCP 执行均会自动跳过'
              }
              description="请仔细逐行检查脚本中是否存在非预期的删除、网络外联或提权操作，确认安全后再点击「人工批准启用」。"
            />
            <div>
              <span className="mb-text-xs mb-muted">
                脚本语言：{reviewTask.script_lang} ｜ 作用范围：{reviewTask.scope || '全局主机'}
              </span>
              <CodeBlock
                code={reviewTask.generated_script || '（尚未生成脚本，请点击左下角「AI 生成脚本」）'}
                language={reviewTask.script_lang || 'text'}
              />
            </div>
          </div>
        )}
      </Modal>

      {/* Report Detail Drawer */}
      <Drawer
        title={detailReport ? `运维报告 #${detailReport.id} — ${detailReport.task_name}` : '运维报告'}
        open={!!detailReport}
        onClose={() => setDetailReport(null)}
        extra={
          detailReport ? (
            <Button
              size="small"
              onClick={() => {
                const lines = [
                  `## 运维报告 #${detailReport.id} — ${detailReport.task_name}`,
                  `- 时间: ${detailReport.created_at.replace('T', ' ').slice(0, 19)}`,
                  `- 状态: ${detailReport.status} | 风险: ${detailReport.risk_level} | 耗时: ${detailReport.duration_ms} ms`,
                  `- 摘要: ${detailReport.summary || '无'}`,
                ];
                if (detailReport.rows?.length) {
                  lines.push('', '### 明细');
                  for (const row of detailReport.rows.slice(0, 30)) {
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
        {detailReport && (
          <div className="mb-stack-16">
            <Descriptions size="small" bordered column={2}>
              <Descriptions.Item label="执行时间">
                {detailReport.created_at.replace('T', ' ').slice(0, 19)}
              </Descriptions.Item>
              <Descriptions.Item label="风险 / 状态">
                <Space>
                  {severityTag(detailReport.risk_level)}
                  {statusBadge(detailReport.status)}
                </Space>
              </Descriptions.Item>
              <Descriptions.Item label="模式 / 来源">
                {detailReport.task_kind} / {detailReport.trigger_source}
              </Descriptions.Item>
              <Descriptions.Item label="耗时 / 通知">
                {detailReport.duration_ms} ms ｜ 邮件:{detailReport.notified_email ? '已发' : '未发'}{' '}
                ｜ Webhook:{detailReport.notified_webhook ? '已推' : '未推'}
              </Descriptions.Item>
            </Descriptions>

            <Card size="small" title="巡检摘要">
              <Paragraph className={styles.m0}>{detailReport.summary}</Paragraph>
            </Card>

            <Card size="small" title={`结构化巡检明细 (${detailReport.rows?.length || 0} 条)`}>
              <Table
                rowKey={(_, idx) => String(idx)}
                size="small"
                dataSource={detailReport.rows || []}
                columns={rowColumns}
                pagination={false}
                locale={{ emptyText: <Empty description="无明细条目" /> }}
              />
            </Card>

            {detailReport.raw_output && (
              <Card size="small" title="原始输出">
                <CodeBlock code={detailReport.raw_output} language="text" />
              </Card>
            )}
          </div>
        )}
      </Drawer>

      <StickySaveBar
        open={activeTab === 'notify' && notifyDirty}
        saving={savingNotify}
        summary="通知与邮件配置有未保存的更改"
        onSave={() => void handleSaveNotify()}
        onDiscard={() => void loadOverview()}
      />
    </div>
  );
}
