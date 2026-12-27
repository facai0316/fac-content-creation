import { useEffect } from 'react';
import { Outlet, useNavigate } from 'react-router';
import { Stack } from '@astryxdesign/core/Layout';
import { NavRail } from '../components/NavRail';
import { Topbar } from '../components/Topbar';
import { BookDrop } from '../components/BookDrop';
import { ChapterDialog } from '../components/ChapterDialog';
import {
  DeleteBookDialog,
  EditBookDialog,
  NewBookDialog,
} from '../components/BookDialogs';
import { ChatPane } from './ChatPane';
import { TaskDrawer } from '../components/TaskDrawer';
import { useTaskStore } from '../stores/taskStore';
import {
  selectSelectedChapter,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { countWords, useEditorStore } from '../stores/editorStore';
import { useUiStore } from '../stores/uiStore';

/** 把选中章节同步进编辑器 store：切章时先 flush 旧章再载入新章。 */
function EditorSync() {
  const chapterId = useWorkspaceStore((state) => state.selectedChapterId);
  useEffect(() => {
    const chapter =
      useWorkspaceStore
        .getState()
        .chapters.find((item) => item.id === chapterId) ?? null;
    void useEditorStore.getState().open(chapter);
  }, [chapterId]);
  return null;
}

export function AppShell() {
  const navigate = useNavigate();
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const isBookDropOpen = useUiStore((state) => state.isBookDropOpen);
  const isNewBookOpen = useUiStore((state) => state.isNewBookOpen);
  const editingBookId = useUiStore((state) => state.editingBookId);
  const deletingBookId = useUiStore((state) => state.deletingBookId);
  const editingBook = useWorkspaceStore((state) =>
    editingBookId
      ? (state.books.find((book) => book.id === editingBookId) ?? null)
      : null,
  );
  const deletingBook = useWorkspaceStore((state) =>
    deletingBookId
      ? (state.books.find((book) => book.id === deletingBookId) ?? null)
      : null,
  );
  const isChapterDialogOpen = useUiStore(
    (state) => state.isChapterDialogOpen,
  );

  useEffect(() => {
    void useWorkspaceStore.getState().bootstrap();
  }, []);

  /* 后台任务登记表：订阅状态变化，并拉一次补齐订阅建立前的任务。 */
  useEffect(() => {
    const unsubscribe = useTaskStore.getState().subscribe();
    void useTaskStore.getState().load();
    return unsubscribe;
  }, []);

  /* 点浮层外面就收起选书；触发器本身也算内部，否则同一次点击会立刻关掉。 */
  useEffect(() => {
    if (!isBookDropOpen) return;
    const onDocumentClick = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (
        target?.closest('.bookdrop') ||
        target?.closest('.empty-actions') ||
        target?.closest('.topbar-book')
      ) {
        return;
      }
      useUiStore.getState().closeBookDrop();
    };
    document.addEventListener('click', onDocumentClick);
    return () => document.removeEventListener('click', onDocumentClick);
  }, [isBookDropOpen]);

  return (
    <Stack className="app-shell" direction="horizontal" gap={2}>
      <EditorSync />
      <Stack className="main-col" direction="vertical" gap={2}>
        <Topbar />
        {/* 页面内容 + 右侧对话栏；白色卡片由各页面自己渲染。 */}
        <Stack className="content-row" direction="horizontal">
          <Outlet />
          <ChatPane />
        </Stack>
      </Stack>

      {/* 全高导航栏：跨过顶栏，从窗口顶贴到窗口底。 */}
      <Stack className="appbar" vAlign="center">
        <NavRail />
      </Stack>

      {isBookDropOpen ? <BookDrop /> : null}

      <TaskDrawer />

      <NewBookDialog
        isOpen={isNewBookOpen}
        onClose={() => useUiStore.getState().closeNewBook()}
        onSubmit={async (input) => {
          await useWorkspaceStore.getState().createBook(input);
          navigate('/workbench');
        }}
      />

      {editingBook ? (
        <EditBookDialog
          book={editingBook}
          onClose={() => useUiStore.getState().closeEditBook()}
          onSubmit={async (id, input) => {
            await useWorkspaceStore.getState().updateBook(id, input);
          }}
        />
      ) : null}

      {deletingBook ? (
        <DeleteBookDialog
          book={deletingBook}
          onClose={() => useUiStore.getState().closeDeleteBook()}
          onSubmit={(id) => useWorkspaceStore.getState().deleteBook(id)}
        />
      ) : null}

      {isChapterDialogOpen && chapter ? (
        <ChapterDialog
          chapter={chapter}
          wordCount={countWords(useEditorStore.getState().content)}
          onClose={() => useUiStore.getState().closeChapterDialog()}
          onSave={(input) => useEditorStore.getState().applyMeta(input)}
        />
      ) : null}
    </Stack>
  );
}
