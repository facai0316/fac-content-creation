import { StrictMode, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import { setTheme } from '@tauri-apps/api/app';
import { Theme } from '@astryxdesign/core/theme';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { themes } from './astryx-themes';
import { useUiStore } from './stores/uiStore';
import App from './App';
import './app.css';
import './styles/semi-tokens.css';

/** 外观模式走 uiStore（appbar 按钮/设置页都能切），root Theme 同步 data-theme。 */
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
      <LayerProvider>
        <App />
      </LayerProvider>
    </Theme>
  );
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Root />
  </StrictMode>,
);
