import React from 'react';
import { Button, Form, Input, Space, Tag, Tooltip, Typography, message } from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  LockOutlined,
  SafetyCertificateOutlined,
  UserOutlined,
} from '@ant-design/icons';

interface AuthScreenProps {
  mode: 'setup' | 'login';
  defaultUsername: string;
  version?: string;
  loading: boolean;
  onSetup: (vals: { username: string; password: string; confirm_password: string }) => void;
  onLogin: (vals: { username?: string; password: string; totp_code?: string }) => void;
}

const RESET_CMD = 'mcp-server-box reset-password';

const BRAND_POINTS = [
  '工作空间级路径边界与 RO / RW 权限隔离',
  '细粒度工具白名单、只读/写入实时热切换与一键熔断',
  '全链路工具调用审计与文件写入快照一键回滚',
];

export const AuthScreen: React.FC<AuthScreenProps> = ({
  mode,
  defaultUsername,
  version,
  loading,
  onSetup,
  onLogin,
}) => {
  const handleCopyReset = async () => {
    try {
      await navigator.clipboard.writeText(RESET_CMD);
      message.success('已复制重置命令');
    } catch {
      message.error('复制失败，请手动复制');
    }
  };

  return (
    <div className="login-shell">
      <div className="login-brand">
        <div>
          <Space size={10} align="center">
            <div
              className="console-sider-logo"
              style={{ background: '#ffffff', color: '#000000' }}
            >
              ◆
            </div>
            <span
              className="text-16 fw-600"
              style={{ color: '#ffffff', fontFamily: 'var(--font-display)' }}
            >
              mcp-server-box
            </span>
            {version && (
              <Tag
                style={{
                  marginInlineEnd: 0,
                  background: 'rgba(41, 151, 255, 0.16)',
                  color: '#2997ff',
                  fontFamily: 'var(--font-mono)',
                  fontSize: 12,
                  fontWeight: 600,
                }}
              >
                v{version}
              </Tag>
            )}
          </Space>
          <div style={{ marginTop: 64 }}>
            <div
              style={{
                fontFamily: 'var(--font-display)',
                fontSize: 40,
                fontWeight: 600,
                lineHeight: 1.1,
                letterSpacing: '-0.28px',
                color: '#ffffff',
                marginBottom: 16,
              }}
            >
              开发者安全受控 HTTP MCP 控制台
            </div>
            <div
              style={{
                fontSize: 17,
                lineHeight: 1.47,
                letterSpacing: '-0.374px',
                color: '#cccccc',
                maxWidth: 440,
              }}
            >
              为本地与远程 AI 客户端提供可控的工作空间访问、策略治理与全量操作审计。
            </div>
          </div>

          <div style={{ marginTop: 40, display: 'flex', flexDirection: 'column', gap: 16 }}>
            {BRAND_POINTS.map((point) => (
              <div key={point} style={{ display: 'flex', alignItems: 'flex-start', gap: 12 }}>
                <CheckCircleOutlined style={{ marginTop: 4, color: '#2997ff' }} />
                <span style={{ fontSize: 14, lineHeight: 1.43, color: '#cccccc' }}>
                  {point}
                </span>
              </div>
            ))}
          </div>
        </div>

        <div className="text-12" style={{ color: '#7a7a7a' }}>
          <Space size={8}>
            <SafetyCertificateOutlined />
            <span>本地优先 · 零外部依赖 · 凭证隔离</span>
          </Space>
        </div>
      </div>

      <div className="login-form-pane">
        <div className="login-form-box">
          {mode === 'setup' ? (
            <>
              <div style={{ marginBottom: 24 }}>
                <Tag color="geekblue" style={{ marginBottom: 8 }}>
                  首次启动初始化
                </Tag>
                <Typography.Title level={4} style={{ margin: '0 0 4px' }}>
                  设置管理员账号与密码
                </Typography.Title>
                <div className="text-13 text-secondary">
                  这是管理本机 MCP Box 的密码，不是给 AI 用的
                </div>
              </div>
              <Form
                layout="vertical"
                initialValues={{ username: defaultUsername || 'admin' }}
                onFinish={onSetup}
              >
                <Form.Item
                  name="username"
                  label="管理员账号"
                  extra={<span className="text-12 text-secondary">可自由修改，用于登录管理控制台</span>}
                  rules={[{ required: true, message: '请输入管理员账号' }]}
                >
                  <Input prefix={<UserOutlined />} placeholder="例如 admin 或你的用户名" size="large" />
                </Form.Item>
                <Form.Item
                  name="password"
                  label="管理员密码"
                  extra={<span className="text-12 text-secondary">长度至少 6 位</span>}
                  rules={[
                    { required: true, message: '请设置管理员密码' },
                    { min: 6, message: '密码长度至少 6 位' },
                  ]}
                >
                  <Input.Password
                    prefix={<LockOutlined />}
                    placeholder="输入新密码"
                    size="large"
                    autoFocus
                  />
                </Form.Item>
                <Form.Item
                  name="confirm_password"
                  label="确认密码"
                  rules={[{ required: true, message: '请再次输入密码确认' }]}
                >
                  <Input.Password
                    prefix={<LockOutlined />}
                    placeholder="再次输入新密码"
                    size="large"
                  />
                </Form.Item>
                <Button type="primary" htmlType="submit" size="large" block loading={loading}>
                  完成设置并进入控制台
                </Button>
              </Form>
            </>
          ) : (
            <>
              <div style={{ marginBottom: 24 }}>
                <Typography.Title level={4} style={{ margin: '0 0 4px' }}>
                  登录控制台
                </Typography.Title>
                <div className="text-13 text-secondary">
                  使用管理员账号进入 mcp-server-box
                </div>
              </div>
              <Form
                layout="vertical"
                initialValues={{ username: defaultUsername || 'admin' }}
                onFinish={onLogin}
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
                  label="管理员密码"
                  extra={<span className="text-12 text-secondary">与 MCP Bearer Token 隔离</span>}
                  rules={[{ required: true, message: '请输入管理员密码' }]}
                >
                  <Input.Password
                    prefix={<LockOutlined />}
                    placeholder="输入管理员密码"
                    size="large"
                    autoFocus
                  />
                </Form.Item>
                <Form.Item
                  name="totp_code"
                  label="双因素动态码（如已开启 2FA）"
                >
                  <Input
                    prefix={<SafetyCertificateOutlined />}
                    placeholder="未开启 2FA 可留空；开启后填 6 位验证码"
                    size="large"
                    maxLength={8}
                  />
                </Form.Item>
                <Button type="primary" htmlType="submit" size="large" block loading={loading}>
                  登录控制台
                </Button>
              </Form>

              <div className="surface-subtle" style={{ marginTop: 24 }}>
                <div className="text-12 text-secondary" style={{ marginBottom: 8 }}>
                  忘记密码？在终端运行以下命令重置：
                </div>
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                  }}
                >
                  <code className="font-mono text-12 text-primary">{RESET_CMD}</code>
                  <Tooltip title="复制命令">
                    <Button
                      type="text"
                      size="small"
                      icon={<CopyOutlined />}
                      onClick={handleCopyReset}
                    />
                  </Tooltip>
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
