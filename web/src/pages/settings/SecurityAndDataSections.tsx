import { useEffect, useState } from 'react';
import {
  Button,
  Checkbox,
  Form,
  FormInstance,
  Input,
  InputNumber,
  Radio,
  Select,
  Switch,
  message,
} from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  LockOutlined,
  ReloadOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { apiFetch, DualTrackHealth, SanitizedDiagnosticsBundle, SystemSettings, WorkspaceItem } from '../../api';
import { TotpSecurityCard } from '../../components/TotpSecurityCard';
import { Banner, CopyText, KeyValueList, Section, StatusChip } from '../../components/ui';
import styles from './settings.module.css';

export interface DoctorReport {
  items: { level: 'pass' | 'warn' | 'fail'; name: string; detail: string; hint?: string }[];
  summary: { pass: number; warn: number; fail: number };
}

export interface SecuritySectionProps {
  accountForm: FormInstance;
  onAccountDirty: () => void;
  mobileShowAdv: boolean;
  onToggleMobileAdv: (checked: boolean) => void;
}

export function SecuritySettingsSections({
  accountForm,
  onAccountDirty,
  mobileShowAdv,
  onToggleMobileAdv,
}: SecuritySectionProps) {
  return (
    <>
      <div id="settings-sec-account">
        <Section
          title="账号与密码"
          description="管理本机控制台的登录用户名、密码与会话有效期。"
        >
          <div className={styles.sectionCard}>
            <Form form={accountForm} layout="vertical" onValuesChange={onAccountDirty}>
              <Form.Item
                name="new_username"
                label="管理员账号"
                rules={[{ required: true, message: '请输入管理员账号' }]}
              >
                <Input prefix={<UserOutlined />} placeholder="默认 admin" />
              </Form.Item>
              <Form.Item
                name="current_password"
                label="当前管理员密码"
                extra={<span className="mb-text-xs mb-muted">修改账号或密码时需验证当前密码</span>}
                rules={[{ required: true, message: '请输入当前管理员密码' }]}
              >
                <Input.Password prefix={<LockOutlined />} placeholder="输入当前密码" />
              </Form.Item>
              <Form.Item
                name="new_password"
                label="新密码"
                extra={<span className="mb-text-xs mb-muted">留空表示保持原密码不变</span>}
                rules={[
                  {
                    validator: (_, val) =>
                      !val || val.length >= 6
                        ? Promise.resolve()
                        : Promise.reject(new Error('新密码长度至少 6 位')),
                  },
                ]}
              >
                <Input.Password prefix={<LockOutlined />} placeholder="至少 6 位" />
              </Form.Item>
              <Form.Item name="confirm_password" label="确认新密码">
                <Input.Password prefix={<LockOutlined />} placeholder="再次输入新密码" />
              </Form.Item>
              <Form.Item name="session_ttl_hours" label="登录会话有效期（小时）">
                <InputNumber min={1} max={720} style={{ width: '100%' }} />
              </Form.Item>
            </Form>
          </div>
        </Section>
      </div>

      <div id="settings-sec-totp">
        <Section
          title="两步验证"
          description="启用 TOTP 动态验证码与连续登录失败锁定保护。"
        >
          <div className={styles.sectionCard}>
            <TotpSecurityCard />
          </div>
        </Section>
      </div>

      <div id="settings-sec-mobile_security">
        <Section
          title="移动端"
          description="设置在手机小屏浏览器访问控制台时的菜单偏好。"
        >
          <div className={styles.sectionCard}>
            <div className="mb-row-between">
              <div className="mb-stack-4">
                <span className="mb-text-md mb-fw-600">移动端快捷入口显示高级管理项</span>
                <span className="mb-text-xs mb-muted">
                  注：v3 移动端底栏与「更多」面板始终可到达全部页面；此开关用于控制快捷面板是否优先置顶连接与权限。
                </span>
              </div>
              <Switch
                checked={mobileShowAdv}
                onChange={(checked) => {
                  onToggleMobileAdv(checked);
                  message.success(checked ? '已开启移动端高级菜单置顶' : '已恢复移动端精简展示');
                }}
              />
            </div>
          </div>
        </Section>
      </div>
    </>
  );
}

export interface DataPurgeSectionProps {
  purgeForm: FormInstance;
  workspaces: WorkspaceItem[];
  purging: boolean;
  onPurge: (vals: {
    password: string;
    scope: 'all' | 'older_than_days';
    days?: number;
    workspace?: string;
    include_snapshots?: boolean;
    only_rolled_back_snapshots?: boolean;
  }) => void;
}

export function DataSettingsSection({
  purgeForm,
  workspaces,
  purging,
  onPurge,
}: DataPurgeSectionProps) {
  return (
    <div id="settings-sec-purge">
      <Section
        title="清理记录"
        description="按时间范围或项目定向清理旧的活动审计日志与已撤销快照，回收 SQLite 空间。"
      >
        <div className={styles.sectionCard}>
          <Banner tone="warning">
            高敏操作：清理记录需要验证当前管理员密码，删除后不可恢复。
          </Banner>

          <Form
            form={purgeForm}
            layout="vertical"
            initialValues={{
              scope: 'older_than_days',
              days: 7,
              include_snapshots: false,
              only_rolled_back_snapshots: true,
            }}
            onFinish={onPurge}
          >
            <Form.Item name="scope" label="清理范围">
              <Radio.Group>
                <div className="mb-row-wrap">
                  <Radio value="older_than_days">清理指定天数前的旧记录</Radio>
                  <Radio value="all">清空全部活动记录</Radio>
                </div>
              </Radio.Group>
            </Form.Item>

            <Form.Item name="workspace" label="按项目文件夹定向清理（可选）">
              <Select
                allowClear
                showSearch
                optionFilterProp="label"
                popupMatchSelectWidth={false}
                placeholder="留空表示清理全部文件夹"
                options={workspaces.map((w) => ({
                  value: w.name,
                  label: `${w.name}（${w.path}）`,
                }))}
              />
            </Form.Item>

            <Form.Item noStyle shouldUpdate={(prev, cur) => prev.scope !== cur.scope}>
              {({ getFieldValue }) =>
                getFieldValue('scope') === 'older_than_days' ? (
                  <Form.Item name="days" label="保留最近天数">
                    <InputNumber min={1} max={365} addonAfter="天" />
                  </Form.Item>
                ) : null
              }
            </Form.Item>

            <Form.Item name="include_snapshots" valuePropName="checked">
              <Checkbox>同时清理文件撤销记录</Checkbox>
            </Form.Item>

            <Form.Item
              noStyle
              shouldUpdate={(prev, cur) => prev.include_snapshots !== cur.include_snapshots}
            >
              {({ getFieldValue }) =>
                getFieldValue('include_snapshots') ? (
                  <Form.Item name="only_rolled_back_snapshots" valuePropName="checked">
                    <Checkbox>仅清理已撤销的记录（推荐）</Checkbox>
                  </Form.Item>
                ) : null
              }
            </Form.Item>

            <Form.Item
              name="password"
              label="管理员密码确认"
              rules={[{ required: true, message: '清理记录必须验证管理员密码' }]}
            >
              <Input.Password prefix={<LockOutlined />} placeholder="输入当前管理员密码" />
            </Form.Item>

            <Button
              type="primary"
              danger
              htmlType="submit"
              icon={<DeleteOutlined />}
              loading={purging}
            >
              验证密码并清理记录
            </Button>
          </Form>
        </div>
      </Section>
    </div>
  );
}

export interface AboutSettingsSectionProps {
  settings: SystemSettings | null;
  version?: string;
  doctorLoading: boolean;
  doctorReport: DoctorReport | null;
  onRunDoctor: () => void;
}

export function AboutSettingsSection({
  settings,
  version,
  doctorLoading,
  doctorReport,
  onRunDoctor,
}: AboutSettingsSectionProps) {
  const [dualHealth, setDualHealth] = useState<DualTrackHealth | null>(null);
  const [exportingDiag, setExportingDiag] = useState(false);

  const loadDualHealth = async () => {
    try {
      const h = await apiFetch<DualTrackHealth>('/api/admin/diagnostics/health');
      setDualHealth(h);
    } catch {
      // non-fatal
    }
  };

  useEffect(() => {
    void loadDualHealth();
  }, []);

  const handleExportSanitizedDiag = async () => {
    setExportingDiag(true);
    try {
      const bundle = await apiFetch<SanitizedDiagnosticsBundle>('/api/admin/diagnostics/export');
      const blob = new Blob([JSON.stringify(bundle, null, 2)], {
        type: 'application/json;charset=utf-8',
      });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `mcp-server-box-diagnostics-v${bundle.app_version || '0.38.0'}.json`;
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      URL.revokeObjectURL(url);
      message.success('已导出零敏感信息脱敏诊断包（不含路径、密钥、域名与原始日志）');
    } catch (e: unknown) {
      message.error(`导出失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setExportingDiag(false);
    }
  };

  if (!settings) return null;

  return (
    <div id="settings-sec-about" className="mb-stack-24">
      <Section title="关于系统" description="运行版本、系统架构与本机数据存储位置。">
        <div className={styles.sectionCard}>
          <KeyValueList
            columns={1}
            items={[
              {
                key: 'ver',
                label: '当前版本',
                value: <StatusChip tone="accent">v{version || '0.24.1'}</StatusChip>,
              },
              {
                key: 'os',
                label: '操作系统 / 架构',
                value: (
                  <StatusChip tone="neutral">
                    {settings.os} / {settings.arch}
                  </StatusChip>
                ),
              },
              {
                key: 'active-bind',
                label: '当前实际监听',
                value: <CopyText text={settings.active_bind} />,
              },
              {
                key: 'cfg-bind',
                label: '配置文件监听',
                value: (
                  <div className="mb-row-wrap">
                    <code className="mb-mono mb-text-xs">{settings.bind}</code>
                    {settings.restart_required && (
                      <StatusChip tone="warning">重启后生效</StatusChip>
                    )}
                  </div>
                ),
              },
              ...(settings.config_path
                ? [
                    {
                      key: 'cfg-path',
                      label: '配置文件路径',
                      value: <CopyText text={settings.config_path} />,
                    },
                  ]
                : []),
              {
                key: 'db-path',
                label: '数据库路径',
                value: <CopyText text={settings.db_path} />,
              },
            ]}
          />
        </div>
      </Section>

      <Section
        title="环境健康体检 (Doctor)"
        description="本地与公网双轨独立健康状态检测；支持一键导出零敏感信息的脱敏诊断包。"
        actions={
          <div className="mb-row-wrap">
            <Button
              size="small"
              icon={<DownloadOutlined />}
              loading={exportingDiag}
              onClick={() => void handleExportSanitizedDiag()}
            >
              导出脱敏诊断包
            </Button>
            <Button
              size="small"
              icon={<ReloadOutlined />}
              loading={doctorLoading}
              onClick={() => {
                void loadDualHealth();
                onRunDoctor();
              }}
            >
              运行体检
            </Button>
          </div>
        }
      >
        <div className={styles.sectionCard}>
          {dualHealth && (
            <div className="mb-row-wrap mb-mb-12">
              <StatusChip tone={dualHealth.local_ok ? 'success' : 'danger'} dot>
                本地回环 :{dualHealth.local_port} ({dualHealth.local_status})
              </StatusChip>
              <StatusChip
                tone={
                  dualHealth.public_status === 'healthy'
                    ? 'success'
                    : dualHealth.public_status === 'local_only'
                      ? 'neutral'
                      : 'warning'
                }
                dot
              >
                公网发现 ({dualHealth.public_mode}: {dualHealth.public_status})
              </StatusChip>
            </div>
          )}
          {!doctorReport ? (
            <div className="mb-text-xs mb-muted">
              点击右上角「运行体检」立即执行本机环境自检。
            </div>
          ) : (
            <div className="mb-stack-12">
              <div className="mb-row-wrap">
                <StatusChip tone="success">通过 {doctorReport.summary.pass}</StatusChip>
                <StatusChip tone="warning">警告 {doctorReport.summary.warn}</StatusChip>
                <StatusChip tone="danger">失败 {doctorReport.summary.fail}</StatusChip>
              </div>
              <div className="mb-stack-8">
                {doctorReport.items.map((it, idx) => (
                  <div key={idx} className={styles.doctorRow}>
                    <div className="mb-row-wrap">
                      <StatusChip
                        tone={
                          it.level === 'pass'
                            ? 'success'
                            : it.level === 'warn'
                              ? 'warning'
                              : 'danger'
                        }
                      >
                        {it.level.toUpperCase()}
                      </StatusChip>
                      <span className="mb-text-sm mb-fw-600">{it.name}</span>
                      <span className="mb-text-xs mb-muted">{it.detail}</span>
                    </div>
                    {it.hint && <div className="mb-text-xs mb-muted">建议：{it.hint}</div>}
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </Section>
    </div>
  );
}
