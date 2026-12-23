import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import { Theme } from '@astryxdesign/core/theme';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { themes } from './astryx-themes';
import App from './App';
import './app.css';
import './styles/semi-tokens.css';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Theme theme={themes.studio} mode="system">
      <LayerProvider>
        <App />
      </LayerProvider>
    </Theme>
  </StrictMode>,
);
