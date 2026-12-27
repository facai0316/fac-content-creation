import { create } from 'zustand';
import { api } from '../api/client';
import type { Draft } from '../api/types';

const AUTOSAVE_DELAY = 2000;

export type DraftSaveState = 'idle' | 'saving' | 'saved' | 'error';

/** 上次选中的草稿按书记忆。 */
const draftSelectKey = (bookId: string) => `writers-studio.draft.${bookId}`;

/** 展示标题：标题独立成列，空标题显示「未命名草稿」。 */
export function draftLabel(title: string): string {
  const trimmed = title.trim();
  return trimmed.length > 0 ? trimmed : '未命名草稿';
}

function clockLabel(date: Date): string {
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  return `${hh}:${mm}`;
}

type DraftState = {
  /** 草稿列表归属的书；切书时加载。 */
  loadedBookId: string | null;
  drafts: Draft[];
  activeDraftId: string | null;
  content: string;
  dirty: boolean;
  saveState: DraftSaveState;
  savedAt: string | null;
  error: string | null;
  timer: number | null;
  /** 跟随选中的书加载草稿列表；切书前先把旧草稿 flush，避免丢字。 */
  open: (bookId: string | null) => Promise<void>;
  createDraft: () => Promise<void>;
  selectDraft: (id: string) => void;
  update: (text: string) => void;
  /** 保存标题（失焦触发）；列表排序跟随后端口径刷新。 */
  rename: (title: string) => Promise<void>;
  /** 删除草稿；删除当前草稿时自动落到列表里的下一份。 */
  removeDraft: (id: string) => Promise<void>;
  flush: () => Promise<void>;
};

/**
 * 书级讨论草稿：列表即数据（Draft 含全文），输入即改本地，2s 防抖落库。
 * 切书/切换草稿/失焦前由调用方 flush。
 */
export const useDraftStore = create<DraftState>()((set, get) => {
  const clearTimer = () => {
    const { timer } = get();
    if (timer !== null) {
      window.clearTimeout(timer);
      set({ timer: null });
    }
  };

  const resetEdit = (overrides: Partial<DraftState> = {}) =>
    set({
      activeDraftId: null,
      content: '',
      dirty: false,
      saveState: 'idle',
      savedAt: null,
      error: null,
      ...overrides,
    });

  const flush = async () => {
    clearTimer();
    const { activeDraftId, dirty, content } = get();
    if (!activeDraftId || !dirty) return;
    set({ dirty: false, saveState: 'saving' });
    try {
      const updated = await api.updateDraft(activeDraftId, { content });
      set((state) => ({
        // 落库后同步列表（updatedAt 变了，排序跟随后端口径），当前项就地更新。
        drafts: [...state.drafts]
          .map((draft) => (draft.id === updated.id ? updated : draft))
          .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
        saveState: 'saved',
        savedAt: clockLabel(new Date()),
        error: null,
      }));
    } catch (err) {
      set({
        dirty: true,
        saveState: 'error',
        error: err instanceof Error ? err.message : '保存失败，请重试',
      });
    }
  };

  return {
    loadedBookId: null,
    drafts: [],
    activeDraftId: null,
    content: '',
    dirty: false,
    saveState: 'idle',
    savedAt: null,
    error: null,
    timer: null,

    open: async (bookId) => {
      if (bookId === get().loadedBookId) return;
      await flush();
      clearTimer();
      if (!bookId) {
        set({ loadedBookId: null, drafts: [] });
        resetEdit();
        return;
      }
      try {
        const rows = await api.listDrafts(bookId);
        const stored = localStorage.getItem(draftSelectKey(bookId));
        const active =
          rows.find((draft) => draft.id === stored) ?? rows[0] ?? null;
        set({
          loadedBookId: bookId,
          drafts: rows,
          activeDraftId: active?.id ?? null,
          content: active?.content ?? '',
          dirty: false,
          saveState: 'idle',
          savedAt: null,
          error: null,
        });
      } catch (err) {
        set({
          loadedBookId: bookId,
          drafts: [],
          error: err instanceof Error ? err.message : '草稿加载失败',
        });
        resetEdit();
      }
    },

    createDraft: async () => {
      const bookId = get().loadedBookId;
      if (!bookId) return;
      await flush();
      const draft = await api.createDraft(bookId);
      set((state) => ({
        drafts: [draft, ...state.drafts],
        activeDraftId: draft.id,
        content: '',
        dirty: false,
        saveState: 'idle',
        savedAt: null,
        error: null,
      }));
      localStorage.setItem(draftSelectKey(bookId), draft.id);
    },

    selectDraft: (id) => {
      const { loadedBookId, activeDraftId } = get();
      if (id === activeDraftId) return;
      void flush();
      const next = get().drafts.find((draft) => draft.id === id);
      if (!next) return;
      clearTimer();
      set({
        activeDraftId: id,
        content: next.content,
        dirty: false,
        saveState: 'idle',
        savedAt: null,
        error: null,
      });
      if (loadedBookId) {
        localStorage.setItem(draftSelectKey(loadedBookId), id);
      }
    },

    update: (next) => {
      set({ content: next, dirty: true, saveState: 'saving' });
      clearTimer();
      set({
        timer: window.setTimeout(() => {
          set({ timer: null });
          void flush();
        }, AUTOSAVE_DELAY),
      });
    },

    rename: async (title) => {
      const { activeDraftId } = get();
      if (!activeDraftId) return;
      try {
        const updated = await api.updateDraft(activeDraftId, { title });
        set((state) => ({
          drafts: [...state.drafts]
            .map((draft) => (draft.id === updated.id ? updated : draft))
            .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
          error: null,
        }));
      } catch (err) {
        set({
          error: err instanceof Error ? err.message : '标题保存失败，请重试',
        });
        throw err;
      }
    },

    removeDraft: async (id) => {
      clearTimer();
      const { loadedBookId } = get();
      await api.deleteDraft(id);
      const rest = get().drafts.filter((draft) => draft.id !== id);
      if (get().activeDraftId === id) {
        const next = rest[0] ?? null;
        set({
          drafts: rest,
          activeDraftId: next?.id ?? null,
          content: next?.content ?? '',
          dirty: false,
          saveState: 'idle',
          savedAt: null,
          error: null,
        });
        if (loadedBookId) {
          if (next) {
            localStorage.setItem(draftSelectKey(loadedBookId), next.id);
          } else {
            localStorage.removeItem(draftSelectKey(loadedBookId));
          }
        }
      } else {
        set({ drafts: rest });
      }
    },

    flush,
  };
});
