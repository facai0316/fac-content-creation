import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  CodexAlias,
  CodexAliasInput,
  CodexEntity,
  CodexEntityInput,
  CodexEntry,
  CodexEntryInput,
  CodexEvent,
  CodexEventInput,
  CodexFact,
  CodexFactInput,
  CodexKnowledge,
  CodexKnowledgeInput,
  CodexOptions,
  CodexOptionsInput,
  CodexPreview,
  CodexRelation,
  CodexRelationInput,
  CodexState,
  CodexStateInput,
  CodexThread,
  CodexThreadInput,
} from '../api/types';

type CodexStoreState = {
  /** 当前已加载的书；换书由 loadBook 重置。 */
  bookId: string | null;
  entities: CodexEntity[];
  entries: CodexEntry[];
  relations: CodexRelation[];
  events: CodexEvent[];
  aliases: CodexAlias[];
  facts: CodexFact[];
  states: CodexState[];
  threads: CodexThread[];
  knowledge: CodexKnowledge[];
  options: CodexOptions | null;
  /** 本章注入预览：所见即所得「AI 现在知道什么」。 */
  preview: CodexPreview | null;
  isLoading: boolean;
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
  saveAlias: (bookId: string, input: CodexAliasInput) => Promise<CodexAlias>;
  deleteAlias: (id: string) => Promise<void>;
  saveFact: (bookId: string, input: CodexFactInput) => Promise<CodexFact>;
  deleteFact: (id: string) => Promise<void>;
  saveState: (bookId: string, input: CodexStateInput) => Promise<CodexState>;
  deleteState: (id: string) => Promise<void>;
  saveThread: (bookId: string, input: CodexThreadInput) => Promise<CodexThread>;
  deleteThread: (id: string) => Promise<void>;
  saveKnowledge: (bookId: string, input: CodexKnowledgeInput) => Promise<CodexKnowledge>;
  deleteKnowledge: (id: string) => Promise<void>;
  saveOptions: (bookId: string, input: CodexOptionsInput) => Promise<CodexOptions>;
};

function resetBooks() {
  return {
    bookId: null,
    entities: [],
    entries: [],
    relations: [],
    events: [],
    aliases: [],
    facts: [],
    states: [],
    threads: [],
    knowledge: [],
    options: null,
    preview: null,
  };
}

/**
 * 设定集 store（事实与剧情账）：实体 / 条目 / 关系 / 事件 / 别名 / 事实 /
 * 状态 / 剧情线 / 知情 / 书级选项，加本章注入预览。提案走 proposalStore，
 * 作战图与章摘要走 chapterPlanStore，文风走 styleStore。
 */
export const useCodexStore = create<CodexStoreState>()((set, get) => {
  const reload = async (bookId: string) => {
    try {
      const [entities, entries, relations, events, aliases, facts, states, threads, knowledge, options] =
        await Promise.all([
          api.listCodexEntities(bookId),
          api.listCodexEntries(bookId),
          api.listCodexRelations(bookId),
          api.listCodexEvents(bookId),
          api.codexAliases(bookId),
          api.codexFacts(bookId),
          api.codexStates(bookId),
          api.codexThreads(bookId),
          api.codexKnowledge(bookId),
          api.codexOptions(bookId),
        ]);
      set({
        entities,
        entries,
        relations,
        events,
        aliases,
        facts,
        states,
        threads,
        knowledge,
        options,
        error: null,
      });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  };

  const saved = async <T>(bookId: string, value: T): Promise<T> => {
    await reload(bookId);
    return value;
  };

  return {
    ...resetBooks(),
    isLoading: false,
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

    saveEntity: async (bookId, input) =>
      saved(bookId, await api.saveCodexEntity(bookId, input)),

    deleteEntity: async (id) => {
      await api.deleteCodexEntity(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveEntry: async (bookId, input) =>
      saved(bookId, await api.saveCodexEntry(bookId, input)),

    deleteEntry: async (id) => {
      await api.deleteCodexEntry(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveRelation: async (bookId, input) =>
      saved(bookId, await api.saveCodexRelation(bookId, input)),

    deleteRelation: async (id) => {
      await api.deleteCodexRelation(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveEvent: async (bookId, input) =>
      saved(bookId, await api.saveCodexEvent(bookId, input)),

    deleteEvent: async (id) => {
      await api.deleteCodexEvent(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveAlias: async (bookId, input) =>
      saved(bookId, await api.saveCodexAlias(bookId, input)),

    deleteAlias: async (id) => {
      await api.deleteCodexAlias(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveFact: async (bookId, input) =>
      saved(bookId, await api.saveCodexFact(bookId, input)),

    deleteFact: async (id) => {
      await api.deleteCodexFact(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveState: async (bookId, input) =>
      saved(bookId, await api.saveCodexState(bookId, input)),

    deleteState: async (id) => {
      await api.deleteCodexState(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveThread: async (bookId, input) =>
      saved(bookId, await api.saveCodexThread(bookId, input)),

    deleteThread: async (id) => {
      await api.deleteCodexThread(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveKnowledge: async (bookId, input) =>
      saved(bookId, await api.saveCodexKnowledge(bookId, input)),

    deleteKnowledge: async (id) => {
      await api.deleteCodexKnowledge(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },

    saveOptions: async (bookId, input) => {
      const options = await api.saveCodexOptions(bookId, input);
      set({ options });
      return options;
    },
  };
});
