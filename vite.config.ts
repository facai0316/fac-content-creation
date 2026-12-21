import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Tauri 期望固定端口；云端预览需要监听 0.0.0.0。
export default defineConfig({
  plugins: [react()],
  server: {
    host: '0.0.0.0',
    port: 5173,
    strictPort: true,
  },
  clearScreen: false,
});
