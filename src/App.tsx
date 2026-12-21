import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { NavRail, type ViewKey } from './components/NavRail';
import { Topbar } from './components/Topbar';
import { BookDrop } from './components/BookDrop';
import { RightPanel } from './components/RightPanel';
import { ChapterDialog } from './components/ChapterDialog';
import { NewBookDialog } from './components/BookDialogs';
import { WorkbenchPage } from './pages/WorkbenchPage';
import { SettingsPage } from './pages/SettingsPage';
import { PlaceholderPage } from './pages/PlaceholderPage';
import { useWorkspace } from './hooks/useWorkspace';
import { useChapterEditor } from './hooks/useChapterEditor';
import type { BookInput } from './api/types';

const PAGE_LABEL: Record<ViewKey, string> = {
  workbench: '工作台',
  codex: '设定集',
  versions: '版本',
  ops: '运营 & 数据',
  settings: '设置',
};

const PLACEHOLDERS: Partial<Record<ViewKey, { title: string; description: string }>> = {
  codex: {
    title: '设定集',
    description: '人物、地点、时间线与规则条目会在下一版接入，目前先保留入口。',
  },
  versions: {
    title: '版本',
    description: '章节快照与版本对比会在后续版本接入。',
  },
  ops: {
    title: '运营 & 数据',
    description: '写作统计、发布计划与外部平台数据会在后续版本接入。',
  },
};

export default function App() {
  const workspace = useWorkspace();
  const editor = useChapterEditor(workspace.selectedChapter, workspace.updateChapter);
  const [view, setView] = useState<ViewKey>('workbench');
  const [isBookDropOpen, setIsBookDropOpen] = useState(false);
  const [isNewBookOpen, setIsNewBookOpen] = useState(false);
  const [isChapterDialogOpen, setIsChapterDialogOpen] = useState(false);

  useEffect(() => {
    if (!isBookDropOpen) return;
    const onDocumentClick = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (
        target?.closest('.bookdrop') ||
        target?.closest('.rail-book') ||
        target?.closest('.empty-actions')
      ) {
        return;
      }
      setIsBookDropOpen(false);
    };
    document.addEventListener('click', onDocumentClick);
    return () => document.removeEventListener('click', onDocumentClick);
  }, [isBookDropOpen]);

  const handleNavigate = (next: ViewKey) => {
    setView(next);
    setIsBookDropOpen(false);
  };

  const handlePickBook = async (id: string) => {
    await editor.flush();
    workspace.selectBook(id);
    setIsBookDropOpen(false);
    setView('workbench');
  };

  const handleSelectChapter = async (id: string) => {
    await editor.flush();
    workspace.selectChapter(id);
  };

  const handleCreateChapter = async () => {
    await editor.flush();
    await workspace.createChapter();
  };

  const handleCreateBook = async (input: BookInput) => {
    await workspace.createBook(input);
    setView('workbench');
  };

  const handleSaveChapterMeta = async (input: {
    title?: string;
    status?: string;
  }) => {
    if (input.title) await editor.setTitle(input.title);
    if (input.status) await editor.setStatus(input.status);
  };

  const placeholder = PLACEHOLDERS[view];
  const chapter = workspace.selectedChapter;

  return (
    <Stack className="app-shell">
      <Stack className="app-frame" direction="horizontal" gap={1.5}>
        <NavRail
          current={view}
          isBookDropOpen={isBookDropOpen}
          onNavigate={handleNavigate}
          onToggleBookDrop={() => setIsBookDropOpen((open) => !open)}
        />

        <Stack className="stage" direction="vertical">
          <Topbar
            pageLabel={PAGE_LABEL[view]}
            bookTitle={workspace.selectedBook?.title ?? null}
            hasBook={Boolean(workspace.selectedBook)}
            hasChapter={Boolean(chapter)}
            onCreateChapter={() => void handleCreateChapter()}
            onOpenChapterMenu={() => setIsChapterDialogOpen(true)}
          />

          <Stack className="stage-body" direction="vertical">
            {view === 'workbench' ? (
              <WorkbenchPage
                book={workspace.selectedBook}
                chapter={chapter}
                editor={editor}
                onPickBook={() => setIsBookDropOpen(true)}
                onNewBook={() => setIsNewBookOpen(true)}
                onCreateChapter={() => void handleCreateChapter()}
              />
            ) : view === 'settings' ? (
              <SettingsPage />
            ) : placeholder ? (
              <PlaceholderPage
                title={placeholder.title}
                description={placeholder.description}
              />
            ) : null}
          </Stack>
        </Stack>

        {view === 'workbench' ? (
          <RightPanel
            book={workspace.selectedBook}
            chapters={workspace.chapters}
            chapter={chapter}
            chapterContent={editor.content}
            selection={editor.selection}
            selectedChapterId={chapter?.id ?? null}
            onSelectChapter={(id) => void handleSelectChapter(id)}
            onCreateChapter={() => void handleCreateChapter()}
            onInsertText={editor.insertText}
          />
        ) : null}
      </Stack>

      {isBookDropOpen ? (
        <BookDrop
          books={workspace.books}
          selectedId={workspace.selectedBook?.id ?? null}
          onPick={(id) => void handlePickBook(id)}
          onCreate={() => {
            setIsBookDropOpen(false);
            setIsNewBookOpen(true);
          }}
        />
      ) : null}

      <NewBookDialog
        isOpen={isNewBookOpen}
        onClose={() => setIsNewBookOpen(false)}
        onSubmit={handleCreateBook}
      />

      {isChapterDialogOpen && chapter ? (
        <ChapterDialog
          chapter={chapter}
          wordCount={editor.wordCount}
          onClose={() => setIsChapterDialogOpen(false)}
          onSave={handleSaveChapterMeta}
        />
      ) : null}
    </Stack>
  );
}
