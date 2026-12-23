import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  CodexEntity,
  CodexEntityInput,
  CodexEntry,
  CodexEntryInput,
  CodexEvent,
  CodexEventInput,
  CodexPreview,
  CodexProposal,
  CodexProposalPayload,
  CodexRelation,
  CodexRelationInput,
} from '../api/types';

type CodexState = {
  /** 当前已加载的书；换书由 loadBook 重置。 */
  bookId: string | null;
  entities: CodexEntity[];
  entries: CodexEntry[];
  relations: CodexRelation[];
  events: CodexEvent[];
  proposals: CodexProposal[];
  /** 本章注入预览：所见即所得「AI 现在知道什么」。 */
  preview: CodexPreview | null;
  isLoading: boolean;
  isExtracting: boolean;
  error: string | null;
  loadBook: (bookId: string | null) => Promise<void>;
  loadPreview: (chapterId: string | null, tailText: string) => Promise<void>;
  saveEntity: (bookId: string, input: CodexEntityInput) => Promise<CodexEntity>;
  deleteEntity: (id: string) => Promise<void>;
  saveEntry: (bookId: string, input: CodexEntryInput) => Promise<CodexEntry>;
  deleteEntry: (id: string) => Promise<void>;
  saveRelation: (bookId: string, input: CodexRelationInput) => Promise<CodexRelation>;
  deleteRelation: (id: string) => Promise<void>;
  saveEvent: (bookId: string, input: CodexEventInput) => Promise<CodexEvent>;
  deleteEvent: (id: string) => Promise<void>;
  /** 提案确认/丢弃；确认后物化进正式表，全量刷新。 */
  decideProposal: (
    bookId: string,
    proposalId: string,
    confirmed: boolean,
    patch?: CodexProposalPayload,
  ) => Promise<void>;
  /** 扫描本章提取设定提案，返回提案数量。 */
  extract: (
    bookId: string,
    chapterId: string,
    chapterContent: string,
    modelId?: string | null,
  ) => Promise<number>;
};

function resetBooks() {
  return {
    bookId: null,
    entities: [],
    entries: [],
    relations: [],
    events: [],
    proposals: [],
    preview: null,
  };
}

/**
 * 设定集 store：跟随当前书加载五类数据；候选确认与提取后整体刷新，
 * 保证右栏注入预览与设定集页看到的是同一份已确认状态。
 */
export const useCodexStore = create<CodexState>()((set, get) => {
  const reload = async (bookId: string) => {
    try {
      const [entities, entries, relations, events, proposals] = await Promise.all([
        api.listCodexEntities(bookId),
        api.listCodexEntries(bookId),
        api.listCodexRelations(bookId),
        api.listCodexEvents(bookId),
        api.listCodexProposals(bookId),
      ]);
      set({
        entities,
        entries,
        relations,
        events,
        proposals,
        error: null,
      });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  };

  return {
    ...resetBooks(),
    isLoading: false,
    isExtracting: false,
    error: null,

    loadBook: async (bookId) => {
      if (!bookId) {
        set({ ...resetBooks() });
        return;
      }
      set({ bookId, isLoading: true });
      await reload(bookId);
      set({ isLoading: false });
    },

    loadPreview: async (chapterId, tailText) => {
      const { bookId } = get();
      if (!bookId || !chapterId) {
        set({ preview: null });
        return;
      }
      try {
        const preview = await api.codexPreview(bookId, chapterId, tailText);
        set({ preview, error: null });
      } catch (err) {
        set({ preview: null, error: errorMessage(err) });
      }
    },

    saveEntity: async (bookId, input) => {
      const entity = await api.saveCodexEntity(bookId, input);
      await reload(bookId);
      return entity;
    },

    deleteEntity: async (id) => {
      await api.deleteCodexEntity(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveEntry: async (bookId, input) => {
      const entry = await api.saveCodexEntry(bookId, input);
      await reload(bookId);
      return entry;
    },

    deleteEntry: async (id) => {
      await api.deleteCodexEntry(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveRelation: async (bookId, input) => {
      const relation = await api.saveCodexRelation(bookId, input);
      await reload(bookId);
      return relation;
    },

    deleteRelation: async (id) => {
      await api.deleteCodexRelation(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveEvent: async (bookId, input) => {
      const event = await api.saveCodexEvent(bookId, input);
      await reload(bookId);
      return event;
    },

    deleteEvent: async (id) => {
      await api.deleteCodexEvent(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    decideProposal: async (bookId, proposalId, confirmed, patch) => {
      await api.decideCodexProposal(bookId, proposalId, {
        confirmed,
        patch: patch ?? null,
      });
      await reload(bookId);
    },

    extract: async (bookId, chapterId, chapterContent, modelId) => {
      set({ isExtracting: true });
      try {
        const proposals = await api.extractCodex(
          bookId,
          chapterId,
          chapterContent,
          modelId ?? null,
        );
        await reload(bookId);
        return proposals.length;
      } finally {
        set({ isExtracting: false });
      }
    },
  };
});
