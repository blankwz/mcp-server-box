import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const rawApiTarget = process.env.MCPBOX_API;
const apiTarget =
  rawApiTarget && rawApiTarget.trim().length > 0
    ? rawApiTarget.trim()
    : 'http://127.0.0.1:18787';

export default defineConfig({
  base: '/',
  plugins: [react()],
  server: {
    proxy: {
      '/api': {
        target: apiTarget,
        changeOrigin: true,
        ws: true,
      },
      '/_magpie': {
        target: apiTarget,
        changeOrigin: true,
      },
    },
  },
  esbuild: {
    drop: ['debugger'],
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes('node_modules')) return undefined;
          if (id.includes('react-dom') || id.includes('/react/') || id.includes('\\react\\')) {
            return 'react-vendor';
          }
          if (id.includes('@ant-design/icons-svg')) {
            return 'antd-icons-svg';
          }
          if (id.includes('antd') || id.includes('@ant-design') || id.includes('rc-') || id.includes('@rc-component')) {
            return 'antd-vendor';
          }
          return undefined;
        },
      },
    },
  },
});
