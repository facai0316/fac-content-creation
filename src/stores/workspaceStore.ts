import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type { Book, BookInput, Chapter, ChapterUpdate } from '../api/types';
import { useCodexStore } from './codexStore';
import { useProposalStore } from './proposalStore';

const SELECTED_KEY = 'writers-studio.selectedBook';
const chapterKey = (bookId: string) => `writers-studio.chapter.${bookId}`;

type WorkspaceState = {
  books: Book[];
  chapters: Chapter[];
  chaptersBookId: string | null;
  selectedBookId: string | null;
  selectedChapterId: string | null;
  isLoading: boolean;
  error: string | null;
  bootstrap: () => Promise<void>;
  selectBook: (id: string | null) => void;
  selectChapter: (id: string) => void;
  createBook: (input: BookInput) => Promise<Book>;
  updateBook: (id: string, input: BookInput) => Promise<Book>;
  createChapter: () => Promise<Chapter | null>;
  updateChapter: (id: string, input: ChapterUpdate) => Promise<Chapter>;
  deleteBook: (id: string) => Promise<void>;
  refreshBooks: () => Promise<Book[]>;
};

export const selectSelectedBook = (state: WorkspaceState): Book | null =>
  state.books.find((book) => book.id === state.selectedBookId) ?? null;

export const selectSelectedChapter = (state: WorkspaceState): Chapter | null =>
  state.chapters.find((chapter) => chapter.id === state.selectedChapterId) ?? null;

/**
 * 书架 + 当前书 + 当前章节：书籍/章节以数据库为准，选中项只存本地偏好。
 * 章节加载后由 ensureDefaultChapter 决定默认落点（上次编辑 > 非定稿 > 第一章）。
 */
export const useWorkspaceStore = create<WorkspaceState>()((set, get) => {
  /** 恢复/落定当前章节；找不到可用的就清空。 */
  const ensureDefaultChapter = (bookId: string, rows: Chapter[]) => {
    if (get().chaptersBookId !== bookId) return;
    if (rows.length === 0) {
      set({ selectedChapterId: null });
      return;
    }
    const current = get().selectedChapterId;
    if (current && rows.some((chapter) => chapter.id === current)) return;
    const stored = localStorage.getItem(chapterKey(bookId));
    const next =
      rows.find((chapter) => chapter.id === stored) ??
      rows.find((chapter) => chapter.status !== 'final') ??
      rows[0];
    set({ selectedChapterId: next.id });
    localStorage.setItem(chapterKey(bookId), next.id);
  };

  const loadChapters = async (bookId: string) => {
    try {
      const rows = await api.listChapters(bookId);
      set({ chapters: rows, chaptersBookId: bookId, error: null });
      ensureDefaultChapter(bookId, rows);
      return rows;
    } catch (err) {
      set({ error: errorMessage(err) });
      return [];
    }
  };

  return {
    books: [],
    chapters: [],
    chaptersBookId: null,
    selectedBookId: null,
    selectedChapterId: null,
    isLoading: true,
    error: null,

    bootstrap: async () => {
      const storedId = localStorage.getItem(SELECTED_KEY);
      try {
        const books = await api.listBooks();
        set({
          books,
          error: null,
          isLoading: false,
          selectedBookId: storedId && books.some((book) => book.id === storedId)
            ? storedId
            : null,
        });
      } catch (err) {
        set({ error: errorMessage(err), isLoading: false });
        return;
      }
      const { selectedBookId } = get();
      if (selectedBookId) await loadChapters(selectedBookId);
    },

    selectBook: (id) => {
      set({
        selectedBookId: id,
        selectedChapterId: null,
        chapters: [],
        chaptersBookId: null,
      });
      if (id) {
        localStorage.setItem(SELECTED_KEY, id);
        void loadChapters(id);
      } else {
        localStorage.removeItem(SELECTED_KEY);
      }
    },

    selectChapter: (id) => {
      const bookId = get().chaptersBookId;
      set({ selectedChapterId: id });
      if (bookId) localStorage.setItem(chapterKey(bookId), id);
    },

    createBook: async (input) => {
      const book = await api.createBook(input);
      await get().refreshBooks();
      get().selectBook(book.id);
      return book;
    },

    updateBook: async (id, input) => {
      const book = await api.updateBook(id, input);
      await get().refreshBooks();
      return book;
    },

    createChapter: async () => {
      const bookId = get().selectedBookId;
      if (!bookId) return null;
      const chapter = await api.createChapter(bookId, null);
      await loadChapters(bookId);
      await get().refreshBooks();
      set({ selectedChapterId: chapter.id });
      localStorage.setItem(chapterKey(bookId), chapter.id);
      return chapter;
    },

    updateChapter: async (id, input) => {
      const previous = get().chapters.find((chapter) => chapter.id === id);
      const updated = await api.updateChapter(id, input);
      set((state) => ({
        chapters: state.chapters.map((chapter) =>
          chapter.id === updated.id ? updated : chapter,
        ),
      }));
      // 章节状态改为 final：保存成功后触发定稿抽取（新增类自动入账，例外三类进待确认）。
      if (
        input.status === 'final' &&
        previous &&
        previous.status !== 'final' &&
        updated.content.trim()
      ) {
        void api
          .extractCodex(updated.bookId, updated.id)
          .then(() => {
            void useProposalStore.getState().loadBook(updated.bookId);
            void useCodexStore.getState().loadBook(updated.bookId);
          })
          .catch(() => {
            // 抽取失败不阻塞定稿；作者可从右栏手动重试。
          });
      }
      return updated;
    },

    deleteBook: async (id) => {
      await api.deleteBook(id);
      /* 该书在本地的章节聊天记录与章节选中偏好已成孤儿，一并清掉。 */
      for (let i = localStorage.length - 1; i >= 0; i -= 1) {
        const key = localStorage.key(i);
        if (key?.startsWith(`chat:${id}:`)) localStorage.removeItem(key);
      }
      localStorage.removeItem(chapterKey(id));
      if (get().selectedBookId === id) get().selectBook(null);
      await get().refreshBooks();
    },

    refreshBooks: async () => {
      try {
        const next = await api.listBooks();
        set({ books: next, error: null });
        return next;
      } catch (err) {
        set({ error: errorMessage(err) });
        return [];
      }
    },
  };
});
