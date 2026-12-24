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
  AgentStep,
  AppInfo,
  Book,
  BookInput,
  Chapter,
  ChapterUpdate,
  CodexEntity,
  CodexEntityInput,
  CodexEntry,
  CodexEntryInput,
  CodexEvent,
  CodexEventInput,
  CodexPreview,
  CodexProposal,
  CodexProposalDecision,
  CodexRelation,
  CodexRelationInput,
  GenerationRequest,
  GenerationResult,
  Model,
  ModelInput,
  ModelPreferences,
  ModelSlot,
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
  codexEntities: Record<string, CodexEntity[]>;
  codexEntries: Record<string, CodexEntry[]>;
  codexRelations: Record<string, CodexRelation[]>;
  codexEvents: Record<string, CodexEvent[]>;
  codexProposals: Record<string, CodexProposal[]>;
  modelPreferences: ModelPreferences;
}

const EMPTY_PREFERENCES: ModelPreferences = {
  discuss: null,
  write: null,
  extract: null,
  omni: null,
};

const MOCK_KEY = 'writers-studio.mock.v1';

function loadMock(): MockDb {
  try {
    const raw = localStorage.getItem(MOCK_KEY);
    if (raw) {
      const db = JSON.parse(raw) as MockDb;
      return {
        providers: db.providers ?? [],
        books: db.books ?? [],
        chapters: db.chapters ?? {},
        codexEntities: db.codexEntities ?? {},
        codexEntries: db.codexEntries ?? {},
        codexRelations: db.codexRelations ?? {},
        codexEvents: db.codexEvents ?? {},
        codexProposals: db.codexProposals ?? {},
        modelPreferences: db.modelPreferences ?? EMPTY_PREFERENCES,
      };
    }
  } catch {
    // 损坏的本地数据直接重置，避免预览页打不开。
  }
  return {
    providers: [],
    books: [],
    chapters: {},
    codexEntities: {},
    codexEntries: {},
    codexRelations: {},
    codexEvents: {},
    codexProposals: {},
    modelPreferences: EMPTY_PREFERENCES,
  };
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
  getModelPreferences: () => call<ModelPreferences>('get_model_preferences'),
  setModelPreference: (slot: ModelSlot, modelId: string | null) =>
    call<void>('set_model_preference', { slot, modelId }),
  fetchRemoteModels: (providerId: string) =>
    call<RemoteModel[]>('fetch_remote_models', { providerId }),
  listBooks: () => call<Book[]>('list_books'),
  createBook: (input: BookInput) => call<Book>('create_book', { input }),
  updateBook: (id: string, input: BookInput) =>
    call<Book>('update_book', { id, input }),
  deleteBook: (id: string) => call<void>('delete_book', { id }),
  listChapters: (bookId: string) =>
    call<Chapter[]>('list_chapters', { bookId }),
  createChapter: (bookId: string, title?: string | null) =>
    call<Chapter>('create_chapter', { bookId, title: title ?? null }),
  updateChapter: (id: string, input: ChapterUpdate) =>
    call<Chapter>('update_chapter', { id, input }),
  listCodexEntities: (bookId: string) =>
    call<CodexEntity[]>('list_codex_entities', { bookId }),
  saveCodexEntity: (bookId: string, input: CodexEntityInput) =>
    call<CodexEntity>('save_codex_entity', { bookId, input }),
  deleteCodexEntity: (id: string) => call<void>('delete_codex_entity', { id }),
  listCodexEntries: (bookId: string) =>
    call<CodexEntry[]>('list_codex_entries', { bookId }),
  saveCodexEntry: (bookId: string, input: CodexEntryInput) =>
    call<CodexEntry>('save_codex_entry', { bookId, input }),
  deleteCodexEntry: (id: string) => call<void>('delete_codex_entry', { id }),
  listCodexRelations: (bookId: string) =>
    call<CodexRelation[]>('list_codex_relations', { bookId }),
  saveCodexRelation: (bookId: string, input: CodexRelationInput) =>
    call<CodexRelation>('save_codex_relation', { bookId, input }),
  deleteCodexRelation: (id: string) =>
    call<void>('delete_codex_relation', { id }),
  listCodexEvents: (bookId: string) =>
    call<CodexEvent[]>('list_codex_events', { bookId }),
  saveCodexEvent: (bookId: string, input: CodexEventInput) =>
    call<CodexEvent>('save_codex_event', { bookId, input }),
  deleteCodexEvent: (id: string) => call<void>('delete_codex_event', { id }),
  listCodexProposals: (bookId: string) =>
    call<CodexProposal[]>('list_codex_proposals', { bookId }),
  decideCodexProposal: (bookId: string, proposalId: string, decision: CodexProposalDecision) =>
    call<void>('decide_codex_proposal', { bookId, proposalId, decision }),
  extractCodex: (bookId: string, chapterId: string, chapterContent: string) =>
    call<CodexProposal[]>('extract_codex', {
      bookId,
      chapterId,
      chapterContent,
    }),
  codexPreview: (bookId: string, chapterId: string, tailText: string) =>
    call<CodexPreview>('codex_preview', { bookId, chapterId, tailText }),
  generateStream: async (
    generationId: string,
    request: GenerationRequest,
    onDelta: (delta: string) => void,
    onStep?: (step: AgentStep) => void,
  ) => {
    const unlistenChunk = await listen<{ generationId: string; delta: string }>(
      'ai://chunk',
      (event) => {
        if (event.payload.generationId === generationId) {
          onDelta(event.payload.delta);
        }
      },
    );
    const unlistenStep = await listen<AgentStep>('ai://step', (event) => {
      if (
        onStep &&
        event.payload.generationId === generationId
      ) {
        onStep(event.payload);
      }
    });
    try {
      return await call<GenerationResult>('generate_stream', {
        generationId,
        request,
      });
    } finally {
      unlistenChunk();
      unlistenStep();
    }
  },
  cancelGeneration: (generationId: string) =>
    call<void>('cancel_generation', { generationId }),
};

const mockStreams = new Map<string, { cancelled: boolean }>();const USAGE_KEY = 'writers-studio.usage.v1';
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
    case 'setup':
      return '已整理这份世界观：核心冲突是灵气枯竭下的资源争夺，主要势力三方并立。建议先确认人物与势力提案，再补事件脉络。';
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

// ---------- mock 设定集 ----------

function mockEntityList(db: MockDb, bookId: string): CodexEntity[] {
  return db.codexEntities[bookId] ?? [];
}

function mockFindEntity(db: MockDb, bookId: string, name: string): CodexEntity | undefined {
  const target = name.trim().toLowerCase();
  return mockEntityList(db, bookId).find(
    (entity) =>
      entity.name.toLowerCase() === target ||
      entity.aliases.some((alias) => alias.trim().toLowerCase() === target),
  );
}

function mockMaterialize(db: MockDb, bookId: string, payload: CodexProposal['payload']) {
  if (payload.type === 'entity_edit') {
    const entity = mockFindEntity(db, bookId, payload.name);
    if (!entity) throw { code: 'validation', message: `实体「${payload.name}」不存在` };
    const aliases = payload.aliases?.filter((alias) => alias.trim()) ?? null;
    const updated: CodexEntity = {
      ...entity,
      name: payload.newName?.trim() || entity.name,
      category: payload.category ?? entity.category,
      aliases: aliases ?? entity.aliases,
      summary: payload.summary?.trim() ?? entity.summary,
      updatedAt: now(),
    };
    db.codexEntities[bookId] = mockEntityList(db, bookId).map((item) =>
      item.id === entity.id ? updated : item,
    );
    return;
  }
  if (payload.type === 'entity_delete') {
    const entity = mockFindEntity(db, bookId, payload.name);
    if (!entity) throw { code: 'validation', message: `实体「${payload.name}」不存在` };
    db.codexEntities[bookId] = mockEntityList(db, bookId).filter((item) => item.id !== entity.id);
    for (const key of ['codexEntries', 'codexRelations', 'codexEvents'] as const) {
      db[key][bookId] = (db[key][bookId] ?? []).filter(
        (item: { entityId?: string | null; fromId?: string; toId?: string }) =>
          item.entityId !== entity.id && item.fromId !== entity.id && item.toId !== entity.id,
      );
    }
    return;
  }
  if (payload.type === 'entry_edit' || payload.type === 'entry_delete') {
    const entity = mockFindEntity(db, bookId, payload.entityName);
    if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    const list = db.codexEntries[bookId] ?? [];
    const targets = list.filter(
      (entry) => entry.entityId === entity.id && entry.title === payload.title && entry.toChapter === null,
    );
    if (targets.length === 0) {
      throw { code: 'validation', message: `实体「${payload.entityName}」没有未过期的「${payload.title}」条目` };
    }
    db.codexEntries[bookId] =
      payload.type === 'entry_delete'
        ? list.filter((entry) => !targets.some((target) => target.id === entry.id))
        : list.map((entry) =>
            targets.some((target) => target.id === entry.id)
              ? {
                  ...entry,
                  title: payload.newTitle?.trim() || entry.title,
                  kind: payload.kind ?? entry.kind,
                  content: payload.content?.trim() ?? entry.content,
                  updatedAt: now(),
                }
              : entry,
          );
    return;
  }
  if (payload.type === 'relation_edit' || payload.type === 'relation_delete') {
    const from = mockFindEntity(db, bookId, payload.fromName);
    const to = mockFindEntity(db, bookId, payload.toName);
    if (!from || !to) throw { code: 'validation', message: '关系两端实体不存在' };
    const list = db.codexRelations[bookId] ?? [];
    const targets = list.filter(
      (relation) =>
        relation.toChapter === null &&
        relation.relation === payload.relation &&
        ((relation.fromId === from.id && relation.toId === to.id) ||
          (relation.fromId === to.id && relation.toId === from.id)),
    );
    if (targets.length === 0) {
      throw { code: 'validation', message: `两实体之间没有「${payload.relation}」的有效关系` };
    }
    db.codexRelations[bookId] =
      payload.type === 'relation_delete'
        ? list.filter((relation) => !targets.some((target) => target.id === relation.id))
        : list.map((relation) =>
            targets.some((target) => target.id === relation.id)
              ? {
                  ...relation,
                  relation: payload.newRelation?.trim() || relation.relation,
                  kind: payload.kind ?? relation.kind,
                  note: payload.note?.trim() ?? relation.note,
                  updatedAt: now(),
                }
              : relation,
          );
    return;
  }
  if (payload.type === 'event_edit' || payload.type === 'event_delete') {
    const entity = mockFindEntity(db, bookId, payload.entityName);
    if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    const list = db.codexEvents[bookId] ?? [];
    const targets = list.filter((event) => event.entityId === entity.id && event.title === payload.title);
    if (targets.length === 0) {
      throw { code: 'validation', message: `实体「${payload.entityName}」没有「${payload.title}」事件` };
    }
    db.codexEvents[bookId] =
      payload.type === 'event_delete'
        ? list.filter((event) => !targets.some((target) => target.id === event.id))
        : list.map((event) =>
            targets.some((target) => target.id === event.id)
              ? {
                  ...event,
                  title: payload.newTitle?.trim() || event.title,
                  kind: payload.kind ?? event.kind,
                  detail: payload.detail?.trim() ?? event.detail,
                  chapterIndex: payload.chapterIndex ?? event.chapterIndex,
                  storyTime: payload.storyTime?.trim() ?? event.storyTime,
                  updatedAt: now(),
                }
              : event,
          );
    return;
  }
  if (payload.type === 'entity') {
    const entity: CodexEntity = {
      id: newId(),
      bookId,
      category: payload.category,
      name: payload.name.trim(),
      aliases: payload.aliases.filter((alias) => alias.trim()),
      summary: payload.summary ?? '',
      status: 'active',
      isPinned: false,
      source: 'ai_extract',
      createdAt: now(),
      updatedAt: now(),
    };
    db.codexEntities[bookId] = [...mockEntityList(db, bookId), entity];
    return;
  }
  if (payload.type === 'entry') {
    const entity = mockFindEntity(db, bookId, payload.entityName);
    if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    db.codexEntries[bookId] = [
      ...(db.codexEntries[bookId] ?? []),
      {
        id: newId(),
        bookId,
        entityId: entity.id,
        kind: payload.kind || 'profile',
        title: payload.title,
        content: payload.content ?? '',
        isPinned: false,
        fromChapter: payload.fromChapter ?? 0,
        toChapter: null,
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    return;
  }
  if (payload.type === 'relation') {
    const from = mockFindEntity(db, bookId, payload.fromName);
    const to = mockFindEntity(db, bookId, payload.toName);
    if (!from || !to) throw { code: 'validation', message: '关系两端实体不存在' };
    const list = db.codexRelations[bookId] ?? [];
    // 关系变更语义：关闭两实体间当前有效的旧行，再开新行。
    db.codexRelations[bookId] = list.map((relation) =>
      relation.toChapter === null &&
      ((relation.fromId === from.id && relation.toId === to.id) ||
        (relation.fromId === to.id && relation.toId === from.id))
        ? { ...relation, toChapter: Math.max(0, payload.fromChapter - 1), updatedAt: now() }
        : relation,
    );
    db.codexRelations[bookId] = [
      ...db.codexRelations[bookId],
      {
        id: newId(),
        bookId,
        fromId: from.id,
        toId: to.id,
        fromName: from.name,
        toName: to.name,
        relation: payload.relation,
        kind: payload.kind || 'social',
        note: payload.note ?? '',
        fromChapter: payload.fromChapter,
        toChapter: null,
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    return;
  }
  if (payload.type === 'entry_close') {
    const entity = mockFindEntity(db, bookId, payload.entityName);
    if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    db.codexEntries[bookId] = (db.codexEntries[bookId] ?? []).map((entry) =>
      entry.entityId === entity.id && entry.title === payload.title && entry.toChapter === null
        ? { ...entry, toChapter: payload.toChapter, updatedAt: now() }
        : entry,
    );
    return;
  }
  // event
  const entity = mockFindEntity(db, bookId, payload.entityName);
  if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
  db.codexEvents[bookId] = [
    ...(db.codexEvents[bookId] ?? []),
    {
      id: newId(),
      bookId,
      entityId: entity.id,
      entityName: entity.name,
      kind: payload.kind,
      title: payload.title,
      detail: payload.detail ?? '',
      chapterIndex: payload.chapterIndex,
      storyTime: payload.storyTime ?? '',
      importance: 0,
      createdAt: now(),
      updatedAt: now(),
    },
  ];
  if (payload.kind === 'death' || payload.kind === 'fall') {
    db.codexEntities[bookId] = mockEntityList(db, bookId).map((item) =>
      item.id === entity.id
        ? { ...item, status: payload.kind === 'death' ? 'dead' : 'destroyed', updatedAt: now() }
        : item,
    );
  }
}

/** 搭设 mock：把世界观描述拆成一批提案入队，返回提案数量。 */
function mockProposeSetup(db: MockDb, bookId: string): number {
  const chapterNumber =
    (Object.values(db.chapters).flat().at(-1)?.orderIndex ?? 0) + 1;
  const drafts: CodexProposal['payload'][] = [
    {
      type: 'entity',
      category: 'faction',
      name: '听风楼',
      aliases: ['风楼'],
      summary: '盘踞江北的情报组织，明面上做镖局生意',
    },
    {
      type: 'entity',
      category: 'character',
      name: '苏浅',
      aliases: [],
      summary: '听风楼的少主，精通易容与追踪',
    },
    {
      type: 'relation',
      fromName: '苏浅',
      toName: '听风楼',
      relation: '少主',
      kind: 'belonging',
      note: '',
      fromChapter: 0,
    },
    {
      type: 'event',
      entityName: '听风楼',
      kind: 'found',
      title: '听风楼立楼',
      detail: '二十年前由上一代楼主创立',
      chapterIndex: null,
      storyTime: '前史',
    },
    {
      type: 'event',
      entityName: '苏浅',
      kind: 'join',
      title: '苏浅接手楼务',
      detail: '在主角入城前后开始活动',
      chapterIndex: chapterNumber,
      storyTime: '',
    },
  ];
  const list = db.codexProposals[bookId] ?? [];
  const inserted: CodexProposal[] = drafts.map((payload, index) => ({
    id: newId(),
    bookId,
    payload,
    evidence: index % 2 === 0 ? '世界观描述：势力设定' : '世界观描述：人物设定',
    duplicateOf: null,
    status: 'pending',
    source: 'chat',
    createdAt: now(),
    updatedAt: now(),
  }));
  db.codexProposals[bookId] = [...list, ...inserted];
  saveMock(db);
  return inserted.length;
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
    // 清理指向已删模型的管线默认配置。
    db.modelPreferences = Object.fromEntries(
      Object.entries(db.modelPreferences).map(([slot, modelId]) => [
        slot,
        modelId === id ? null : modelId,
      ]),
    ) as ModelPreferences;
    saveMock(db);
  },
  getModelPreferences: async () => loadMock().modelPreferences,
  setModelPreference: async (slot, modelId) => {
    const db = loadMock();
    if (modelId) {
      const exists = db.providers.some((group) =>
        group.models.some((model) => model.id === modelId),
      );
      if (!exists) throw { code: 'not_found', message: `模型 ${modelId}` };
    }
    db.modelPreferences = { ...db.modelPreferences, [slot]: modelId };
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
  updateBook: async (id, input) => {
    const db = loadMock();
    const existing = db.books.find((book) => book.id === id);
    if (!existing) throw { code: 'not_found', message: `书籍 ${id}` };
    const title = input.title.trim();
    if (!title) throw { code: 'validation', message: '书名不能为空' };
    const updated: Book = {
      ...existing,
      title,
      subtitle: input.subtitle?.trim() || null,
      synopsis: input.synopsis?.trim() || null,
      updatedAt: now(),
    };
    // 列表按 updated_at 倒序，与 Rust 侧 ORDER BY 保持一致。
    db.books = [
      updated,
      ...db.books.filter((book) => book.id !== id),
    ];
    saveMock(db);
    return updated;
  },
  deleteBook: async (id) => {
    const db = loadMock();
    db.books = db.books.filter((book) => book.id !== id);
    delete db.chapters[id];
    delete db.codexEntities[id];
    delete db.codexEntries[id];
    delete db.codexRelations[id];
    delete db.codexEvents[id];
    delete db.codexProposals[id];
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
  listCodexEntities: async (bookId) => mockEntityList(loadMock(), bookId),
  saveCodexEntity: async (bookId, input) => {
    const db = loadMock();
    const list = mockEntityList(db, bookId);
    const aliases = input.aliases
      .map((alias) => alias.trim())
      .filter(Boolean);
    const existing = input.id ? list.find((entity) => entity.id === input.id) : undefined;
    if (existing) {
      const updated: CodexEntity = {
        ...existing,
        category: input.category,
        name: input.name.trim(),
        aliases,
        summary: input.summary?.trim() ?? existing.summary,
        status: input.status ?? existing.status,
        isPinned: input.isPinned ?? existing.isPinned,
        updatedAt: now(),
      };
      db.codexEntities[bookId] = list.map((entity) =>
        entity.id === updated.id ? updated : entity,
      );
      saveMock(db);
      return updated;
    }
    if (list.some((entity) => entity.name === input.name.trim())) {
      throw { code: 'validation', message: '这本书里已有同名实体' };
    }
    const entity: CodexEntity = {
      id: newId(),
      bookId,
      category: input.category,
      name: input.name.trim(),
      aliases,
      summary: input.summary?.trim() ?? '',
      status: input.status ?? 'active',
      isPinned: input.isPinned ?? false,
      source: 'manual',
      createdAt: now(),
      updatedAt: now(),
    };
    db.codexEntities[bookId] = [...list, entity];
    saveMock(db);
    return entity;
  },
  deleteCodexEntity: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexEntities)) {
      db.codexEntities[bookId] = db.codexEntities[bookId].filter(
        (entity) => entity.id !== id,
      );
    }
    for (const bookId of Object.keys(db.codexEntries)) {
      db.codexEntries[bookId] = db.codexEntries[bookId].filter(
        (entry) => entry.entityId !== id,
      );
    }
    for (const bookId of Object.keys(db.codexRelations)) {
      db.codexRelations[bookId] = db.codexRelations[bookId].filter(
        (relation) => relation.fromId !== id && relation.toId !== id,
      );
    }
    for (const bookId of Object.keys(db.codexEvents)) {
      db.codexEvents[bookId] = db.codexEvents[bookId].filter(
        (event) => event.entityId !== id,
      );
    }
    saveMock(db);
  },
  listCodexEntries: async (bookId) => loadMock().codexEntries[bookId] ?? [],
  saveCodexEntry: async (bookId, input) => {
    const db = loadMock();
    const list = db.codexEntries[bookId] ?? [];
    const existing = input.id ? list.find((entry) => entry.id === input.id) : undefined;
    if (existing) {
      const updated: CodexEntry = {
        ...existing,
        entityId: input.entityId ?? null,
        kind: input.kind,
        title: input.title.trim(),
        content: input.content ?? existing.content,
        isPinned: input.isPinned ?? existing.isPinned,
        updatedAt: now(),
      };
      db.codexEntries[bookId] = list.map((entry) =>
        entry.id === updated.id ? updated : entry,
      );
      saveMock(db);
      return updated;
    }
    const entry: CodexEntry = {
      id: newId(),
      bookId,
      entityId: input.entityId ?? null,
      kind: input.kind,
      title: input.title.trim(),
      content: input.content ?? '',
      isPinned: input.isPinned ?? false,
      fromChapter: input.fromChapter ?? 0,
      toChapter: input.toChapter ?? null,
      createdAt: now(),
      updatedAt: now(),
    };
    db.codexEntries[bookId] = [...list, entry];
    saveMock(db);
    return entry;
  },
  deleteCodexEntry: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexEntries)) {
      db.codexEntries[bookId] = db.codexEntries[bookId].filter(
        (entry) => entry.id !== id,
      );
    }
    saveMock(db);
  },
  listCodexRelations: async (bookId) => loadMock().codexRelations[bookId] ?? [],
  saveCodexRelation: async (bookId, input) => {
    const db = loadMock();
    const entities = mockEntityList(db, bookId);
    const from = entities.find((entity) => entity.id === input.fromId);
    const to = entities.find((entity) => entity.id === input.toId);
    if (!from || !to) throw { code: 'validation', message: '关系两端实体不存在' };
    const list = db.codexRelations[bookId] ?? [];
    const existing = input.id ? list.find((relation) => relation.id === input.id) : undefined;
    if (existing) {
      const updated: CodexRelation = {
        ...existing,
        fromId: input.fromId,
        toId: input.toId,
        fromName: from.name,
        toName: to.name,
        relation: input.relation.trim(),
        kind: input.kind,
        note: input.note ?? existing.note,
        fromChapter: input.fromChapter ?? existing.fromChapter,
        updatedAt: now(),
      };
      db.codexRelations[bookId] = list.map((relation) =>
        relation.id === updated.id ? updated : relation,
      );
      saveMock(db);
      return updated;
    }
    const relation: CodexRelation = {
      id: newId(),
      bookId,
      fromId: from.id,
      toId: to.id,
      fromName: from.name,
      toName: to.name,
      relation: input.relation.trim(),
      kind: input.kind,
      note: input.note ?? '',
      fromChapter: input.fromChapter ?? 0,
      toChapter: null,
      createdAt: now(),
      updatedAt: now(),
    };
    db.codexRelations[bookId] = [...list, relation];
    saveMock(db);
    return relation;
  },
  deleteCodexRelation: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexRelations)) {
      db.codexRelations[bookId] = db.codexRelations[bookId].filter(
        (relation) => relation.id !== id,
      );
    }
    saveMock(db);
  },
  listCodexEvents: async (bookId) => loadMock().codexEvents[bookId] ?? [],
  saveCodexEvent: async (bookId, input) => {
    const db = loadMock();
    const entity = mockEntityList(db, bookId).find(
      (item) => item.id === input.entityId,
    );
    if (!entity) throw { code: 'validation', message: '实体不存在' };
    const list = db.codexEvents[bookId] ?? [];
    const existing = input.id ? list.find((event) => event.id === input.id) : undefined;
    if (existing) {
      const updated: CodexEvent = {
        ...existing,
        entityId: input.entityId,
        entityName: entity.name,
        kind: input.kind,
        title: input.title.trim(),
        detail: input.detail ?? existing.detail,
        chapterIndex: input.chapterIndex ?? existing.chapterIndex,
        storyTime: input.storyTime ?? existing.storyTime,
        importance: input.importance ?? existing.importance,
        updatedAt: now(),
      };
      db.codexEvents[bookId] = list.map((event) =>
        event.id === updated.id ? updated : event,
      );
      saveMock(db);
      return updated;
    }
    const event: CodexEvent = {
      id: newId(),
      bookId,
      entityId: entity.id,
      entityName: entity.name,
      kind: input.kind,
      title: input.title.trim(),
      detail: input.detail ?? '',
      chapterIndex: input.chapterIndex ?? null,
      storyTime: input.storyTime ?? '',
      importance: input.importance ?? 0,
      createdAt: now(),
      updatedAt: now(),
    };
    db.codexEvents[bookId] = [...list, event];
    saveMock(db);
    return event;
  },
  deleteCodexEvent: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexEvents)) {
      db.codexEvents[bookId] = db.codexEvents[bookId].filter(
        (event) => event.id !== id,
      );
    }
    saveMock(db);
  },
  listCodexProposals: async (bookId) =>
    (loadMock().codexProposals[bookId] ?? []).filter(
      (proposal) => proposal.status === 'pending',
    ),
  decideCodexProposal: async (bookId, proposalId, decision) => {
    const db = loadMock();
    const list = db.codexProposals[bookId] ?? [];
    const proposal = list.find((item) => item.id === proposalId);
    if (!proposal || proposal.status !== 'pending') {
      throw { code: 'validation', message: '提案不存在或已处理' };
    }
    if (decision.confirmed) {
      const payload = decision.patch ?? proposal.payload;
      mockMaterialize(db, bookId, payload);
    }
    db.codexProposals[bookId] = list.map((item) =>
      item.id === proposalId
        ? { ...item, status: decision.confirmed ? 'confirmed' : 'discarded', updatedAt: now() }
        : item,
    );
    saveMock(db);
  },
  extractCodex: async (bookId, chapterId, chapterContent) => {
    const db = loadMock();
    // 提取走自己的槽位默认模型，不跟随聊天面板的手动选择。
    const slotModelId = db.modelPreferences.extract;
    const picked =
      pickMockModel(db, slotModelId) ?? pickMockModel(db, null);
    if (!picked) {
      throw { code: 'missing_model', message: '还没有配置模型，请先到设置页添加' };
    }
    if (!picked.group.provider.hasApiKey) {
      throw {
        code: 'invalid_key',
        message: `供应商「${picked.group.provider.name}」没有可用的 API Key`,
      };
    }
    if (!chapterContent.trim()) {
      throw { code: 'validation', message: '本章还没有正文，无法提取设定' };
    }
    const chapter = Object.values(db.chapters)
      .flat()
      .find((item) => item.id === chapterId);
    const chapterNumber = (chapter?.orderIndex ?? 0) + 1;
    const drafts: CodexProposal['payload'][] = [
      {
        type: 'entity',
        category: 'character',
        name: '雪夜来客',
        aliases: [],
        summary: '本章门口出现的新人物，身份未明',
      },
      {
        type: 'event',
        entityName: '雪夜来客',
        kind: 'join',
        title: '首次登场',
        detail: '在雪夜抵达主角住处',
        chapterIndex: chapterNumber,
        storyTime: '',
      },
    ];
    const list = db.codexProposals[bookId] ?? [];
    const inserted: CodexProposal[] = drafts.map((payload, index) => ({
      id: newId(),
      bookId,
      payload,
      evidence: index === 0 ? '走廊尽头传来脚步声' : '恰好停在门外',
      duplicateOf: null,
      status: 'pending',
      source: 'extract',
      createdAt: now(),
      updatedAt: now(),
    }));
    db.codexProposals[bookId] = [...list, ...inserted];
    saveMock(db);
    return inserted;
  },
  codexPreview: async (bookId, chapterId, tailText) => {
    const db = loadMock();
    const chapter = Object.values(db.chapters)
      .flat()
      .find((item) => item.id === chapterId);
    const chapterNumber = (chapter?.orderIndex ?? 0) + 1;
    const tail = tailText.toLowerCase();
    const bundles = mockEntityList(db, bookId)
      .filter(
        (entity) =>
          entity.isPinned ||
          tail.includes(entity.name.toLowerCase()) ||
          entity.aliases.some((alias) => tail.includes(alias.toLowerCase())),
      )
      .map((entity) => {
        const relations = (db.codexRelations[bookId] ?? []).filter(
          (relation) =>
            relation.toChapter === null &&
            (relation.fromId === entity.id || relation.toId === entity.id),
        );
        const events = (db.codexEvents[bookId] ?? [])
          .filter(
            (event) =>
              event.entityId === entity.id &&
              (event.chapterIndex === null || event.chapterIndex <= chapterNumber),
          )
          .slice(-3);
        return {
          entity,
          entries: (db.codexEntries[bookId] ?? []).filter(
            (entry) => entry.entityId === entity.id,
          ),
          relations,
          events,
        };
      });
    return { bundles, block: bundles.map((bundle) => bundle.entity.name).join('\n') };
  },
  generateStream: async (generationId, request, onDelta, onStep) => {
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

    // 统一管线：所有动作都模拟工具过程；码字动作提交续写/改写卡。
    if (request.action === 'setup') {
      mockProposeSetup(db, request.bookId);
    }
    if (onStep) {
      const isWrite = request.action === 'continue' || request.action === 'polish';
      const steps: Pick<AgentStep, 'kind' | 'label'>[] = isWrite
        ? []
        : request.action === 'setup'
          ? [
              { kind: 'tool_call', label: '查询设定集：已有设定' },
              { kind: 'tool_result', label: '暂无重复实体' },
              { kind: 'tool_call', label: '提交提案：新实体·听风楼' },
              { kind: 'tool_result', label: '已入待确认队列' },
            ]
          : [
              { kind: 'tool_call', label: '查询设定集：陈默' },
              { kind: 'tool_result', label: '命中 1 条实体' },
            ];
      for (const step of steps) {
        await sleep(120);
        onStep({ ...step, generationId });
      }
      if (isWrite) {
        await sleep(120);
        const cardKind = request.action === 'polish' ? 'rewrite' : 'continue';
        const label = request.action === 'polish' ? '改写卡' : '续写卡';
        const cardText = mockReply(request);
        // 模拟真实链路的卡片流式：card_delta 分段累计，末尾终卡定型。
        const stepSize = Math.max(4, Math.ceil(cardText.length / 3));
        for (let end = stepSize; end < cardText.length; end += stepSize) {
          await sleep(150);
          onStep({
            generationId,
            kind: 'card_delta',
            label,
            card: { kind: cardKind, text: cardText.slice(0, end) },
          });
        }
        await sleep(150);
        onStep({
          generationId,
          kind: 'card',
          label,
          card: {
            kind: cardKind,
            text: cardText,
            anchor: request.action === 'polish' ? request.selection?.trim() || null : null,
          },
        });
      }
    }

    // 码字的正文只在卡里，气泡里流一句简短回执；其余动作流正文。
    const isWriteAction = request.action === 'continue' || request.action === 'polish';
    const text = isWriteAction ? '已提交到卡片，确认后写入正文。' : mockReply(request);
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
      exhausted: false,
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
