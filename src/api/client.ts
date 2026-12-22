/**
 * 数据访问层。
 *
 * - 桌面端（Tauri）：invoke 到 Rust commands，数据落 SQLite。
 * - 浏览器预览（Vite）：走 localStorage 假实现，仅用于看版面与交互，
 *   不代表真实持久化结果。README 里写明了这一点。
 */

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  AppInfo,
  Book,
  BookInput,
  Chapter,
  ChapterUpdate,
  GenerationRequest,
  GenerationResult,
  Model,
  ModelInput,
  Provider,
  ProviderInput,
  ProviderWithModels,
  RemoteModel,
  UsageRecord,
} from './types';

export const isTauri =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

const now = () => new Date().toISOString();
const newId = () =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `id-${Math.random().toString(16).slice(2)}`;

interface MockDb {
  providers: ProviderWithModels[];
  books: Book[];
  chapters: Record<string, Chapter[]>;
}

const MOCK_KEY = 'writers-studio.mock.v1';

function loadMock(): MockDb {
  try {
    const raw = localStorage.getItem(MOCK_KEY);
    if (raw) return JSON.parse(raw) as MockDb;
  } catch {
    // 损坏的本地数据直接重置，避免预览页打不开。
  }
  return { providers: [], books: [], chapters: {} };
}

function saveMock(db: MockDb) {
  localStorage.setItem(MOCK_KEY, JSON.stringify(db));
}

const REMOTE_FALLBACK: RemoteModel[] = [
  { id: 'deepseek-chat', ownedBy: 'deepseek' },
  { id: 'deepseek-reasoner', ownedBy: 'deepseek' },
  { id: 'gpt-4o-mini', ownedBy: 'openai' },
  { id: 'qwen-plus', ownedBy: 'aliyun' },
];

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

const tauriApi = {
  appInfo: () => call<AppInfo>('app_info'),
  listProviders: () => call<ProviderWithModels[]>('list_providers'),
  saveProvider: (input: ProviderInput) =>
    call<Provider>('save_provider', { input }),
  deleteProvider: (id: string) => call<void>('delete_provider', { id }),
  saveModel: (input: ModelInput) => call<Model>('save_model', { input }),
  deleteModel: (id: string) => call<void>('delete_model', { id }),
  fetchRemoteModels: (providerId: string) =>
    call<RemoteModel[]>('fetch_remote_models', { providerId }),
  listBooks: () => call<Book[]>('list_books'),
  createBook: (input: BookInput) => call<Book>('create_book', { input }),
  deleteBook: (id: string) => call<void>('delete_book', { id }),
  listChapters: (bookId: string) =>
    call<Chapter[]>('list_chapters', { bookId }),
  createChapter: (bookId: string, title?: string | null) =>
    call<Chapter>('create_chapter', { bookId, title: title ?? null }),
  updateChapter: (id: string, input: ChapterUpdate) =>
    call<Chapter>('update_chapter', { id, input }),
  generateStream: async (
    generationId: string,
    request: GenerationRequest,
    onDelta: (delta: string) => void,
  ) => {
    const unlisten = await listen<{ generationId: string; delta: string }>(
      'ai://chunk',
      (event) => {
        if (event.payload.generationId === generationId) {
          onDelta(event.payload.delta);
        }
      },
    );
    try {
      return await call<GenerationResult>('generate_stream', {
        generationId,
        request,
      });
    } finally {
      unlisten();
    }
  },
  cancelGeneration: (generationId: string) =>
    call<void>('cancel_generation', { generationId }),
};

const mockStreams = new Map<string, { cancelled: boolean }>();
const USAGE_KEY = 'writers-studio.usage.v1';
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function pickMockModel(db: MockDb, modelId?: string | null) {
  const pairs = db.providers.flatMap((group) =>
    group.models.map((model) => ({ group, model })),
  );
  if (modelId) {
    const picked = pairs.find((item) => item.model.id === modelId);
    if (picked) return picked;
  }
  return pairs.find((item) => item.model.isDefault) ?? pairs[0] ?? null;
}

function mockReply(request: GenerationRequest): string {
  const selection = request.selection?.trim();
  switch (request.action) {
    case 'continue':
      return '雪光落在窗棂上，像撒了一层薄盐。沈砚把那半枚青铜钥匙举到灯下，缺口处的纹路忽然与记忆里某个画面重合。走廊尽头传来脚步声，不急不缓，恰好停在门外。他没有回头，只把钥匙攥紧，听见自己的呼吸一点点沉下去。';
    case 'consistency':
      return '一致性检查：\n1. 「青铜钥匙」的缺口方向与第三章描述一致，未发现矛盾。\n2. 时间线仍是雪夜，前文提过「天亮前必须出城」，建议续写时呼应。\n3. 人物称呼统一为「沈砚」，没有混用字号。';
    case 'polish':
      return selection
        ? `雪落下来的时候，${selection.replace(/^他/, '沈砚')}，凉意顺着指缝一路钻到腕骨。`
        : '雪落下来的时候，沈砚正把那半枚青铜钥匙按进掌心，凉意顺着指缝一路钻到腕骨。';
    default:
      return `就「${request.prompt}」，我的建议是：先让冲突落到一个具体物件上，再让人物做一次不可逆的选择。这样下一段既有推进，也留得住悬念。`;
  }
}

const mockApi: typeof tauriApi = {
  appInfo: async () => ({
    dataDir: '浏览器预览（localStorage mock）',
    dbPath: 'localStorage://writers-studio.mock.v1',
    platform: 'browser',
  }),
  listProviders: async () => loadMock().providers,
  saveProvider: async (input) => {
    const db = loadMock();
    const existing = input.id
      ? db.providers.find((group) => group.provider.id === input.id)
      : undefined;
    const provider: Provider = {
      id: existing?.provider.id ?? newId(),
      name: input.name.trim(),
      kind: input.kind || 'openai-compatible',
      baseUrl: input.baseUrl.trim().replace(/\/+$/, ''),
      hasApiKey: Boolean(input.apiKey) || Boolean(existing?.provider.hasApiKey),
      createdAt: existing?.provider.createdAt ?? now(),
      updatedAt: now(),
    };
    if (existing) {
      existing.provider = provider;
    } else {
      db.providers.push({ provider, models: [] });
    }
    saveMock(db);
    return provider;
  },
  deleteProvider: async (id) => {
    const db = loadMock();
    db.providers = db.providers.filter((group) => group.provider.id !== id);
    saveMock(db);
  },
  saveModel: async (input) => {
    const db = loadMock();
    const group = db.providers.find(
      (item) => item.provider.id === input.providerId,
    );
    if (!group) throw { code: 'not_found', message: '供应商不存在' };
    const existing = input.id
      ? group.models.find((model) => model.id === input.id)
      : undefined;
    const model: Model = {
      id: existing?.id ?? newId(),
      providerId: input.providerId,
      name: input.name.trim(),
      displayName: input.displayName.trim() || input.name.trim(),
      contextWindow: input.contextWindow,
      temperature: input.temperature,
      isDefault: input.isDefault,
    };
    if (input.isDefault) {
      group.models = group.models.map((item) => ({
        ...item,
        isDefault: item.id === model.id,
      }));
    }
    const index = group.models.findIndex((item) => item.id === model.id);
    if (index >= 0) group.models[index] = model;
    else group.models.push(model);
    saveMock(db);
    return model;
  },
  deleteModel: async (id) => {
    const db = loadMock();
    db.providers = db.providers.map((group) => ({
      ...group,
      models: group.models.filter((model) => model.id !== id),
    }));
    saveMock(db);
  },
  fetchRemoteModels: async () => {
    await new Promise((resolve) => setTimeout(resolve, 300));
    return REMOTE_FALLBACK;
  },
  listBooks: async () => {
    const db = loadMock();
    // 章节数始终以 chapters 表为准，避免 mock 数据漂移。
    return db.books.map((book) => ({
      ...book,
      chapterCount: (db.chapters[book.id] ?? []).length,
    }));
  },
  createBook: async (input) => {
    const db = loadMock();
    const book: Book = {
      id: newId(),
      title: input.title.trim(),
      subtitle: input.subtitle?.trim() || null,
      synopsis: input.synopsis?.trim() || null,
      status: 'draft',
      chapterCount: 1,
      createdAt: now(),
      updatedAt: now(),
    };
    db.books.unshift(book);
    // 与 Rust 侧一致：新书自带第 1 章。
    db.chapters[book.id] = [
      {
        id: newId(),
        bookId: book.id,
        title: '未命名',
        orderIndex: 0,
        content: '',
        wordCount: 0,
        status: 'draft',
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    saveMock(db);
    return book;
  },
  deleteBook: async (id) => {
    const db = loadMock();
    db.books = db.books.filter((book) => book.id !== id);
    delete db.chapters[id];
    saveMock(db);
  },
  listChapters: async (bookId) => loadMock().chapters[bookId] ?? [],
  createChapter: async (bookId, title) => {
    const db = loadMock();
    if (!db.books.some((book) => book.id === bookId)) {
      throw { code: 'not_found', message: '书籍不存在' };
    }
    const list = db.chapters[bookId] ?? [];
    const chapter: Chapter = {
      id: newId(),
      bookId,
      title: title?.trim() || '未命名',
      orderIndex: list.length,
      content: '',
      wordCount: 0,
      status: 'draft',
      createdAt: now(),
      updatedAt: now(),
    };
    db.chapters[bookId] = [...list, chapter];
    saveMock(db);
    return chapter;
  },
  updateChapter: async (id, input) => {
    const db = loadMock();
    let found: Chapter | null = null;
    for (const bookId of Object.keys(db.chapters)) {
      const list = db.chapters[bookId];
      const index = list.findIndex((chapter) => chapter.id === id);
      if (index < 0) continue;
      if (input.status && !['draft', 'revise', 'final'].includes(input.status)) {
        throw { code: 'validation', message: '未知章节状态' };
      }
      const content = input.content ?? list[index].content;
      const updated: Chapter = {
        ...list[index],
        title: input.title?.trim() || list[index].title,
        content,
        wordCount: input.content
          ? [...content].filter((ch) => !/\s/.test(ch)).length
          : list[index].wordCount,
        status: input.status ?? list[index].status,
        updatedAt: now(),
      };
      list[index] = updated;
      found = updated;
      break;
    }
    if (!found) throw { code: 'not_found', message: '章节不存在' };
    saveMock(db);
    return found;
  },
  generateStream: async (generationId, request, onDelta) => {
    const db = loadMock();
    const picked = pickMockModel(db, request.modelId);
    if (!picked) {
      throw { code: 'missing_model', message: '还没有配置模型，请先到设置页添加' };
    }
    if (!picked.group.provider.hasApiKey) {
      throw {
        code: 'invalid_key',
        message: `供应商「${picked.group.provider.name}」没有可用的 API Key`,
      };
    }

    const text = mockReply(request);
    const started = Date.now();
    mockStreams.set(generationId, { cancelled: false });
    let content = '';
    for (let index = 0; index < text.length; index += 5) {
      if (mockStreams.get(generationId)?.cancelled) break;
      await sleep(40);
      const delta = text.slice(index, index + 5);
      content += delta;
      onDelta(delta);
    }
    const cancelled = Boolean(mockStreams.get(generationId)?.cancelled);
    mockStreams.delete(generationId);

    const promptTokens = Math.max(
      1,
      Math.ceil(((request.chapterContent?.length ?? 0) + request.prompt.length + 200) / 1.6),
    );
    const completionTokens = Math.ceil(content.length / 1.6);
    const usage: UsageRecord = {
      id: newId(),
      providerId: picked.group.provider.id,
      modelId: picked.model.id,
      modelName: picked.model.name,
      bookId: request.bookId,
      chapterId: request.chapterId,
      action: request.action,
      status: cancelled ? 'cancelled' : 'ok',
      promptTokens,
      completionTokens,
      totalTokens: promptTokens + completionTokens,
      createdAt: now(),
    };
    try {
      const rows = JSON.parse(
        localStorage.getItem(USAGE_KEY) ?? '[]',
      ) as UsageRecord[];
      localStorage.setItem(USAGE_KEY, JSON.stringify([usage, ...rows].slice(0, 200)));
    } catch {
      // 预览环境的用量只是演示，写入失败不影响对话。
    }

    return {
      content,
      model: picked.model.name,
      promptTokens,
      completionTokens,
      elapsedMs: Date.now() - started,
      usageId: usage.id,
      cancelled,
    };
  },
  cancelGeneration: async (generationId) => {
    const entry = mockStreams.get(generationId);
    if (entry) entry.cancelled = true;
  },
};

export const api = isTauri ? tauriApi : mockApi;

/** 把 Rust 的 { code, message } 或任意异常转成可展示文案。 */
export function errorMessage(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object' && 'message' in error) {
    return String((error as { message: unknown }).message);
  }
  return '操作失败，请查看控制台日志';
}
