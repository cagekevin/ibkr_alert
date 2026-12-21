import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: {
      // 开发时把 /api 代理到 Rust 展示服务，避免跨域
      '/api': 'http://127.0.0.1:8766',
    },
  },
});
