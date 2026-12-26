import { useEffect, useState } from 'react';
import { Button, Form, Input } from 'antd';
import {
  CheckCircleOutlined,
  LockOutlined,
  SafetyCertificateOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { Banner, CopyText, StatusChip } from './ui';
import styles from './AuthScreen.module.css';

export interface AuthScreenProps {
  mode: 'setup' | 'login';
  defaultUsername: string;
  version?: string;
  loading: boolean;
  errorMessage?: string | null;
  lockoutUntil?: number | null;
  onSetup: (vals: { username: string; password: string; confirm_password: string }) => void;
  onLogin: (vals: { username?: string; password: string; totp_code?: string }) => void;
}

const RESET_CMD = 'mcp-server-box reset-password';

const BRAND_POINTS = [
  'AI 只能访问你允许的文件夹',
  '每个操作都有记录',
  '改错了一键撤销',
];

export function AuthScreen({
  mode,
  defaultUsername,
  version,
  loading,
  errorMessage,
  lockoutUntil,
  onSetup,
  onLogin,
}: AuthScreenProps) {
  const [capsLockOn, setCapsLockOn] = useState(false);
  const [remainingSecs, setRemainingSecs] = useState(0);
  const [shakeTick, setShakeTick] = useState(0);

  useEffect(() => {
    if (errorMessage) {
      setShakeTick((n) => n + 1);
    }
  }, [errorMessage]);

  useEffect(() => {
    if (!lockoutUntil) {
      setRemainingSecs(0);
      return;
    }
    let id: number | null = null;
    const tick = () => {
      const rem = Math.max(0, Math.ceil((lockoutUntil - Date.now()) / 1000));
      setRemainingSecs(rem);
      if (rem === 0 && id !== null) {
        window.clearInterval(id);
        id = null;
      }
    };
    tick();
    if (lockoutUntil > Date.now()) {
      id = window.setInterval(tick, 1000);
    }
    return () => {
      if (id !== null) window.clearInterval(id);
    };
  }, [lockoutUntil]);

  const handlePasswordKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (typeof e.getModifierState === 'function') {
      setCapsLockOn(e.getModifierState('CapsLock'));
    }
  };

  return (
    <div className={styles.shell}>
      <div className={styles.brandPane}>
        <div className={styles.brandTop}>
          <div className={styles.brandHeader}>
            <span className={styles.brandLogo}>◆</span>
            <span className={styles.brandName}>MCP Box</span>
            {version && <span className={styles.versionChip}>v{version}</span>}
          </div>

          <div className={styles.heroBlock}>
            <h1 className={styles.heroTitle}>安静、可控的本机 AI 接入控制台</h1>
            <p className={styles.heroSubtitle}>
              把 Claude Code、Cursor、Gemini 等 AI 应用安全连接到你的项目目录，权限、记录与回退随时由你掌控。
            </p>

            <div className={styles.pointList}>
              {BRAND_POINTS.map((point) => (
                <div key={point} className={styles.pointRow}>
                  <CheckCircleOutlined className={styles.pointIcon} />
                  <span className={styles.pointText}>{point}</span>
                </div>
              ))}
            </div>
          </div>
        </div>

        <div className={styles.brandFoot}>
          <SafetyCertificateOutlined />
          <span>本地运行 · 零外部依赖 · 数据保存在本机</span>
        </div>
      </div>

      <div className={styles.formPane}>
        <div
          key={shakeTick > 0 ? `err-${shakeTick}` : 'idle'}
          className={shakeTick > 0 ? `${styles.formBox} ${styles.formBoxShake}` : styles.formBox}
        >
          <div className={styles.mobileBrand}>
            <span className={styles.brandLogo}>◆</span>
            <span className={styles.mobileBrandName}>MCP Box</span>
            {version && <StatusChip tone="neutral">v{version}</StatusChip>}
          </div>

          {remainingSecs > 0 ? (
            <Banner tone="danger">
              {`登录失败次数过多，IP 已临时锁定，请 ${remainingSecs} 秒后重试。`}
            </Banner>
          ) : errorMessage ? (
            <Banner tone="danger">{errorMessage}</Banner>
          ) : null}

          {capsLockOn && (
            <Banner tone="warning">
              检测到 Caps Lock（大写锁定）已开启，请注意密码大小写。
            </Banner>
          )}

          {mode === 'setup' ? (
            <>
              <div className={styles.formHead}>
                <div>
                  <StatusChip tone="accent">首次启动初始化</StatusChip>
                </div>
                <h2 className="mb-title">设置管理员账号与密码</h2>
                <p className="mb-text-sm mb-muted">
                  这是管理本机 MCP Box 的密码，不是给 AI 用的
                </p>
              </div>

              <Form
                layout="vertical"
                initialValues={{ username: defaultUsername || 'admin' }}
                onFinish={onSetup}
              >
                <Form.Item
                  name="username"
                  label="管理员账号"
                  extra={<span className="mb-text-xs mb-muted">用于登录本机管理控制台</span>}
                  rules={[{ required: true, message: '请输入管理员账号' }]}
                >
                  <Input
                    prefix={<UserOutlined className="mb-tertiary" />}
                    placeholder="例如 admin"
                    autoComplete="username"
                    size="large"
                  />
                </Form.Item>
                <Form.Item
                  name="password"
                  label="管理员密码"
                  extra={<span className="mb-text-xs mb-muted">长度至少 6 位</span>}
                  rules={[
                    { required: true, message: '请设置管理员密码' },
                    { min: 6, message: '密码长度至少 6 位' },
                  ]}
                >
                  <Input.Password
                    prefix={<LockOutlined className="mb-tertiary" />}
                    placeholder="输入新密码"
                    autoComplete="new-password"
                    size="large"
                    autoFocus
                    onKeyUp={handlePasswordKey}
                    onKeyDown={handlePasswordKey}
                  />
                </Form.Item>
                <Form.Item
                  name="confirm_password"
                  label="确认密码"
                  dependencies={['password']}
                  rules={[
                    { required: true, message: '请再次输入密码确认' },
                    ({ getFieldValue }) => ({
                      validator(_, value) {
                        if (!value || getFieldValue('password') === value) {
                          return Promise.resolve();
                        }
                        return Promise.reject(new Error('两次输入的密码不一致'));
                      },
                    }),
                  ]}
                >
                  <Input.Password
                    prefix={<LockOutlined className="mb-tertiary" />}
                    placeholder="再次输入新密码"
                    autoComplete="new-password"
                    size="large"
                    onKeyUp={handlePasswordKey}
                    onKeyDown={handlePasswordKey}
                  />
                </Form.Item>
                <Button type="primary" htmlType="submit" size="large" block loading={loading}>
                  完成设置并进入控制台
                </Button>
              </Form>
            </>
          ) : (
            <>
              <div className={styles.formHead}>
                <h2 className="mb-title">登录控制台</h2>
                <p className="mb-text-sm mb-muted">使用本机管理员账号进入 MCP Box</p>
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
                  <Input
                    prefix={<UserOutlined className="mb-tertiary" />}
                    placeholder="输入管理员账号"
                    autoComplete="username"
                    size="large"
                  />
                </Form.Item>
                <Form.Item
                  name="password"
                  label="管理员密码"
                  rules={[{ required: true, message: '请输入管理员密码' }]}
                >
                  <Input.Password
                    prefix={<LockOutlined className="mb-tertiary" />}
                    placeholder="输入管理员密码"
                    autoComplete="current-password"
                    size="large"
                    autoFocus
                    onKeyUp={handlePasswordKey}
                    onKeyDown={handlePasswordKey}
                  />
                </Form.Item>
                <Form.Item name="totp_code" label="两步验证码（如已开启）">
                  <Input
                    prefix={<SafetyCertificateOutlined className="mb-tertiary" />}
                    placeholder="未开启可留空；开启后填 6 位验证码"
                    autoComplete="one-time-code"
                    inputMode="numeric"
                    size="large"
                    maxLength={8}
                  />
                </Form.Item>
                <Button
                  type="primary"
                  htmlType="submit"
                  size="large"
                  block
                  loading={loading}
                  disabled={remainingSecs > 0}
                >
                  {remainingSecs > 0 ? `请等待 ${remainingSecs} 秒后重试` : '登录控制台'}
                </Button>
              </Form>

              <div className={styles.resetBox}>
                <span className="mb-text-xs mb-muted">忘记密码？在终端运行以下命令重置：</span>
                <CopyText text={RESET_CMD} />
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
