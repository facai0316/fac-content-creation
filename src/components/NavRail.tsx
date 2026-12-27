import { NavLink } from 'react-router';
import { Icon } from '@astryxdesign/core/Icon';
import { Bot } from 'lucide-react';
import {
  ChartBarIcon,
  Cog6ToothIcon,
  LightBulbIcon,
  MoonIcon,
  Squares2X2Icon,
  SunIcon,
  SwatchIcon,
} from '@heroicons/react/24/outline';
import { useUiStore } from '../stores/uiStore';

const TOP_ITEMS: { to: string; label: string; icon: typeof Squares2X2Icon }[] = [
  { to: '/workbench', label: '工作台', icon: Squares2X2Icon },
  { to: '/drafts', label: '草稿', icon: LightBulbIcon },
  { to: '/codex', label: '设定集', icon: SwatchIcon },
  { to: '/ops', label: '运营&数据', icon: ChartBarIcon },
];

function RailLink({
  to,
  label,
  icon,
}: {
  to: string;
  label: string;
  icon: typeof Squares2X2Icon;
}) {
  return (
    <NavLink
      to={to}
      className={({ isActive }) => `rail-item${isActive ? ' is-current' : ''}`}
      data-label={label}
      title={label}
      aria-label={label}>
      <Icon icon={icon} size="sm" color="inherit" />
    </NavLink>
  );
}

/** 深浅色切换：亮色时显示月亮（点了去暗色），暗色时显示太阳。 */
function RailThemeToggle() {
  const mode = useUiStore((state) => state.themeMode);
  const label = mode === 'dark' ? '切换到浅色' : '切换到深色';
  return (
    <button
      type="button"
      className="rail-item"
      data-label={label}
      title={label}
      aria-label={label}
      onClick={() => useUiStore.getState().toggleThemeMode()}>
      <Icon icon={mode === 'dark' ? SunIcon : MoonIcon} size="sm" color="inherit" />
    </button>
  );
}

/** 对话栏开合：栏展开时保持选中态。 */
function RailChatToggle() {
  const isOpen = useUiStore((state) => state.isChatOpen);
  const label = isOpen ? '收起对话栏' : '展开对话栏';
  return (
    <button
      type="button"
      className={`rail-item${isOpen ? ' is-current' : ''}`}
      data-label={label}
      title={label}
      aria-label={label}
      aria-expanded={isOpen}
      onClick={() => useUiStore.getState().toggleChat()}>
      <Icon icon={Bot} size="sm" color="inherit" />
    </button>
  );
}

/** 右侧深色导航轨：主导航 + 底部对话开合、设置与深浅色切换；选书入口在顶栏。 */
export function NavRail() {
  return (
    <nav className="rail" aria-label="主导航" data-tauri-drag-region>
      {TOP_ITEMS.map((item) => (
        <RailLink key={item.to} to={item.to} label={item.label} icon={item.icon} />
      ))}

      <div className="rail-spacer" />

      <RailChatToggle />
      <div className="rail-sep" />

      <RailLink to="/settings" label="设置" icon={Cog6ToothIcon} />
      <RailThemeToggle />
    </nav>
  );
}
