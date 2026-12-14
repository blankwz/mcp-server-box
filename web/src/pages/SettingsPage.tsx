import React, { useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Checkbox,
  Col,
  Descriptions,
  Form,
  Input,
  InputNumber,
  Radio,
  Row,
  Select,
  Space,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  DeleteOutlined,
  LockOutlined,
  SaveOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SystemSettings, WorkspaceItem, apiFetch } from '../api';

interface Props {
  onRequireRelogin: () => void;
  onRefreshStatus: () => void;
}

export const SettingsPage: React.FC<Props> = ({ onRequireRelogin, onRefreshStatus }) => {
  const [settings, setSettings] = useState<SystemSettings | null>(null);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [accountSaving, setAccountSaving] = useState(false);
  const [netSaving, setNetSaving] = useState(false);
  const [purging, setPurging] = useState(false);

  const [accountForm] = Form.useForm();
  const [netForm] = Form.useForm();
  const [purgeForm] = Form.useForm();

  const load = async () => {
    try {
      const [data, wsList] = await Promise.all([
        apiFetch<SystemSettings>('/api/admin/settings'),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
      ]);
      setSettings(data);
      setWorkspaces(wsList);
      accountForm.setFieldsValue({
        new_username: data.username,
        session_ttl_hours: data.session_ttl_hours,
        current_password: '',
        new_password: '',
        confirm_password: '',
      });
      netForm.setFieldsValue({
        host: data.host,
        port: data.port,
      });
    } catch (e: any) {
      message.error(e.message);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const handleSaveAccount = async (vals: any) => {
    if (vals.new_password && vals.new_password !== vals.confirm_password) {
      message.error('两次输入的新密码不一致');
      return;
    }
    setAccountSaving(true);
    try {
      const res = await apiFetch<{ saved: boolean; username: string; relogin_required: boolean }>(
        '/api/admin/account',
        {
          method: 'PUT',
          body: JSON.stringify({
            current_password: vals.current_password,
            new_username: vals.new_username,
            new_password: vals.new_password || undefined,
            session_ttl_hours: vals.session_ttl_hours,
          }),
        }
      );
      if (res.relogin_required) {
        message.success('管理员密码已更新，请使用新密码重新登录');
        onRequireRelogin();
      } else {
        message.success('管理员账号设置已保存');
        accountForm.setFieldValue('current_password', '');
        load();
      }
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setAccountSaving(false);
    }
  };

  const handleSaveNetwork = async (vals: { host: string; port: number }) => {
    setNetSaving(true);
    try {
      const res = await apiFetch<{
        saved: boolean;
        bind: string;
        active_bind: string;
        port_available: boolean;
        restart_required: boolean;
      }>('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify(vals),
      });
      if (!res.port_available) {
        message.warning(`已保存监听地址 ${res.bind}，但检测到该端口当前已被占用，重启前请确认释放。`);
      } else if (res.restart_required) {
        message.success(`已保存新监听地址 ${res.bind}，重启 mcp-server-box 后生效。`);
      } else {
        message.success(`监听地址保持为 ${res.bind}`);
      }
      load();
      onRefreshStatus();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setNetSaving(false);
    }
  };

  const handlePurgeLogs = async (vals: {
    password: string;
    scope: 'all' | 'older_than_days';
    days?: number;
    workspace?: string;
    include_snapshots?: boolean;
    only_rolled_back_snapshots?: boolean;
  }) => {
    setPurging(true);
    try {
      const res = await apiFetch<{ deleted_audits: number; deleted_snapshots: number }>(
        '/api/admin/audits/purge',
        {
          method: 'POST',
          body: JSON.stringify({
            password: vals.password,
            scope: vals.scope,
            days: vals.days,
            workspace: vals.workspace || undefined,
            include_snapshots: !!vals.include_snapshots,
            only_rolled_back_snapshots: !!vals.only_rolled_back_snapshots,
          }),
        }
      );
      message.success(
        `清理完成：已删除 ${res.deleted_audits} 条审计日志` +
          (vals.include_snapshots ? `、${res.deleted_snapshots} 条文件快照` : '')
      );
      purgeForm.setFieldValue('password', '');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setPurging(false);
    }
  };

  return (
    <Space direction="vertical" size="large" style={{ width: '100%' }}>
      {settings && (
        <Card size="small" title="运行环境与节点信息">
          <Descriptions size="small" column={{ xs: 1, sm: 2, md: 4 }}>
            <Descriptions.Item label="操作系统 / 架构">
              <Tag color="blue">
                {settings.os} / {settings.arch}
              </Tag>
            </Descriptions.Item>
            <Descriptions.Item label="当前实际监听">
              <Typography.Text code>{settings.active_bind}</Typography.Text>
            </Descriptions.Item>
            <Descriptions.Item label="配置文件监听">
              <Space size={4}>
                <Typography.Text code>{settings.bind}</Typography.Text>
                {settings.restart_required && <Tag color="orange">重启后生效</Tag>}
              </Space>
            </Descriptions.Item>
            <Descriptions.Item label="SQLite 数据库">
              <Typography.Text code>{settings.db_path}</Typography.Text>
            </Descriptions.Item>
          </Descriptions>
        </Card>
      )}

      <Row gutter={[16, 16]}>
        {/* 管理员账号密码管理 */}
        <Col xs={24} lg={12}>
          <Card
            title={
              <Space>
                <UserOutlined />
                <span>管理员账号与密码管理</span>
              </Space>
            }
            style={{ height: '100%' }}
          >
            <Form form={accountForm} layout="vertical" onFinish={handleSaveAccount}>
              <Form.Item
                name="new_username"
                label="管理员账号"
                rules={[{ required: true, message: '请输入管理员账号' }]}
              >
                <Input prefix={<UserOutlined />} placeholder="默认 admin" />
              </Form.Item>
              <Form.Item
                name="current_password"
                label="当前管理员密码（必填，用于身份验证）"
                rules={[{ required: true, message: '请输入当前管理员密码' }]}
              >
                <Input.Password prefix={<LockOutlined />} placeholder="输入当前密码" />
              </Form.Item>
              <Form.Item
                name="new_password"
                label="新密码（留空表示不修改密码）"
                rules={[
                  {
                    validator: (_, val) =>
                      !val || val.length >= 6
                        ? Promise.resolve()
                        : Promise.reject(new Error('新密码长度至少 6 位')),
                  },
                ]}
              >
                <Input.Password prefix={<LockOutlined />} placeholder="至少 6 位，留空则保持原密码" />
              </Form.Item>
              <Form.Item name="confirm_password" label="确认新密码">
                <Input.Password prefix={<LockOutlined />} placeholder="再次输入新密码" />
              </Form.Item>
              <Form.Item name="session_ttl_hours" label="登录会话有效期（小时）">
                <InputNumber min={1} max={720} style={{ width: '100%' }} />
              </Form.Item>
              <Button type="primary" htmlType="submit" icon={<SaveOutlined />} loading={accountSaving}>
                保存账号与密码设置
              </Button>
            </Form>
          </Card>
        </Col>

        {/* 端口与网络监听管理 */}
        <Col xs={24} lg={12}>
          <Card
            title={
              <Space>
                <ApiOutlined />
                <span>监听地址与端口管理</span>
              </Space>
            }
            style={{ height: '100%' }}
          >
            <Space direction="vertical" size="middle" style={{ width: '100%' }}>
              <Alert
                type="info"
                showIcon
                message="安全建议：默认仅监听 127.0.0.1"
                description={
                  <span>
                    如需供云端 Gemini / 远程客户端访问，推荐保持监听本机并使用{' '}
                    <Typography.Link
                      href="https://github.com/blankwz/zt-tunnel-gui"
                      target="_blank"
                      rel="noreferrer"
                    >
                      zt-tunnel-gui
                    </Typography.Link>{' '}
                    映射为公网 HTTPS。修改端口后需重启服务生效。
                  </span>
                }
              />
              <Form form={netForm} layout="vertical" onFinish={handleSaveNetwork}>
                <Form.Item
                  name="host"
                  label="监听地址（Host）"
                  rules={[{ required: true, message: '请选择或输入监听地址' }]}
                >
                  <Select
                    options={[
                      { value: '127.0.0.1', label: '127.0.0.1（仅本机回环，最安全，推荐）' },
                      { value: '0.0.0.0', label: '0.0.0.0（监听全部网卡，局域网可访问）' },
                    ]}
                  />
                </Form.Item>
                <Form.Item
                  name="port"
                  label="监听端口（1 - 65535）"
                  rules={[{ required: true, message: '请输入端口号' }]}
                >
                  <InputNumber min={1} max={65535} style={{ width: '100%' }} />
                </Form.Item>
                <div style={{ marginBottom: 16 }}>
                  <Typography.Text type="secondary" style={{ fontSize: 12, marginRight: 8 }}>
                    常用快捷端口：
                  </Typography.Text>
                  <Space size={6}>
                    {[8787, 9090, 18787, 28787].map((p) => (
                      <Button
                        key={p}
                        size="small"
                        onClick={() => netForm.setFieldValue('port', p)}
                      >
                        {p}
                      </Button>
                    ))}
                  </Space>
                </div>
                <Button type="primary" htmlType="submit" icon={<SaveOutlined />} loading={netSaving}>
                  保存端口配置
                </Button>
              </Form>
            </Space>
          </Card>
        </Col>
      </Row>

      {/* 日志清除（需管理员密码） */}
      <Card
        title={
          <Space>
            <DeleteOutlined style={{ color: '#ff4d4f' }} />
            <span>审计日志与快照清除（需管理员密码验证）</span>
          </Space>
        }
      >
        <Alert
          type="warning"
          showIcon
          style={{ marginBottom: 16 }}
          message="高敏操作：清除日志需要验证管理员密码"
          description="为防止误删或无痕篡改，执行清理必须输入管理员密码；清理完成后系统会自动执行 SQLite VACUUM 回收空间，并记录一条 admin_purge_logs 审计留痕。"
        />
        <Form
          form={purgeForm}
          layout="vertical"
          initialValues={{
            scope: 'all',
            days: 7,
            include_snapshots: false,
            only_rolled_back_snapshots: true,
          }}
          onFinish={handlePurgeLogs}
          style={{ maxWidth: 560 }}
        >
          <Form.Item name="scope" label="清理范围">
            <Radio.Group>
              <Radio value="all">清空全部审计日志</Radio>
              <Radio value="older_than_days">仅清理指定天数前的旧日志</Radio>
            </Radio.Group>
          </Form.Item>
          <Form.Item name="workspace" label="按工作空间定向清理（可选）">
            <Select
              allowClear
              placeholder="留空表示清理全部工作空间的日志"
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name}（${w.path}）`,
              }))}
            />
          </Form.Item>
          <Form.Item noStyle shouldUpdate={(prev, cur) => prev.scope !== cur.scope}>
            {({ getFieldValue }) =>
              getFieldValue('scope') === 'older_than_days' ? (
                <Form.Item name="days" label="保留最近天数（早于该天数的日志将被删除）">
                  <InputNumber min={1} max={365} addonAfter="天" />
                </Form.Item>
              ) : null
            }
          </Form.Item>
          <Form.Item name="include_snapshots" valuePropName="checked" style={{ marginBottom: 8 }}>
            <Checkbox>同时清理文件回滚快照（释放数据库磁盘空间）</Checkbox>
          </Form.Item>
          <Form.Item
            noStyle
            shouldUpdate={(prev, cur) => prev.include_snapshots !== cur.include_snapshots}
          >
            {({ getFieldValue }) =>
              getFieldValue('include_snapshots') ? (
                <Form.Item
                  name="only_rolled_back_snapshots"
                  valuePropName="checked"
                  style={{ marginLeft: 24 }}
                >
                  <Checkbox>仅清理已回滚的快照（勾选更安全，取消勾选将清空全部快照）</Checkbox>
                </Form.Item>
              ) : null
            }
          </Form.Item>
          <Form.Item
            name="password"
            label="请输入管理员密码以确认清除"
            rules={[{ required: true, message: '清除日志必须验证管理员密码' }]}
          >
            <Input.Password prefix={<LockOutlined />} placeholder="输入当前管理员密码" />
          </Form.Item>
          <Button type="primary" danger htmlType="submit" icon={<DeleteOutlined />} loading={purging}>
            验证密码并清除日志
          </Button>
        </Form>
      </Card>
    </Space>
  );
};
