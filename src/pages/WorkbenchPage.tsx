import type { ReactNode } from 'react';
import { useEffect, useRef, useState } from 'react';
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
import { Selector } from '@astryxdesign/core/Selector';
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
import type { EditorView } from '@codemirror/view';
import { StatusBadge } from '../components/StatusBadge';
import { ProseEditor, flashGenCard } from '../components/ProseEditor';
import type { ProseSelection } from '../components/ProseEditor';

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
  /* 章节选择器：当前书的全量章节 + 切章动作。 */
  const chapters = useWorkspaceStore((state) => state.chapters);
  const selectChapter = useWorkspaceStore((state) => state.selectChapter);
  /* 选区浮层位置：跟随选区末尾所在行，仅在有选区时非空。 */
  const [quotePop, setQuotePop] = useState<{ top: number; left: number } | null>(
    null,
  );
  /* CodeMirror 视图与编辑区容器引用：选区浮层定位用。 */
  const cmViewRef = useRef<EditorView | null>(null);
  const proseWrapRef = useRef<HTMLDivElement | null>(null);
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

  /* 生成卡入稿：滚动定位到变更段落并短暂淡绿高亮（区间由 editorStore 卡片方法登记）。
     子组件 ProseEditor 的同步 effect 先把新正文写进 CodeMirror，此处再下发装饰。 */
  const pendingFlash = useEditorStore((state) => state.pendingFlash);
  useEffect(() => {
    if (!pendingFlash) return;
    useEditorStore.getState().clearFlash();
    flashGenCard(cmViewRef.current, pendingFlash.from, pendingFlash.to);
  }, [pendingFlash]);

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
        /* 书名与章节选择器的字号、间距保持一致（缩边距）。 */
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Text type="supporting" size="sm" color="secondary">
            {book.title}
          </Text>
          <Text type="supporting" size="sm" color="secondary">
            ·
          </Text>
          <Selector
            label="选择章节"
            isLabelHidden
            variant="ghost"
            size="sm"
            options={chapters.map((item) => ({
              value: item.id,
              label: `第 ${item.orderIndex + 1} 章 · ${item.title || '未命名章节'}`,
            }))}
            value={chapter.id}
            onChange={(value) => {
              if (value) selectChapter(value);
            }}
          />
        </Stack>
      ) : null}
      <Stack className="spacer" />
      {book && chapter ? (
        <>
          <StatusBadge status={chapter.status} />
          <HeaderDivider />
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
    /* 选区浮层定位：选区末尾行下方，坐标取自 CodeMirror 视口坐标换算到编辑区。 */
    const syncSelection = (selection: ProseSelection) => {
      updateSelection(selection.text, selection.from, selection.to);
      if (!selection.text) {
        setQuotePop(null);
        return;
      }
      const view = cmViewRef.current;
      const wrap = proseWrapRef.current;
      if (!view || !wrap) return;
      const coords = view.coordsAtPos(selection.to);
      if (!coords) return;
      const wrapRect = wrap.getBoundingClientRect();
      const top = coords.bottom - wrapRect.top + 4;
      const left = Math.max(
        0,
        Math.min(
          coords.left - wrapRect.left,
          wrap.clientWidth - QUOTE_POP_WIDTH,
        ),
      );
      setQuotePop({
        top: Math.max(0, Math.min(top, wrap.clientHeight - QUOTE_POP_SAFE)),
        left,
      });
    };

    body = (
      <Stack className="ws" direction="vertical">
      <Stack className="ws-scroll">
        <Stack className="ws-inner" direction="vertical">
          <Stack
            className="prose-wrap"
            direction="vertical"
            ref={proseWrapRef}
          >
            <ProseEditor
              value={content}
              onChange={update}
              onSelectionChange={syncSelection}
              onScroll={() => setQuotePop(null)}
              /* 失焦收起浮层：浮层按钮已用 mousedown preventDefault 保焦点，不受影响。 */
              onBlur={() => {
                setQuotePop(null);
                void flush();
              }}
              readOnly={runInProgress}
              placeholder="从第一句开始写。也可以先跟右边说你想写什么。"
              viewRef={cmViewRef}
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
