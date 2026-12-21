import { useCallback, useEffect, useState } from 'react';
import { api, errorMessage } from '../api/client';
import type { Book, BookInput, Chapter, ChapterUpdate } from '../api/types';

const SELECTED_KEY = 'writers-studio.selectedBook';
const chapterKey = (bookId: string) => `writers-studio.chapter.${bookId}`;

/** 书架 + 当前书 + 当前章节：书籍/章节以数据库为准，选中项只存本地偏好。 */
export function useWorkspace() {
  const [books, setBooks] = useState<Book[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(() =>
    localStorage.getItem(SELECTED_KEY),
  );
  const [chapters, setChapters] = useState<Chapter[]>([]);
  const [chaptersBookId, setChaptersBookId] = useState<string | null>(null);
  const [selectedChapterId, setSelectedChapterId] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadBooks = useCallback(async () => {
    try {
      const next = await api.listBooks();
      setBooks(next);
      setError(null);
      return next;
    } catch (err) {
      setError(errorMessage(err));
      return [];
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadBooks();
  }, [loadBooks]);

  const selectedBook = books.find((book) => book.id === selectedId) ?? null;

  const loadChapters = useCallback(async (bookId: string) => {
    try {
      const rows = await api.listChapters(bookId);
      setChapters(rows);
      setChaptersBookId(bookId);
      return rows;
    } catch (err) {
      setError(errorMessage(err));
      return [];
    }
  }, []);

  useEffect(() => {
    if (!selectedBook) {
      setChapters([]);
      setChaptersBookId(null);
      setSelectedChapterId(null);
      return;
    }
    void loadChapters(selectedBook.id);
  }, [selectedBook?.id, loadChapters]);

  // 默认落在第一个非定稿章节，没有就取第一章（与原型一致）。
  useEffect(() => {
    if (!selectedBook || chaptersBookId !== selectedBook.id) return;
    if (chapters.length === 0) {
      setSelectedChapterId(null);
      return;
    }
    if (chapters.some((chapter) => chapter.id === selectedChapterId)) return;
    // 优先恢复上次编辑的章节，其次落在第一个非定稿章节。
    const stored = localStorage.getItem(chapterKey(selectedBook.id));
    const next =
      chapters.find((chapter) => chapter.id === stored) ??
      chapters.find((chapter) => chapter.status !== 'final') ??
      chapters[0];
    setSelectedChapterId(next.id);
  }, [chapters, chaptersBookId, selectedBook, selectedChapterId]);

  const selectedChapter =
    chapters.find((chapter) => chapter.id === selectedChapterId) ?? null;

  const selectBook = useCallback((id: string | null) => {
    setSelectedId(id);
    setSelectedChapterId(null);
    if (id) localStorage.setItem(SELECTED_KEY, id);
    else localStorage.removeItem(SELECTED_KEY);
  }, []);

  const selectChapter = useCallback(
    (id: string) => {
      setSelectedChapterId(id);
      if (chaptersBookId) localStorage.setItem(chapterKey(chaptersBookId), id);
      },
    [chaptersBookId],
  );

  const createBook = useCallback(
    async (input: BookInput) => {
      const book = await api.createBook(input);
      await loadBooks();
      selectBook(book.id);
      return book;
    },
    [loadBooks, selectBook],
  );

  const createChapter = useCallback(async () => {
    if (!selectedBook) return null;
    const chapter = await api.createChapter(selectedBook.id, null);
    await loadChapters(selectedBook.id);
    await loadBooks();
    setSelectedChapterId(chapter.id);
    localStorage.setItem(chapterKey(selectedBook.id), chapter.id);
    return chapter;
  }, [loadBooks, loadChapters, selectedBook]);

  const updateChapter = useCallback(
    async (id: string, input: ChapterUpdate) => {
      const updated = await api.updateChapter(id, input);
      setChapters((prev) =>
        prev.map((chapter) => (chapter.id === updated.id ? updated : chapter)),
      );
      return updated;
    },
    [],
  );

  const deleteBook = useCallback(
    async (id: string) => {
      await api.deleteBook(id);
      if (selectedId === id) selectBook(null);
      await loadBooks();
    },
    [loadBooks, selectBook, selectedId],
  );

  return {
    books,
    selectedBook,
    chapters,
    selectedChapter,
    isLoading,
    error,
    selectBook,
    selectChapter,
    createBook,
    createChapter,
    updateChapter,
    deleteBook,
    refresh: loadBooks,
  };
}
