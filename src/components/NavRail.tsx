import { NavLink } from 'react-router';
import { Icon } from '@astryxdesign/core/Icon';
import {
  BookOpenIcon,
  ChartBarIcon,
  Cog6ToothIcon,
  MoonIcon,
  Squares2X2Icon,
  SunIcon,
} from '@heroicons/react/24/outline';
import { useUiStore } from '../stores/uiStore';

const TOP_ITEMS: { to: string; label: string; icon: typeof Squares2X2Icon }[] = [
  { to: '/workbench', label: '工作台', icon: Squares2X2Icon },
  { to: '/codex', label: '设定集', icon: BookOpenIcon },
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

/** 右侧深色导航轨：主导航 + 底部设置与深浅色切换；选书入口在顶栏。 */
export function NavRail() {
  return (
    <nav className="rail" aria-label="主导航" data-tauri-drag-region>
      {TOP_ITEMS.map((item) => (
        <RailLink key={item.to} to={item.to} label={item.label} icon={item.icon} />
      ))}

      <div className="rail-spacer" />
      <div className="rail-sep" />

      <RailLink to="/settings" label="设置" icon={Cog6ToothIcon} />
      <RailThemeToggle />
    </nav>
  );
}
