import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import {
  ArrowsPointingInIcon,
  ArrowsPointingOutIcon,
  ChevronDoubleLeftIcon,
  ChevronDoubleRightIcon,
  MinusIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauri } from '../api/client';

/** 无边框窗口没有系统按钮，关闭/最小化/最大化都要自己画。 */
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
    <Stack className="window-controls" direction="horizontal" gap={0.5} vAlign="center">
      <Button
        label="最小化"
        isIconOnly
        size="sm"
        variant="ghost"
        tooltip="最小化"
        icon={<Icon icon={MinusIcon} size="xsm" color="inherit" />}
        onClick={() => void appWindow.minimize()}
      />
      <Button
        label={isMaximized ? '还原' : '最大化'}
        isIconOnly
        size="sm"
        variant="ghost"
        tooltip={isMaximized ? '还原' : '最大化'}
        icon={
          <Icon
            icon={isMaximized ? ArrowsPointingInIcon : ArrowsPointingOutIcon}
            size="xsm"
            color="inherit"
          />
        }
        onClick={() => void appWindow.toggleMaximize()}
      />
      <Button
        label="关闭窗口"
        isIconOnly
        size="sm"
        variant="ghost"
        tooltip="关闭窗口"
        icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
        onClick={() => void appWindow.close()}
      />
    </Stack>
  );
}

export function Topbar({
  pageLabel,
  bookTitle,
  hasBook,
  hasChapter,
  isListCollapsed,
  onToggleList,
  onCreateChapter,
  onOpenChapterMenu,
}: {
  pageLabel: string;
  bookTitle: string | null;
  hasBook: boolean;
  hasChapter: boolean;
  isListCollapsed: boolean;
  onToggleList: () => void;
  onCreateChapter: () => void;
  onOpenChapterMenu: () => void;
}) {
  const listLabel = isListCollapsed ? '展开列表' : '收起列表';

  return (
    <header className="topbar" data-tauri-drag-region>
      <Button
        label={listLabel}
        isIconOnly
        size="sm"
        variant="ghost"
        tooltip={listLabel}
        icon={
          <Icon
            icon={isListCollapsed ? ChevronDoubleRightIcon : ChevronDoubleLeftIcon}
            size="xsm"
            color="inherit"
          />
        }
        onClick={onToggleList}
      />
      <Stack direction="horizontal" gap={2} vAlign="center" data-tauri-drag-region>
        <Text type="label">{pageLabel}</Text>
        <Text type="supporting" color="secondary">
          ·
        </Text>
        <Text type="supporting" color="secondary">
          {bookTitle ?? '未选书'}
        </Text>
      </Stack>
      <Stack className="topbar-actions" direction="horizontal" gap={1.5}>
        {hasBook ? (
          <Button
            label="新建章节"
            size="sm"
            variant="primary"
            onClick={onCreateChapter}
          />
        ) : null}
        {hasBook && hasChapter ? (
          <Button
            label="本章 ⋯"
            size="sm"
            variant="ghost"
            onClick={onOpenChapterMenu}
          />
        ) : null}
        <WindowControls />
      </Stack>
    </header>
  );
}
