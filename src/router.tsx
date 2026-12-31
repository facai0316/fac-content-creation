import { Navigate, createHashRouter } from 'react-router';
import { AppShell } from './layout/AppShell';
import { WorkbenchPage } from './pages/WorkbenchPage';
import { DraftsPage } from './pages/DraftsPage';
import { CodexPage } from './pages/CodexPage';
import { SettingsPage } from './pages/SettingsPage';
import { SyncPage } from './pages/SyncPage';
import { PlaceholderPage } from './pages/PlaceholderPage';

/**
 * Tauri 桌面端用 hash 路由（不依赖服务端路径）。
 * AppShell 是所有页面的共同布局壳；label 供顶栏与导航读取。
 */
export const router = createHashRouter([
  { path: '/', element: <Navigate to="/workbench" replace /> },
  {
    element: <AppShell />,
    children: [
      { path: 'workbench', handle: { label: '工作台' }, element: <WorkbenchPage /> },
      { path: 'drafts', handle: { label: '草稿' }, element: <DraftsPage /> },
      { path: 'codex', handle: { label: '设定集' }, element: <CodexPage /> },
      { path: 'ops', handle: { label: '运营 & 数据' }, element: <PlaceholderPage /> },
      { path: 'sync', handle: { label: '数据同步' }, element: <SyncPage /> },
      { path: 'settings', handle: { label: '设置' }, element: <SettingsPage /> },
      { path: '*', element: <Navigate to="/workbench" replace /> },
    ],
  },
]);
