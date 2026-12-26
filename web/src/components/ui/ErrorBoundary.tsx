import React from 'react';
import { Button, message } from 'antd';
import { CopyOutlined, HomeOutlined, ReloadOutlined, WarningOutlined } from '@ant-design/icons';
import styles from './ui.module.css';

interface ErrorBoundaryProps {
  resetKey?: string;
  onGoHome?: () => void;
  children: React.ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  errorMessage: string;
}

export class ErrorBoundary extends React.Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { hasError: false, errorMessage: '' };

  static getDerivedStateFromError(err: unknown): ErrorBoundaryState {
    const msg = err instanceof Error ? err.message : String(err || '未知渲染错误');
    return { hasError: true, errorMessage: msg };
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.hasError && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ hasError: false, errorMessage: '' });
    }
  }

  handleRetry = () => {
    this.setState({ hasError: false, errorMessage: '' });
  };

  render() {
    if (!this.state.hasError) {
      return this.props.children;
    }
    const isChunkError = /loading chunk|dynamically imported module|failed to fetch/i.test(
      this.state.errorMessage
    );
    return (
      <div className={styles.errorBoundaryCard} role="alert">
        <div className={styles.errorBoundaryIcon}>
          <WarningOutlined />
        </div>
        <h3 className={styles.errorBoundaryTitle}>
          {isChunkError ? '页面资源已更新，请刷新加载' : '当前页面渲染遇到异常'}
        </h3>
        <p className={styles.errorBoundaryDesc}>
          {isChunkError
            ? '服务端可能刚完成升级，点击刷新即可获取最新界面。'
            : this.state.errorMessage}
        </p>
        <div className={styles.errorBoundaryActions}>
          <Button
            type="primary"
            icon={<ReloadOutlined />}
            onClick={() => (isChunkError ? window.location.reload() : this.handleRetry())}
          >
            {isChunkError ? '立即刷新' : '重试加载'}
          </Button>
          {!isChunkError && (
            <Button
              icon={<CopyOutlined />}
              onClick={() => {
                void navigator.clipboard?.writeText(this.state.errorMessage);
                message.success('已复制错误信息');
              }}
            >
              复制错误
            </Button>
          )}
          {this.props.onGoHome && (
            <Button
              icon={<HomeOutlined />}
              onClick={() => {
                this.setState({ hasError: false, errorMessage: '' });
                this.props.onGoHome?.();
              }}
            >
              返回首页
            </Button>
          )}
        </div>
      </div>
    );
  }
}
