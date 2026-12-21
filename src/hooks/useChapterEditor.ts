import { useCallback, useEffect, useRef, useState } from 'react';
import type { Chapter, ChapterUpdate } from '../api/types';

const AUTOSAVE_DELAY = 800;

export type SaveState = 'idle' | 'saving' | 'saved' | 'error';

/** 与后端同一口径：去掉空白字符后的字符数。 */
export function countWords(text: string): number {
  let count = 0;
  for (const ch of text) {
    if (!/\s/.test(ch)) count += 1;
  }
  return count;
}

function clockLabel(date: Date): string {
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  return `${hh}:${mm}`;
}

/**
 * 章节正文草稿：输入即改本地，800ms 防抖落库；切章/失焦前由调用方 flush。
 */
export function useChapterEditor(
  chapter: Chapter | null,
  save: (id: string, input: ChapterUpdate) => Promise<Chapter>,
) {
  const [content, setContent] = useState(chapter?.content ?? '');
  const [saveState, setSaveState] = useState<SaveState>('idle');
  const [savedAt, setSavedAt] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** 正文中选中的片段，供「润色这段」使用。 */
  const [selection, setSelection] = useState('');

  const loadedId = useRef<string | null>(chapter?.id ?? null);
  const contentRef = useRef(content);
  const chapterRef = useRef(chapter);
  const dirtyRef = useRef(false);
  const timerRef = useRef<number | null>(null);
  const saveRef = useRef(save);

  saveRef.current = save;
  chapterRef.current = chapter;

  useEffect(() => {
    if (!chapter) {
      loadedId.current = null;
      contentRef.current = '';
      dirtyRef.current = false;
      setContent('');
      setSaveState('idle');
      return;
    }
    if (chapter.id === loadedId.current) return;
    loadedId.current = chapter.id;
    contentRef.current = chapter.content;
    dirtyRef.current = false;
    setContent(chapter.content);
    setSaveState('idle');
    setSavedAt(null);
    setError(null);
  }, [chapter]);

  const flush = useCallback(async () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    const current = chapterRef.current;
    if (!current || !dirtyRef.current) return;
    dirtyRef.current = false;
    setSaveState('saving');
    try {
      await saveRef.current(current.id, { content: contentRef.current });
      setSaveState('saved');
      setSavedAt(clockLabel(new Date()));
      setError(null);
    } catch (err) {
      dirtyRef.current = true;
      setSaveState('error');
      setError(err instanceof Error ? err.message : '保存失败，请重试');
    }
  }, []);

  const update = useCallback(
    (next: string) => {
      setContent(next);
      contentRef.current = next;
      dirtyRef.current = true;
      setSaveState('saving');
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => {
        void flush();
      }, AUTOSAVE_DELAY);
    },
    [flush],
  );

  const applyMeta = useCallback(
    async (input: ChapterUpdate) => {
      const current = chapterRef.current;
      if (!current) return;
      await flush();
      try {
        await saveRef.current(current.id, input);
        setError(null);
      } catch (err) {
        setSaveState('error');
        setError(err instanceof Error ? err.message : '保存失败，请重试');
        throw err;
      }
    },
    [flush],
  );

  // 卸载时尽力落一次，避免刚输入就切页丢字。
  useEffect(() => {
    return () => {
      void flush();
    };
  }, [flush]);

  const updateSelection = useCallback((text: string) => {
    setSelection(text);
  }, []);

  /** 把生成结果接到正文末尾；是否采纳由用户点「插入正文」决定。 */
  const insertText = useCallback(
    (text: string) => {
      const addition = text.trim();
      if (!addition) return;
      const current = contentRef.current;
      const separator =
        current.trim().length === 0 ? '' : current.endsWith('\n') ? '\n' : '\n\n';
      update(`${current}${separator}${addition}`);
    },
    [update],
  );

  return {
    content,
    wordCount: countWords(content),
    saveState,
    savedAt,
    error,
    selection,
    update,
    updateSelection,
    insertText,
    flush,
    setStatus: (status: string) => applyMeta({ status }),
    setTitle: (title: string) => applyMeta({ title }),
  };
}
