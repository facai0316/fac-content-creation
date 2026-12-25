import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  CodexEntry,
  CodexStyleProfile,
  CodexStyleProfileInput,
  CodexStyleSample,
  CodexStyleSampleInput,
} from '../api/types';

type StyleState = {
  /** 当前已加载的书；换书由 loadBook 重置。 */
  bookId: string | null;
  /** 每书一份的文风档案；没有时为 null。 */
  profile: CodexStyleProfile | null;
  samples: CodexStyleSample[];
  /** 0007 迁移留在原表的文风条目（只读，交给作者处理）。 */
  legacyEntries: CodexEntry[];
  isLoading: boolean;
  error: string | null;
  loadBook: (bookId: string | null) => Promise<void>;
  saveProfile: (
    bookId: string,
    input: CodexStyleProfileInput,
  ) => Promise<CodexStyleProfile>;
  saveSample: (bookId: string, input: CodexStyleSampleInput) => Promise<CodexStyleSample>;
  deleteSample: (id: string) => Promise<void>;
};

/** 文风 store：文风档案、样章（每书最多 1 段启用）与未迁移的旧文风条目。 */
export const useStyleStore = create<StyleState>()((set, get) => {
  const reload = async (bookId: string) => {
    try {
      const [profile, samples, legacyEntries] = await Promise.all([
        api.codexStyleProfile(bookId),
        api.codexStyleSamples(bookId),
        api.codexLegacyStyleEntries(bookId),
      ]);
      set({ profile, samples, legacyEntries, error: null });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  };

  return {
    bookId: null,
    profile: null,
    samples: [],
    legacyEntries: [],
    isLoading: false,
    error: null,

    loadBook: async (bookId) => {
      if (!bookId) {
        set({ bookId: null, profile: null, samples: [], legacyEntries: [] });
        return;
      }
      set({ bookId, isLoading: true });
      await reload(bookId);
      set({ isLoading: false });
    },

    saveProfile: async (bookId, input) => {
      const profile = await api.saveCodexStyleProfile(bookId, input);
      set({ profile });
      return profile;
    },

    saveSample: async (bookId, input) => {
      const sample = await api.saveCodexStyleSample(bookId, input);
      await reload(bookId);
      return sample;
    },

    deleteSample: async (id) => {
      await api.deleteCodexStyleSample(id);
      const { bookId } = get();
      if (bookId) await reload(bookId);
    },
  };
});
