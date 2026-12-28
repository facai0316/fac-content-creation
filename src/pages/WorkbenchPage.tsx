import type { ReactNode } from 'react';
import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { PanelRight } from 'lucide-react';
import {
  BookOpenIcon,
  LinkIcon,
  PencilSquareIcon,
  PlusIcon,
} from '@heroicons/react/24/outline';
import {
  selectSelectedBook,
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { HeaderDivider } from '../components/HeaderDivider';
import { countWords, useEditorStore } from '../stores/editorStore';
import { useUiStore } from '../stores/uiStore';
import { useStyleStore } from '../stores/styleStore';
import { useProseRunStore, RUNNING_STATES } from '../stores/proseRunStore';
import { errorMessage } from '../api/client';
import { useToast } from '@astryxdesign/core/Toast';
import { ListPane } from '../layout/ListPane';
import { StatusBadge } from '../components/StatusBadge';
import { caretRect } from '../lib/caretRect';

function formatSavedAt(iso: string | null): string {
  if (!iso) return '已保存';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '已保存';
  return `已保存 ${String(date.getHours()).padStart(2, '0')}:${String(
    date.getMinutes(),
  ).padStart(2, '0')}`;
}

/** 「存为样章」：把编辑器选中片段存为本书样章（默认不启用，设定集的文风页签里开启）。 */
function SaveSampleButton({
  bookId,
  chapterId,
  onDone,
}: {
  bookId: string;
  chapterId: string;
  onDone: () => void;
}) {
  const showToast = useToast();
  const selection = useEditorStore((state) => state.selection);
  const saveSample = useStyleStore((state) => state.saveSample);

  if (!selection.trim()) return null;

  return (
    <Button
      label="存为样章"
      size="sm"
      tooltip="把选中片段存为文风样章"
      /* mousedown 不夺走正文焦点，与引用按钮一致。 */
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => {
        void saveSample(bookId, {
          text: selection.trim(),
          sourceChapterId: chapterId,
          active: false,
        })
          .then(() =>
            showToast({ body: '已存为样章，到「设定集」的文风页签启用', type: 'info', uniqueID: 'style-page' }),
          )
          .catch((err: unknown) =>
            showToast({ body: errorMessage(err), type: 'error', uniqueID: 'style-page' }),
          );
        onDone();
      }}
    />
  );
}

/* 引用浮层的横向钳制预留宽度：两个按钮 + 字数统计一行估算。 */
const QUOTE_POP_WIDTH = 240;
/* 引用浮层的垂直安全高度：行高之下要留出按钮自身高度。 */
const QUOTE_POP_SAFE = 48;

/** 空态卡片：图标 + 标题 + 说明 + 操作按钮（+ 可选提示）。 */
function EmptyCard({
  title,
  description,
  actions,
  hint,
}: {
  title: string;
  description: string;
  actions: ReactNode;
  hint?: string;
}) {
  return (
    <Stack className="empty-frame" hAlign="center" vAlign="center">
      <Stack className="empty-card" direction="vertical" gap={0}>
        <Stack className="empty-icon" hAlign="center" vAlign="center">
          <Icon icon={BookOpenIcon} size="md" color="secondary" />
        </Stack>
        <h3>{title}</h3>
        <p>{description}</p>
        <Stack className="empty-actions" direction="horizontal" gap={2} hAlign="center">
          {actions}
        </Stack>
        {hint ? (
          <Stack className="empty-hint">
            <Text type="supporting" color="secondary">
              {hint}
            </Text>
          </Stack>
        ) : null}
      </Stack>
    </Stack>
  );
}

export function WorkbenchPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const createChapter = useWorkspaceStore((state) => state.createChapter);
  const content = useEditorStore((state) => state.content);
  const saveState = useEditorStore((state) => state.saveState);
  const savedAt = useEditorStore((state) => state.savedAt);
  const update = useEditorStore((state) => state.update);
  const updateSelection = useEditorStore((state) => state.updateSelection);
  const quoteSelection = useEditorStore((state) => state.quoteSelection);
  const selection = useEditorStore((state) => state.selection);
  const flush = useEditorStore((state) => state.flush);
  const wordCount = useEditorStore((state) =>
    countWords(state.content),
  );
  const openBookDrop = useUiStore((state) => state.toggleBookDrop);
  const openNewBook = useUiStore((state) => state.openNewBook);
  const isListCollapsed = useUiStore((state) => state.isListCollapsed);
  const toggleListCollapse = useUiStore((state) => state.toggleListCollapse);
  const openChapterDialog = useUiStore((state) => state.openChapterDialog);
  /* 选区浮层位置：跟随选区末尾所在行，仅在有选区时非空。 */
  const [quotePop, setQuotePop] = useState<{ top: number; left: number } | null>(
    null,
  );
  /* 流水线事件订阅：挂载建立、卸载取消（prose://update / prose://chunk）。 */
  const subscribeProseRuns = useProseRunStore((state) => state.subscribe);
  useEffect(() => subscribeProseRuns(), [subscribeProseRuns]);
  const loadRuns = useProseRunStore((state) => state.loadRuns);
  const resumeRun = useProseRunStore((state) => state.resume);
  /* 换章拉取本章运行；已处于推进中的运行恢复推进（刷新/重启后接续）。 */
  const chapterId = chapter?.id ?? null;
  useEffect(() => {
    if (!chapterId) return;
    void loadRuns(chapterId).then(() => {
      const runs = useProseRunStore.getState().runsByChapter[chapterId] ?? [];
      for (const run of runs) {
        if (RUNNING_STATES.includes(run.state)) {
          void resumeRun(run.id).catch(() => {
            // 恢复失败不阻断页面；运行事件到达时会更新状态。
          });
        }
      }
    });
  }, [chapterId, loadRuns, resumeRun]);
  /* 推进中的运行占据本章：编辑器只读，避免未保存的修改覆盖后台写入。 */
  const chapterRuns = useProseRunStore((state) =>
    chapter ? state.runsByChapter[chapter.id] : undefined,
  );
  const runInProgress = (chapterRuns ?? []).some((run) =>
    RUNNING_STATES.includes(run.state),
  );

  const listLabel = isListCollapsed ? '展开列表' : '收起列表';

  const saveLabel =
    saveState === 'saving'
      ? '保存中…'
      : saveState === 'error'
        ? '保存失败'
        : savedAt
          ? `已保存 ${savedAt}`
          : formatSavedAt(chapter?.updatedAt ?? null);

  /* 卡片顶部统一 header：面包屑 · 保存状态 · 字数 | 新建章节 / 本章设置 / 收起列表。 */
  const header = (
    <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
      {book && chapter ? (
        <>
          <Text type="supporting" color="secondary">
            {book.title}
          </Text>
          <Text type="supporting" color="secondary">
            ·
          </Text>
          <Text type="supporting" color="secondary">
            第 {chapter.orderIndex + 1} 章
          </Text>
          <Text type="supporting" color="secondary">
            ·
          </Text>
          <Text type="supporting" color="secondary">
            {chapter.title}
          </Text>
        </>
      ) : null}
      <Stack className="spacer" />
      {book && chapter ? (
        <>
          <Text type="supporting" color="secondary">
            {saveLabel}
          </Text>
          <Text type="supporting" color="secondary">
            ·
          </Text>
          <Text type="supporting" color="secondary">
            {wordCount} 字
          </Text>
        </>
      ) : null}
      {book && chapter ? <HeaderDivider /> : null}
      {book ? (
        <Button
          label="新建章节"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="新建章节"
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => void createChapter()}
        />
      ) : null}
      {book && chapter ? (
        <Button
          label="本章设置"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="编辑本章名称和状态"
          icon={<Icon icon={PencilSquareIcon} size="xsm" color="inherit" />}
          onClick={openChapterDialog}
        />
      ) : null}
      <Button
        className={`wb-toggle${isListCollapsed ? '' : ' is-active'}`}
        label={listLabel}
        isIconOnly
        size="sm"
        variant="ghost"
        tooltip={listLabel}
        icon={<Icon icon={PanelRight} size="xsm" color="inherit" />}
        onClick={toggleListCollapse}
      />
    </Stack>
  );

  let body: ReactNode;
  if (!book) {
    body = (
      <EmptyCard
        title="还没有选中的书"
        description="从左侧「选书」里挑一本接着写，或者直接新建一本。"
        hint="选中后，这里会变成正文编辑器；右侧是对话、大纲、设定、版本。"
        actions={
          <>
            <Button label="选一本书" onClick={openBookDrop} />
            <Button label="新建一本书" variant="primary" onClick={openNewBook} />
          </>
        }
      />
    );
  } else if (!chapter) {
    body = (
      <EmptyCard
        title="这本书还没有章节"
        description="新建第一章，就可以开始写正文了；想法可以先记在「草稿」页。"
        actions={
          <Button
            label="新建第一章"
            variant="primary"
            onClick={() => void createChapter()}
          />
        }
      />
    );
  } else {
    const syncSelection = (element: HTMLTextAreaElement) => {
      const { selectionStart, selectionEnd } = element;
      updateSelection(
        element.value.slice(selectionStart, selectionEnd),
        selectionStart,
        selectionEnd,
      );
      if (selectionEnd <= selectionStart) {
        setQuotePop(null);
        return;
      }
      const caret = caretRect(element, selectionEnd);
      const lineHeight =
        Number.parseFloat(getComputedStyle(element).lineHeight) || 30;
      const top = caret.top - element.scrollTop + lineHeight + 4;
      const left = Math.max(
        0,
        Math.min(caret.left, element.clientWidth - QUOTE_POP_WIDTH),
      );
      setQuotePop({
        top: Math.max(0, Math.min(top, element.clientHeight - QUOTE_POP_SAFE)),
        left,
      });
    };

    body = (
      <Stack className="ws" direction="vertical">
      <Stack className="ws-scroll">
        <Stack className="ws-inner" direction="vertical">
          <h2 className="ws-title">第 {chapter.orderIndex + 1} 章</h2>

          <Stack className="ws-sub" direction="horizontal" gap={2} vAlign="center">
            <StatusBadge status={chapter.status} />
            <Text type="supporting" color="secondary">
              {runInProgress
                ? 'AI 正在本章写作，编辑器暂时只读'
                : '自动保存已开启 · 输入后 2 秒落库'}
            </Text>
          </Stack>

          <Stack className="prose-wrap" direction="vertical">
            <textarea
              className="prose-input"
              aria-label="章节正文"
              value={content}
              placeholder="从第一句开始写。也可以先跟右边说你想写什么。"
              readOnly={runInProgress}
              onChange={(event) => update(event.target.value)}
              onSelect={(event) => syncSelection(event.currentTarget)}
              onKeyUp={(event) => syncSelection(event.currentTarget)}
              onMouseUp={(event) => syncSelection(event.currentTarget)}
              onScroll={() => setQuotePop(null)}
              /* 失焦收起浮层：浮层按钮已用 mousedown preventDefault 保焦点，不受影响。 */
              onBlur={() => {
                setQuotePop(null);
                void flush();
              }}
            />
            {quotePop ? (
              <Stack
                className="quote-pop"
                direction="horizontal"
                gap={2}
                vAlign="end"
                style={{ top: quotePop.top, left: quotePop.left }}
              >
                <Button
                  label="引用位置到正文"
                  size="sm"
                  variant="primary"
                  tooltip="把选中片段作为引用附到对话输入框"
                  icon={<Icon icon={LinkIcon} size="xsm" color="inherit" />}
                  /* mousedown 不夺走正文焦点，选区高亮在点击瞬间仍然完整。 */
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => {
                    quoteSelection({
                      id: chapter.id,
                      orderIndex: chapter.orderIndex,
                    });
                    setQuotePop(null);
                  }}
                />
                <SaveSampleButton
                  bookId={book.id}
                  chapterId={chapter.id}
                  onDone={() => setQuotePop(null)}
                />
                <Text type="supporting" color="secondary">
                  {countWords(selection)} 字
                </Text>
              </Stack>
            ) : null}
          </Stack>
        </Stack>
      </Stack>
    </Stack>
    );
  }

  return (
    <Stack className="wb" direction="horizontal">
      <Stack className="wb-main" direction="vertical">
        <Card className="stage-card" padding={0} elevation="low">
          <Stack className="stage-body" direction="vertical">
            {header}
            {body}
          </Stack>
        </Card>
      </Stack>
      <ListPane isCollapsed={isListCollapsed} />
    </Stack>
  );
}
