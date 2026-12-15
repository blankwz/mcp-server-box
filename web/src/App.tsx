import React, { useEffect, useState } from 'react';
import {
  Button,
  Card,
  Form,
  Input,
  Layout,
  Menu,
  Popconfirm,
  Segmented,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  AuditOutlined,
  DashboardOutlined,
  FolderOutlined,
  KeyOutlined,
  LogoutOutlined,
  PoweroffOutlined,
  SettingOutlined,
  ToolOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { ServerStatus, apiFetch, getAdminToken, setAdminToken } from './api';
import { DashboardPage } from './pages/DashboardPage';
import { WorkspacesPage } from './pages/WorkspacesPage';
import { ToolsPage } from './pages/ToolsPage';
import { TokensPage } from './pages/TokensPage';
import { AuditPage } from './pages/AuditPage';
import { SettingsPage } from './pages/SettingsPage';

const { Header, Sider, Content } = Layout;

export default function App() {
  const [authed, setAuthed] = useState<boolean>(!!getAdminToken());
  const [authChecked, setAuthChecked] = useState<boolean>(false);
  const [needsSetup, setNeedsSetup] = useState<boolean>(false);
  const [defaultUsername, setDefaultUsername] = useState<string>('admin');
  const [page, setPage] = useState<string>('dashboard');
  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [loginLoading, setLoginLoading] = useState(false);

  const checkAuthStatus = async () => {
    try {
      const res = await fetch('/api/admin/auth-status');
      if (res.ok) {
        const data = await res.json();
        setNeedsSetup(!data.initialized);
        if (data.username) {
          setDefaultUsername(data.username);
        }
        if (!data.initialized) {
          setAdminToken(null);
          setAuthed(false);
        }
      }
    } catch {
      // ignore
    } finally {
      setAuthChecked(true);
    }
  };

  const loadStatus = async () => {
    try {
      const s = await apiFetch<ServerStatus>('/api/admin/status');
      setStatus(s);
    } catch (e: any) {
      if (e.message === 'UNAUTHORIZED') {
        setAuthed(false);
        checkAuthStatus();
      }
    }
  };

  useEffect(() => {
    checkAuthStatus();
  }, []);

  useEffect(() => {
    if (authed) {
      loadStatus();
    }
  }, [authed]);

  const handleInitialSetup = async (vals: {
    username: string;
    password: string;
    confirm_password: string;
  }) => {
    if (vals.password !== vals.confirm_password) {
      message.error('两次输入的密码不一致');
      return;
    }
    setLoginLoading(true);
    try {
      const res = await fetch('/api/admin/setup', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: vals.username, password: vals.password }),
      });
      const data = await res.json();
      if (!res.ok) {
        throw new Error(data.error || '初始化失败');
      }
      setAdminToken(data.token);
      setNeedsSetup(false);
      setDefaultUsername(data.username || vals.username);
      setAuthed(true);
      message.success('管理员账号已创建并登录！');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleLogin = async (vals: { username?: string; password: string }) => {
    setLoginLoading(true);
    try {
      const res = await fetch('/api/admin/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: vals.username, password: vals.password }),
      });
      const data = await res.json();
      if (!res.ok) {
        throw new Error(data.error || '登录失败');
      }
      setAdminToken(data.token);
      setAuthed(true);
      message.success('管理员登录成功');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleModeChange = async (mode: 'readonly' | 'readwrite') => {
    try {
      await apiFetch('/api/admin/mode', {
        method: 'PUT',
        body: JSON.stringify({ mode }),
      });
      message.success(
        mode === 'readonly'
          ? '已切换至【只读排查模式】（拦截写入与命令）'
          : '已切换至【开发写入模式】（无需重连，AI 可立即使用写入与命令工具）'
      );
      loadStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleKillSwitch = async () => {
    const next = !status?.kill_switch;
    try {
      const res = await apiFetch<{ kill_switch: boolean; killed_processes: number }>(
        '/api/admin/kill-switch',
        {
          method: 'POST',
          body: JSON.stringify({ enabled: next }),
        }
      );
      if (res.kill_switch) {
        message.error(`紧急熔断已开启！已强制终止 ${res.killed_processes} 个运行中进程`);
      } else {
        message.success('紧急熔断已解除，服务恢复接收请求');
      }
      loadStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  if (!authChecked) {
    return null;
  }

  if (needsSetup) {
    return (
      <div
        style={{
          display: 'flex',
          justifyContent: 'center',
          alignItems: 'center',
          minHeight: '100vh',
          background: 'linear-gradient(135deg, #f0f5ff 0%, #f5f7fa 50%, #f6ffed 100%)',
          padding: 16,
        }}
      >
        <Card
          style={{
            width: 420,
            borderRadius: 12,
            boxShadow: '0 8px 28px rgba(15, 23, 42, 0.08)',
          }}
        >
          <div style={{ textAlign: 'center', marginBottom: 20 }}>
            <Tag color="blue" style={{ marginBottom: 8 }}>
              首次启动初始化
            </Tag>
            <Typography.Title level={4} style={{ margin: '0 0 4px' }}>
              设置管理员账号与密码
            </Typography.Title>
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
              无默认随机密码，请自定义你专属的控制台登录账号与密码
            </Typography.Text>
          </div>
          <Form
            layout="vertical"
            initialValues={{ username: defaultUsername || 'admin' }}
            onFinish={handleInitialSetup}
          >
            <Form.Item
              name="username"
              label="管理员账号名称（可自由修改）"
              rules={[{ required: true, message: '请输入管理员账号' }]}
            >
              <Input prefix={<UserOutlined />} placeholder="例如 admin 或你的用户名" size="large" />
            </Form.Item>
            <Form.Item
              name="password"
              label="设置管理员密码（至少 6 位）"
              rules={[
                { required: true, message: '请设置管理员密码' },
                { min: 6, message: '密码长度至少 6 位' },
              ]}
            >
              <Input.Password placeholder="输入新密码（至少 6 位）" size="large" autoFocus />
            </Form.Item>
            <Form.Item
              name="confirm_password"
              label="确认管理员密码"
              rules={[{ required: true, message: '请再次输入密码确认' }]}
            >
              <Input.Password placeholder="再次输入新密码" size="large" />
            </Form.Item>
            <Button type="primary" htmlType="submit" size="large" block loading={loginLoading}>
              完成设置并进入控制台
            </Button>
          </Form>
        </Card>
      </div>
    );
  }

  if (!authed) {
    return (
      <div
        style={{
          display: 'flex',
          justifyContent: 'center',
          alignItems: 'center',
          minHeight: '100vh',
          background: 'linear-gradient(135deg, #f0f5ff 0%, #f5f7fa 50%, #f6ffed 100%)',
          padding: 16,
        }}
      >
        <Card
          style={{
            width: 400,
            borderRadius: 12,
            boxShadow: '0 8px 28px rgba(15, 23, 42, 0.08)',
          }}
        >
          <div style={{ textAlign: 'center', marginBottom: 20 }}>
            <Typography.Title level={4} style={{ margin: '0 0 4px' }}>
              mcp-server-box 管理控制台
            </Typography.Title>
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
              跨平台安全受控 HTTP MCP 服务端
            </Typography.Text>
          </div>
          <Form
            layout="vertical"
            initialValues={{ username: defaultUsername || 'admin' }}
            onFinish={handleLogin}
          >
            <Form.Item
              name="username"
              label="管理员账号"
              rules={[{ required: true, message: '请输入管理员账号' }]}
            >
              <Input prefix={<UserOutlined />} placeholder="输入管理员账号" size="large" />
            </Form.Item>
            <Form.Item
              name="password"
              label="管理员密码（与 MCP Bearer Token 隔离）"
              rules={[{ required: true, message: '请输入管理员密码' }]}
            >
              <Input.Password placeholder="输入管理员密码" size="large" autoFocus />
            </Form.Item>
            <Button type="primary" htmlType="submit" size="large" block loading={loginLoading}>
              登录控制台
            </Button>
            <div style={{ marginTop: 12, textAlign: 'center' }}>
              <Typography.Text type="secondary" style={{ fontSize: 11 }}>
                忘记密码可运行 <code>mcp-server-box reset-password</code> 重置
              </Typography.Text>
            </div>
          </Form>
        </Card>
      </div>
    );
  }

  return (
    <Layout style={{ minHeight: '100vh' }}>
      <Header
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          background: 'linear-gradient(90deg, #0b192c 0%, #102a4c 100%)',
          padding: '0 24px',
          boxShadow: '0 2px 8px rgba(0, 0, 0, 0.15)',
          zIndex: 10,
        }}
      >
        <Space size="middle">
          <Typography.Title level={4} style={{ color: '#fff', margin: 0, letterSpacing: 0.3 }}>
            mcp-server-box
          </Typography.Title>
          {status && (
            <Tag
              color={status.mode === 'readwrite' ? 'orange' : 'green'}
              style={{ borderRadius: 12, paddingInline: 10, fontWeight: 600 }}
            >
              {status.mode === 'readwrite' ? '开发写入模式' : '只读排查模式'}
            </Tag>
          )}
        </Space>

        <Space size="middle">
          {status && (
            <Tooltip
              title={
                status.mode === 'readwrite'
                  ? '当前为开发写入模式：允许 RW 工作空间写入与白名单命令；切换模式实时生效，AI 无需重连'
                  : '当前为只读排查模式：拦截一切写入与命令执行；切换为开发写入后 AI 可立即执行无需重连'
              }
            >
              <Segmented
                size="small"
                value={status.mode}
                onChange={(val) => handleModeChange(val as 'readonly' | 'readwrite')}
                options={[
                  { label: '只读排查', value: 'readonly' },
                  { label: '开发写入', value: 'readwrite' },
                ]}
                style={{
                  background: 'rgba(255,255,255,0.14)',
                  padding: 2,
                }}
              />
            </Tooltip>
          )}
          <Popconfirm
            title={
              status?.kill_switch
                ? '确认解除紧急熔断？解除后将重新接受 MCP 请求。'
                : '确认立即开启紧急熔断？将拒绝所有 MCP 请求并强杀全部运行中进程与持久终端！'
            }
            onConfirm={handleKillSwitch}
          >
            <Button
              type="primary"
              danger={!status?.kill_switch}
              icon={<PoweroffOutlined />}
              style={
                status?.kill_switch
                  ? { background: '#faad14', borderColor: '#faad14', color: '#000', fontWeight: 600 }
                  : { fontWeight: 600 }
              }
            >
              {status?.kill_switch ? '解除紧急熔断' : '紧急熔断 (KILL SWITCH)'}
            </Button>
          </Popconfirm>
          <Button
            ghost
            icon={<LogoutOutlined />}
            onClick={() => {
              setAdminToken(null);
              setAuthed(false);
            }}
          >
            退出
          </Button>
        </Space>
      </Header>

      <Layout>
        <Sider width={210} theme="light">
          <Menu
            mode="inline"
            selectedKeys={[page]}
            onClick={(e) => setPage(e.key)}
            style={{ height: '100%', borderRight: 0 }}
            items={[
              { key: 'dashboard', icon: <DashboardOutlined />, label: '控制台' },
              { key: 'workspaces', icon: <FolderOutlined />, label: '工作空间管理' },
              { key: 'tools', icon: <ToolOutlined />, label: '工具与安全策略' },
              { key: 'tokens', icon: <KeyOutlined />, label: '凭证与接入' },
              { key: 'audit', icon: <AuditOutlined />, label: '审计与快照回滚' },
              { key: 'settings', icon: <SettingOutlined />, label: '系统设置' },
            ]}
          />
        </Sider>
        <Content style={{ padding: 24 }}>
          {page === 'dashboard' && (
            <DashboardPage
              status={status}
              onRefreshStatus={loadStatus}
              onNavigate={(target) => setPage(target)}
            />
          )}
          {page === 'workspaces' && <WorkspacesPage />}
          {page === 'tools' && <ToolsPage />}
          {page === 'tokens' && <TokensPage />}
          {page === 'audit' && <AuditPage />}
          {page === 'settings' && (
            <SettingsPage
              onRefreshStatus={loadStatus}
              onRequireRelogin={() => {
                setAdminToken(null);
                setAuthed(false);
              }}
            />
          )}
        </Content>
      </Layout>
    </Layout>
  );
}
