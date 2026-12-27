import { useEffect } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Drawer, DrawerHeader } from '@astryxdesign/core/Drawer';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutFooter, Stack } from '@astryxdesign/core/Layout';
import { List, ListItem } from '@astryxdesign/core/List';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import {
  CheckCircleIcon,
  ExclamationCircleIcon,
  InboxIcon,
} from '@heroicons/react/24/outline';
import type { BackgroundTask } from '../api/types';
import { isTaskActive, useTaskStore } from '../stores/taskStore';
import { useUiStore } from '../stores/uiStore';

const STATUS_TEXT: Record<BackgroundTask['status'], string> = {
  queued: '排队中',
  running: '进行中',
  succeeded: '已完成',
  failed: '失败',
};

/** 结束时刻（本地时间，时分）；未结束显示「进行中」。 */
function finishedClock(task: BackgroundTask): string {
  if (!task.finishedAt) return STATUS_TEXT.running;
  const date = new Date(task.finishedAt);
  return Number.isNaN(date.getTime())
    ? ''
    : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

/** 状态图标：未结束转圈，成功打勾，失败感叹号。 */
function StatusIcon({ task }: { task: BackgroundTask }) {
  if (isTaskActive(task)) return <Spinner size="sm" aria-label={STATUS_TEXT[task.status]} />;
  return (
    <Icon
      icon={task.status === 'succeeded' ? CheckCircleIcon : ExclamationCircleIcon}
      size="sm"
      color={task.status === 'succeeded' ? 'success' : 'error'}
    />
  );
}

/** 每条任务的副文案：进行中显示阶段说明，结束后显示结果或失败原因。 */
function taskDetail(task: BackgroundTask): string {
  if (isTaskActive(task)) return task.message ?? STATUS_TEXT[task.status];
  return task.error ?? task.message ?? STATUS_TEXT[task.status];
}

/** 后台任务列表：导航栏底部消息图标点开的浮动卡片（样式见 app.css 的 .task-drawer），
    显示每个任务的进度、阶段与结果。标题栏带关闭按钮，Esc 也能关。 */
export function TaskDrawer() {
  const isOpen = useUiStore((state) => state.isTaskDrawerOpen);
  const close = useUiStore((state) => state.closeTaskDrawer);
  const tasks = useTaskStore((state) => state.tasks);
  const load = useTaskStore((state) => state.load);
  const clearFinished = useTaskStore((state) => state.clearFinished);
  const activeCount = tasks.filter(isTaskActive).length;
  const hasFinished = tasks.some((task) => !isTaskActive(task));

  useEffect(() => {
    if (isOpen) void load();
  }, [isOpen, load]);

  /* 点击卡片外的区域关闭（抽屉不带遮罩，页面保持可操作）。导航栏上的消息
     图标自己负责开合，不在这里处理，否则「点外关闭」会紧接着被它的点击重新打开。 */
  useEffect(() => {
    if (!isOpen) return;
    const onDocumentPointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (target?.closest('dialog.astryx-drawer') || target?.closest('.rail-task-toggle')) {
        return;
      }
      close();
    };
    document.addEventListener('pointerdown', onDocumentPointerDown);
    return () => document.removeEventListener('pointerdown', onDocumentPointerDown);
  }, [isOpen, close]);

  return (
    <Drawer
      isOpen={isOpen}
      onOpenChange={(next) => {
        if (!next) close();
      }}
      label="后台任务"
      side="end"
      width={380}
      hasScrim={false}>
      <Stack className="task-drawer">
        <Layout
          header={
            <DrawerHeader
              title="后台任务"
              subtitle={
                activeCount > 0
                  ? `${activeCount} 个任务进行中`
                  : tasks.length > 0
                    ? '没有进行中的任务'
                    : '设定提取等后台任务会显示在这里'
              }
              onOpenChange={(next) => {
                if (!next) close();
              }}
            />
          }
          footer={
            hasFinished ? (
              <LayoutFooter>
                <Stack direction="horizontal" justify="end">
                  <Button variant="ghost" size="sm" label="清除已结束" onClick={clearFinished} />
                </Stack>
              </LayoutFooter>
            ) : null
          }>
          <LayoutContent>
            {tasks.length === 0 ? (
              <EmptyState
                isCompact
                icon={<Icon icon={InboxIcon} size="lg" color="secondary" />}
                title="暂无后台任务"
              />
            ) : (
              <List density="compact" hasDividers>
                {tasks.map((task) => (
                  <ListItem
                    key={task.id}
                    label={task.label}
                    description={<Text type="supporting">{taskDetail(task)}</Text>}
                    startContent={<StatusIcon task={task} />}
                    endContent={<Text type="supporting">{finishedClock(task)}</Text>}
                  />
                ))}
              </List>
            )}
          </LayoutContent>
        </Layout>
      </Stack>
    </Drawer>
  );
}
