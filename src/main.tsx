import { StrictMode, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import { setTheme } from '@tauri-apps/api/app';
import { Theme } from '@astryxdesign/core/theme';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { themes } from './astryx-themes';
import { migrateLegacyStorage } from './bootstrap/migrateLegacy';
import { useUiStore } from './stores/uiStore';
import App from './App';
import './app.css';
import './styles/semi-tokens.css';

/** 外观模式走 uiStore（appbar 按钮/设置页都能切），root Theme 同步 data-theme。 */
// eslint-disable-next-line react/only-export-components -- 入口文件不参与 HMR 边界
function Root() {
  const mode = useUiStore((state) => state.themeMode);

  // 毛玻璃底板由原生窗口的 underWindowBackground 提供，跟随的是系统外观；
  // 切换页面主题时同步设置原生窗口 appearance，底板才会跟着切。
  useEffect(() => {
    void setTheme(mode).catch(() => {
      // 浏览器 dev 环境没有 Tauri IPC，忽略。
    });
  }, [mode]);

  return (
    <Theme theme={themes.studio} mode={mode}>
      {/* Toast 顶部居中：position 只有四角可选，顶端落 topStart，
          水平居中由 app.css 覆盖视口的 align-items 实现。 */}
      <LayerProvider toast={{ position: 'topStart' }}>
        <App />
      </LayerProvider>
    </Theme>
  );
}

// 先跑一次性迁移（旧 localStorage 对话与偏好 → SQLite，幂等，失败不阻塞），
// 再恢复主题偏好，最后渲染：保证各 store 挂载读偏好时数据已就位。
void (async () => {
  await migrateLegacyStorage().catch(() => {
    // 迁移失败下次启动重试
  });
  await useUiStore.getState().initTheme().catch(() => {});
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
})();