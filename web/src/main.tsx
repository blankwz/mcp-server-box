import React from 'react';
import ReactDOM from 'react-dom/client';
import { ConfigProvider } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import App from './App';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ConfigProvider
      locale={zhCN}
      theme={{
        token: {
          colorPrimary: '#1677ff',
          borderRadius: 8,
          colorBgLayout: '#f5f7fa',
          fontFamily:
            "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, 'PingFang SC', 'Microsoft YaHei', sans-serif",
        },
        components: {
          Card: {
            borderRadiusLG: 10,
            boxShadowTertiary: '0 1px 3px rgba(15, 23, 42, 0.05)',
          },
          Table: {
            headerBg: '#fafafa',
          },
        },
      }}
    >
      <App />
    </ConfigProvider>
  </React.StrictMode>
);
