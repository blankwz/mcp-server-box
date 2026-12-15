import React, { useEffect, useState } from 'react';
import {
  Button,
  Card,
  Checkbox,
  Descriptions,
  Form,
  Input,
  InputNumber,
  Radio,
  Select,
  Skeleton,
  Space,
  Tabs,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  DeleteOutlined,
  InfoCircleOutlined,
  LockOutlined,
  SaveOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SystemSettings, WorkspaceItem, apiFetch } from '../api';
import { PageHeader } from '../components/ui';

interface Props {
  onRequireRelogin: () => void;
  onRefreshStatus: () => void;
}

export const SettingsPage: React.FC<Props> = ({ onRequireRelogin, onRefreshStatus }) => {
  const [settings, setSettings] = useState<SystemSettings | null>(null);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [savingAll, setSavingAll] = useState(false);
  const [purging, setPurging] = useState(false);

  const [accountDirty, setAccountDirty] = useState(false);
  const [netDirty, setNetDirty] = useState(false);

  const [accountForm] = Form.useForm();
  const [netForm] = Form.useForm();
  const [purgeForm] = Form.useForm();

  const load = async () => {
    setLoading(true);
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
      setAccountDirty(false);
      setNetDirty(false);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const handleSaveAccount = async () => {
    const vals = await accountForm.validateFields();
    if (vals.new_password && vals.new_password !== vals.confirm_password) {
      message.error('两次输入的新密码不一致');
      return false;
    }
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
      return true;
    }
    message.success('管理员账号设置已保存');
    accountForm.setFieldValue('current_password', '');
    setAccountDirty(false);
    return false;
  };

  const handleSaveNetwork = async () => {
    const vals = await netForm.validateFields();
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
      message.warning(`已保存监听地址 ${res.bind}，但该端口当前已被占用，重启前请确认释放。`);
    } else if (res.restart_required) {
      message.success(`已保存新监听地址 ${res.bind}，重启 MCP Box 后生效。`);
    } else {
      message.success(`监听地址保持为 ${res.bind}`);
    }
    setNetDirty(false);
  };

  const handleSaveChanges = async () => {
    setSavingAll(true);
    try {
      let relogin = false;
      if (accountDirty) {
        relogin = await handleSaveAccount();
      }
      if (!relogin && netDirty) {
        await handleSaveNetwork();
      }
      if (!relogin) {
        await load();
        onRefreshStatus();
      }
    } catch (e: any) {
      if (e?.message) message.error(e.message);
    } finally {
      setSavingAll(false);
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
        `清理完成：已删除 ${res.deleted_audits} 条活动记录` +
          (vals.include_snapshots ? `、${res.deleted_snapshots} 条文件撤销记录` : '')
      );
      purgeForm.setFieldValue('password', '');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setPurging(false);
    }
  };

  const hasUnsaved = accountDirty || netDirty;

  return (
    <div>
      <PageHeader
        title="系统设置"
        description="管理本机控制台账号、服务监听地址与关于信息。"
      />

      {loading && !settings ? (
        <Card>
          <Skeleton active paragraph={{ rows: 6 }} />
        </Card>
      ) : (
        <Card>
          <Tabs
            tabPosition="left"
            items={[
              {
                key: 'account',
                label: (
                  <Space size={6}>
                    <UserOutlined />
                    <span>账号与密码</span>
                  </Space>
                ),
                children: (
                  <Form
                    form={accountForm}
                    layout="vertical"
                    style={{ maxWidth: 460 }}
                    onValuesChange={() => setAccountDirty(true)}
                  >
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
                      extra={<span className="text-12 text-secondary">修改账号或密码时需验证当前密码</span>}
                      rules={[{ required: true, message: '请输入当前管理员密码' }]}
                    >
                      <Input.Password prefix={<LockOutlined />} placeholder="输入当前密码" />
                    </Form.Item>
                    <Form.Item
                      name="new_password"
                      label="新密码"
                      extra={<span className="text-12 text-secondary">留空表示保持原密码不变</span>}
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
                ),
              },
              {
                key: 'network',
                label: (
                  <Space size={6}>
                    <ApiOutlined />
                    <span>服务地址</span>
                  </Space>
                ),
                children: (
                  <Space direction="vertical" size={16} style={{ width: '100%', maxWidth: 480 }}>
                    {settings?.restart_required && (
                      <div className="surface-warn text-12 text-primary">
                        监听地址已修改（{settings.bind}），需要重启 MCP Box 才能生效。
                      </div>
                    )}
                    <div className="surface-subtle text-12 text-secondary">
                      默认仅监听 <code className="font-mono">127.0.0.1</code>。如需供公网 AI 访问，推荐使用{' '}
                      <Typography.Link
                        href="https://github.com/blankwz/zt-tunnel-gui"
                        target="_blank"
                        rel="noreferrer"
                      >
                        zt-tunnel-gui
                      </Typography.Link>{' '}
                      映射为公网 HTTPS。
                    </div>
                    <Form
                      form={netForm}
                      layout="vertical"
                      onValuesChange={() => setNetDirty(true)}
                    >
                      <Form.Item
                        name="host"
                        label="监听地址（Host）"
                        rules={[{ required: true, message: '请选择监听地址' }]}
                      >
                        <Select
                          options={[
                            { value: '127.0.0.1', label: '127.0.0.1（仅本机回环，推荐）' },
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
                      <Space size={6} wrap>
                        <span className="text-12 text-secondary">快捷端口：</span>
                        {[8787, 9090, 18787, 28787].map((p) => (
                          <Button
                            key={p}
                            size="small"
                            onClick={() => {
                              netForm.setFieldValue('port', p);
                              setNetDirty(true);
                            }}
                          >
                            {p}
                          </Button>
                        ))}
                      </Space>
                    </Form>
                  </Space>
                ),
              },
              {
                key: 'about',
                label: (
                  <Space size={6}>
                    <InfoCircleOutlined />
                    <span>关于</span>
                  </Space>
                ),
                children: settings && (
                  <Descriptions size="small" bordered column={1} style={{ maxWidth: 560 }}>
                    <Descriptions.Item label="操作系统 / 架构">
                      <Tag color="geekblue">
                        {settings.os} / {settings.arch}
                      </Tag>
                    </Descriptions.Item>
                    <Descriptions.Item label="当前实际监听">
                      <code className="font-mono text-12">{settings.active_bind}</code>
                    </Descriptions.Item>
                    <Descriptions.Item label="配置文件监听">
                      <Space size={6}>
                        <code className="font-mono text-12">{settings.bind}</code>
                        {settings.restart_required && <Tag color="orange">需要重启才能生效</Tag>}
                      </Space>
                    </Descriptions.Item>
                    <Descriptions.Item label="数据库路径">
                      <Typography.Text code copyable className="font-mono text-12">
                        {settings.db_path}
                      </Typography.Text>
                    </Descriptions.Item>
                  </Descriptions>
                ),
              },
              {
                key: 'purge',
                label: (
                  <Space size={6}>
                    <DeleteOutlined />
                    <span>清理记录</span>
                  </Space>
                ),
                children: (
                  <div style={{ maxWidth: 480 }}>
                    <div className="surface-warn text-12 text-primary" style={{ marginBottom: 16 }}>
                      高敏操作：清理记录需要验证管理员密码，清理后会自动回收磁盘空间。
                    </div>
                    <Form
                      form={purgeForm}
                      layout="vertical"
                      initialValues={{
                        scope: 'older_than_days',
                        days: 7,
                        include_snapshots: false,
                        only_rolled_back_snapshots: true,
                      }}
                      onFinish={handlePurgeLogs}
                    >
                      <Form.Item name="scope" label="清理范围">
                        <Radio.Group>
                          <Radio value="older_than_days">清理指定天数前的旧记录</Radio>
                          <Radio value="all">清空全部活动记录</Radio>
                        </Radio.Group>
                      </Form.Item>
                      <Form.Item name="workspace" label="按项目文件夹定向清理（可选）">
                        <Select
                          allowClear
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
                      <Form.Item name="include_snapshots" valuePropName="checked" style={{ marginBottom: 8 }}>
                        <Checkbox>同时清理文件撤销记录</Checkbox>
                      </Form.Item>
                      <Form.Item
                        noStyle
                        shouldUpdate={(prev, cur) =>
                          prev.include_snapshots !== cur.include_snapshots
                        }
                      >
                        {({ getFieldValue }) =>
                          getFieldValue('include_snapshots') ? (
                            <Form.Item
                              name="only_rolled_back_snapshots"
                              valuePropName="checked"
                              style={{ marginLeft: 24 }}
                            >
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
                ),
              },
            ]}
          />
        </Card>
      )}

      {hasUnsaved && (
        <div className="sticky-save-bar">
          <span className="text-13 fw-500 text-primary">
            有未保存的配置改动（
            {[accountDirty && '账号与密码', netDirty && '服务地址'].filter(Boolean).join('、')}）
          </span>
          <Space size={8}>
            <Button onClick={load} disabled={savingAll}>
              放弃
            </Button>
            <Button
              type="primary"
              icon={<SaveOutlined />}
              loading={savingAll}
              onClick={handleSaveChanges}
            >
              保存更改
            </Button>
          </Space>
        </div>
      )}
    </div>
  );
};
