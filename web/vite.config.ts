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
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
});
