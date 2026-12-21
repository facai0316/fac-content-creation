import { Icon } from '@astryxdesign/core/Icon';
import {
  BookOpenIcon,
  ChartBarIcon,
  ClockIcon,
  Cog6ToothIcon,
  Squares2X2Icon,
} from '@heroicons/react/24/outline';

export type ViewKey = 'workbench' | 'codex' | 'versions' | 'ops' | 'settings';

const TOP_ITEMS: { key: ViewKey; label: string; icon: typeof Squares2X2Icon }[] = [
  { key: 'workbench', label: '工作台', icon: Squares2X2Icon },
  { key: 'codex', label: '设定集', icon: BookOpenIcon },
  { key: 'versions', label: '版本', icon: ClockIcon },
  { key: 'ops', label: '运营&数据', icon: ChartBarIcon },
];

function RailButton({
  label,
  icon,
  isCurrent,
  onClick,
}: {
  label: string;
  icon: typeof Squares2X2Icon;
  isCurrent: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`rail-item${isCurrent ? ' is-current' : ''}`}
      data-label={label}
      title={label}
      aria-label={label}
      aria-current={isCurrent ? 'page' : undefined}
      onClick={onClick}>
      <Icon icon={icon} size="sm" color="inherit" />
    </button>
  );
}

export function NavRail({
  current,
  isBookDropOpen,
  onNavigate,
  onToggleBookDrop,
}: {
  current: ViewKey;
  isBookDropOpen: boolean;
  onNavigate: (view: ViewKey) => void;
  onToggleBookDrop: () => void;
}) {
  return (
    <nav className="rail" aria-label="主导航" data-tauri-drag-region>
      <button
        type="button"
        className="rail-logo"
        aria-label="创作工作台"
        title="创作工作台"
        onClick={() => onNavigate('workbench')}>
        <svg width="30" height="30" viewBox="0 0 30 30" aria-hidden="true">
          <rect
            x="9.5"
            y="9.5"
            width="11"
            height="11"
            rx="1.4"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.4"
            transform="rotate(45 15 15)"
          />
          <rect
            x="13.6"
            y="13.6"
            width="2.8"
            height="2.8"
            rx="0.5"
            fill="currentColor"
            transform="rotate(45 15 15)"
          />
        </svg>
      </button>

      {TOP_ITEMS.map((item) => (
        <RailButton
          key={item.key}
          label={item.label}
          icon={item.icon}
          isCurrent={current === item.key}
          onClick={() => onNavigate(item.key)}
        />
      ))}

      <div className="rail-spacer" />
      <div className="rail-sep" />

      <RailButton
        label="设置"
        icon={Cog6ToothIcon}
        isCurrent={current === 'settings'}
        onClick={() => onNavigate('settings')}
      />

      <button
        type="button"
        className={`rail-book${isBookDropOpen ? ' is-open' : ''}`}
        data-label="选书"
        title="选书"
        aria-label="选书"
        aria-expanded={isBookDropOpen}
        onClick={onToggleBookDrop}>
        <svg className="diamond" viewBox="0 0 15 15" aria-hidden="true">
          <rect x="1.5" y="1.5" width="12" height="12" rx="2" fill="var(--color-current)" />
        </svg>
      </button>
    </nav>
  );
}
