import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { Bot } from 'lucide-react';
import {
  ArrowsPointingInIcon,
  ChevronDownIcon,
  MinusIcon,
  PlusIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauri } from '../api/client';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useUiStore } from '../stores/uiStore';

/** fac-data 同款红绿灯：彩色圆点，悬停浮现符号（关/最小化/最大化）。 */
function WindowControls() {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    if (!isTauri) return;
    const appWindow = getCurrentWindow();
    const sync = () => {
      appWindow.isMaximized().then(setIsMaximized).catch(() => {});
    };
    sync();
    const unlisten = appWindow.onResized(sync);
    return () => {
      void unlisten.then((off) => off());
    };
  }, []);

  if (!isTauri) return null;

  const appWindow = getCurrentWindow();

  return (
    <Stack className="traffic" direction="horizontal" gap={1.5} vAlign="center">
      <button
        type="button"
        className="traffic-dot traffic-close"
        aria-label="关闭窗口"
        onClick={() => void appWindow.close()}>
        <Icon icon={XMarkIcon} size="xsm" color="inherit" />
      </button>
      <button
        type="button"
        className="traffic-dot traffic-min"
        aria-label="最小化"
        onClick={() => void appWindow.minimize()}>
        <Icon icon={MinusIcon} size="xsm" color="inherit" />
      </button>
      <button
        type="button"
        className="traffic-dot traffic-max"
        aria-label={isMaximized ? '还原' : '最大化'}
        onClick={() => void appWindow.toggleMaximize()}>
        <Icon
          icon={isMaximized ? ArrowsPointingInIcon : PlusIcon}
          size="xsm"
          color="inherit"
        />
      </button>
    </Stack>
  );
}

export function Topbar() {
  const book = useWorkspaceStore(selectSelectedBook);
  const isBookDropOpen = useUiStore((state) => state.isBookDropOpen);
  const toggleBookDrop = useUiStore((state) => state.toggleBookDrop);
  const isChatOpen = useUiStore((state) => state.isChatOpen);
  const toggleChat = useUiStore((state) => state.toggleChat);

  return (
    <header className="topbar" data-tauri-drag-region>
      <Stack direction="horizontal" gap={3} vAlign="center" data-tauri-drag-region>
        <WindowControls />
        <span className="topbar-sep" aria-hidden />
        <button
          type="button"
          className="topbar-book"
          aria-expanded={isBookDropOpen}
          onClick={toggleBookDrop}>
          {book ? (
            <span className="topbar-book-avatar" aria-hidden>
              {book.title.slice(0, 1)}
            </span>
          ) : null}
          <span className="topbar-book-title">{book ? book.title : '选书'}</span>
          <Icon icon={ChevronDownIcon} size="xsm" color="inherit" />
        </button>
        <span className="topbar-sep" aria-hidden />
        <Button
          className={`topbar-chat${isChatOpen ? ' is-active' : ''}`}
          label="对话"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="对话"
          aria-expanded={isChatOpen}
          icon={<Icon icon={Bot} size="xsm" color="inherit" />}
          onClick={toggleChat}
        />
      </Stack>
    </header>
  );
}
