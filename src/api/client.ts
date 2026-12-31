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
  BackgroundTask,
  Book,
  BookInput,
  Chapter,
  ChapterUpdate,
  ChatMessageInput,
  ChatMessageRecord,
  ChatSession,
  CodexAlias,
  CodexAliasInput,
  CodexChapterPlan,
  CodexChapterSummary,
  CodexChapterSummaryInput,
  CodexEntity,
  CodexEntityInput,
  CodexEntry,
  CodexEntryInput,
  CodexEvent,
  CodexEventInput,
  CodexExtractResult,
  CodexFact,
  CodexFactInput,
  CodexInboxGroup,
  CodexKnowledge,
  CodexKnowledgeInput,
  CodexMaintenanceSurface,
  CodexMetrics,
  CodexOptions,
  CodexOptionsInput,
  SearchSettings,
  CodexPreview,
  CodexProposal,
  CodexProposalDecision,
  CodexRelation,
  CodexRelationInput,
  CodexState,
  CodexStateInput,
  CodexStyleProfile,
  CodexStyleProfileInput,
  CodexStyleSample,
  CodexStyleSampleInput,
  CodexThread,
  CodexThreadInput,
  CodexTimeline,
  CodexTimelineInput,
  CodexVolumePlan,
  CodexVolumePlanInput,
  Draft,
  DraftUpdate,
  GenerationRequest,
  GenerationResult,
  Model,
  ModelInput,
  ModelPreferences,
  ModelSlot,
  ProseRun,
  ProseCommandOutcome,
  ProseRunStartInput,
  Provider,
  ProviderInput,
  ProviderWithModels,
  RemoteModel,
  SyncDecisionInput,
  SyncServerScript,
  SyncStatus,
  SyncStatusInfo,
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
  drafts: Record<string, Draft[]>;
  codexEntities: Record<string, CodexEntity[]>;
  codexEntries: Record<string, CodexEntry[]>;
  codexRelations: Record<string, CodexRelation[]>;
  codexEvents: Record<string, CodexEvent[]>;
  codexProposals: Record<string, CodexProposal[]>;
  codexAliases: Record<string, CodexAlias[]>;
  codexFacts: Record<string, CodexFact[]>;
  codexStates: Record<string, CodexState[]>;
  codexThreads: Record<string, CodexThread[]>;
  codexTimeline: Record<string, CodexTimeline[]>;
  codexKnowledge: Record<string, CodexKnowledge[]>;
  codexSummaries: Record<string, CodexChapterSummary[]>;
  codexVolumePlans: Record<string, CodexVolumePlan[]>;
  codexChapterPlans: Record<string, CodexChapterPlan[]>;
  codexStyleProfile: Record<string, CodexStyleProfile>;
  codexStyleSamples: Record<string, CodexStyleSample[]>;
  codexOptions: Record<string, CodexOptions>;
  proseRuns: Record<string, ProseRun[]>;
  modelPreferences: ModelPreferences;
}

const EMPTY_PREFERENCES: ModelPreferences = {
  discuss: null,
  write: null,
  extract: null,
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
        drafts: db.drafts ?? {},
        codexEntities: db.codexEntities ?? {},
        codexEntries: db.codexEntries ?? {},
        codexRelations: db.codexRelations ?? {},
        codexEvents: db.codexEvents ?? {},
        codexProposals: db.codexProposals ?? {},
        codexAliases: db.codexAliases ?? {},
        codexFacts: db.codexFacts ?? {},
        codexStates: db.codexStates ?? {},
        codexThreads: db.codexThreads ?? {},
        codexTimeline: db.codexTimeline ?? {},
        codexKnowledge: db.codexKnowledge ?? {},
        codexSummaries: db.codexSummaries ?? {},
        codexVolumePlans: db.codexVolumePlans ?? {},
        codexChapterPlans: db.codexChapterPlans ?? {},
        codexStyleProfile: db.codexStyleProfile ?? {},
        codexStyleSamples: db.codexStyleSamples ?? {},
        codexOptions: db.codexOptions ?? {},
        proseRuns: db.proseRuns ?? {},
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
    drafts: {},
    codexEntities: {},
    codexEntries: {},
    codexRelations: {},
    codexEvents: {},
    codexProposals: {},
    codexAliases: {},
    codexFacts: {},
    codexStates: {},
    codexThreads: {},
    codexTimeline: {},
    codexKnowledge: {},
    codexSummaries: {},
    codexVolumePlans: {},
    codexChapterPlans: {},
    codexStyleProfile: {},
    codexStyleSamples: {},
    codexOptions: {},
    proseRuns: {},
    modelPreferences: EMPTY_PREFERENCES,
  };
}

function saveMock(db: MockDb) {
  localStorage.setItem(MOCK_KEY, JSON.stringify(db));
}

/** mock 环境里按 runId 回写一条运行。 */
function mockUpsertRun(run: ProseRun) {
  const db = loadMock();
  for (const [bookId, list] of Object.entries(db.proseRuns)) {
    const index = list.findIndex((item) => item.id === run.id);
    if (index >= 0) {
      list[index] = run;
      db.proseRuns[bookId] = list;
      saveMock(db);
      return;
    }
  }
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
  /** 后台任务登记表，新的在前。 */
  listBackgroundTasks: () => call<BackgroundTask[]>('list_background_tasks'),
  listProviders: () => call<ProviderWithModels[]>('list_providers'),
  saveProvider: (input: ProviderInput) =>
    call<Provider>('save_provider', { input }),
  deleteProvider: (id: string) => call<void>('delete_provider', { id }),
  getSearchSettings: () => call<SearchSettings>('get_search_settings'),
  saveSearchApiKey: (apiKey: string | null) =>
    call<SearchSettings>('save_search_api_key', { apiKey }),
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
  listDrafts: (bookId: string) => call<Draft[]>('list_drafts', { bookId }),
  createDraft: (bookId: string) => call<Draft>('create_draft', { bookId }),
  updateDraft: (id: string, input: DraftUpdate) =>
    call<Draft>('update_draft', { id, input }),
  deleteDraft: (id: string) => call<void>('delete_draft', { id }),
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
  /** 定稿抽取：后端读取定稿正文；新增类自动入账，返回入账/丢弃/待确认统计。 */
  extractCodex: (bookId: string, chapterId: string) =>
    call<CodexExtractResult>('extract_codex', { bookId, chapterId }),
  /** 草稿抽取：从书级草稿正文提取设定提案，无来源章节（事实起点记空）。 */
  extractCodexDraft: (bookId: string, draftId: string) =>
    call<CodexExtractResult>('extract_codex_draft', { bookId, draftId }),
  codexInbox: (bookId: string) => call<CodexInboxGroup[]>('codex_inbox', { bookId }),
  undoCodexLedger: (entryId: string) => call<void>('undo_codex_ledger', { entryId }),
  undoCodexChapter: (bookId: string, chapterId: string) =>
    call<number>('undo_codex_chapter', { bookId, chapterId }),
  keepCodexChapter: (bookId: string, chapterId: string) =>
    call<number>('keep_codex_chapter', { bookId, chapterId }),
  suppressCodexProposal: (bookId: string, proposalId: string) =>
    call<void>('suppress_codex_proposal', { bookId, proposalId }),
  codexPreview: (bookId: string, chapterId: string, tailText: string) =>
    call<CodexPreview>('codex_preview', { bookId, chapterId, tailText }),
  codexAliases: (bookId: string) => call<CodexAlias[]>('codex_aliases', { bookId }),
  saveCodexAlias: (bookId: string, input: CodexAliasInput) =>
    call<CodexAlias>('save_codex_alias', { bookId, input }),
  deleteCodexAlias: (id: string) => call<void>('delete_codex_alias', { id }),
  codexFacts: (bookId: string) => call<CodexFact[]>('codex_facts', { bookId }),
  saveCodexFact: (bookId: string, input: CodexFactInput) =>
    call<CodexFact>('save_codex_fact', { bookId, input }),
  deleteCodexFact: (id: string) => call<void>('delete_codex_fact', { id }),
  codexStates: (bookId: string) => call<CodexState[]>('codex_states', { bookId }),
  saveCodexState: (bookId: string, input: CodexStateInput) =>
    call<CodexState>('save_codex_state', { bookId, input }),
  deleteCodexState: (id: string) => call<void>('delete_codex_state', { id }),
  codexThreads: (bookId: string) => call<CodexThread[]>('codex_threads', { bookId }),
  saveCodexThread: (bookId: string, input: CodexThreadInput) =>
    call<CodexThread>('save_codex_thread', { bookId, input }),
  deleteCodexThread: (id: string) => call<void>('delete_codex_thread', { id }),
  codexTimeline: (bookId: string) => call<CodexTimeline[]>('codex_timeline', { bookId }),
  saveCodexTimeline: (bookId: string, input: CodexTimelineInput) =>
    call<CodexTimeline>('save_codex_timeline', { bookId, input }),
  codexKnowledge: (bookId: string) => call<CodexKnowledge[]>('codex_knowledge', { bookId }),
  saveCodexKnowledge: (bookId: string, input: CodexKnowledgeInput) =>
    call<CodexKnowledge>('save_codex_knowledge', { bookId, input }),
  deleteCodexKnowledge: (id: string) => call<void>('delete_codex_knowledge', { id }),
  codexChapterSummary: (chapterId: string) =>
    call<CodexChapterSummary | null>('codex_chapter_summary', { chapterId }),
  codexChapterSummaries: (bookId: string) =>
    call<CodexChapterSummary[]>('codex_chapter_summaries', { bookId }),
  saveCodexChapterSummary: (bookId: string, input: CodexChapterSummaryInput) =>
    call<CodexChapterSummary>('save_codex_chapter_summary', { bookId, input }),
  codexVolumePlans: (bookId: string) =>
    call<CodexVolumePlan[]>('codex_volume_plans', { bookId }),
  saveCodexVolumePlan: (bookId: string, input: CodexVolumePlanInput) =>
    call<CodexVolumePlan>('save_codex_volume_plan', { bookId, input }),
  deleteCodexVolumePlan: (id: string) => call<void>('delete_codex_volume_plan', { id }),
  codexChapterPlan: (chapterId: string) =>
    call<CodexChapterPlan | null>('codex_chapter_plan', { chapterId }),
  codexStyleProfile: (bookId: string) =>
    call<CodexStyleProfile | null>('codex_style_profile', { bookId }),
  saveCodexStyleProfile: (bookId: string, input: CodexStyleProfileInput) =>
    call<CodexStyleProfile>('save_codex_style_profile', { bookId, input }),
  codexStyleSamples: (bookId: string) =>
    call<CodexStyleSample[]>('codex_style_samples', { bookId }),
  saveCodexStyleSample: (bookId: string, input: CodexStyleSampleInput) =>
    call<CodexStyleSample>('save_codex_style_sample', { bookId, input }),
  deleteCodexStyleSample: (id: string) => call<void>('delete_codex_style_sample', { id }),
  codexOptions: (bookId: string) => call<CodexOptions>('codex_options', { bookId }),
  saveCodexOptions: (bookId: string, input: CodexOptionsInput) =>
    call<CodexOptions>('save_codex_options', { bookId, input }),
  codexLegacyStyleEntries: (bookId: string) =>
    call<CodexEntry[]>('codex_legacy_style_entries', { bookId }),
  /** 维护耗时埋点：面板可见期间累计秒数（08 阶段主指标）。 */
  logCodexMaintenance: (
    bookId: string,
    chapterId: string | null,
    surface: CodexMaintenanceSurface,
    seconds: number,
  ) =>
    call<void>('log_codex_maintenance', {
      bookId,
      chapterId: chapterId ?? null,
      surface,
      seconds,
    }),
  codexMetrics: (bookId: string) => call<CodexMetrics>('codex_metrics', { bookId }),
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
  getProseRun: (runId: string) => call<ProseRun>('get_prose_run', { runId }),
  listProseRuns: (chapterId: string) =>
    call<ProseRun[]>('list_prose_runs', { chapterId }),
  cancelProseRun: (runId: string) => call<ProseRun>('cancel_prose_run', { runId }),
  startProseRun: (input: ProseRunStartInput) =>
    call<ProseCommandOutcome>('start_prose_run', {
      bookId: input.bookId,
      chapterId: input.chapterId,
      tier: input.tier,
      sample: input.sample ?? null,
      intent: input.intent ?? null,
      chapterContent: input.chapterContent ?? null,
    }),
  confirmProseCard: (runId: string) =>
    call<ProseCommandOutcome>('confirm_prose_card', { runId }),
  chooseOutline: (runId: string, optionId: string, supplement?: string | null) =>
    call<ProseCommandOutcome>('choose_outline', {
      runId,
      optionId,
      supplement: supplement ?? null,
    }),
  resolveCapped: (runId: string, action: 'accept' | 'revise', feedback?: string | null) =>
    call<ProseCommandOutcome>('resolve_capped', {
      runId,
      action,
      feedback: feedback ?? null,
    }),
  /** 恢复推进（后端命令名 advance_prose_run）。 */
  resumeProseRun: (runId: string) =>
    call<ProseCommandOutcome>('advance_prose_run', { runId }),
  /** 原位重写：日常档对最近一拍提修改意见后新建运行。 */
  reviseLastBeat: (bookId: string, chapterId: string, feedback: string) =>
    call<ProseCommandOutcome>('revise_last_beat', { bookId, chapterId, feedback }),
  /** 回滚：全托档撤掉 toBeat 起的入稿文本，从该拍重新推进。 */
  rollbackProseRun: (runId: string, toBeat: number) =>
    call<ProseCommandOutcome>('rollback_prose_run', { runId, toBeat }),
  // ---------- app_settings 通用键值（UI 偏好承载） ----------
  getSetting: (key: string) => call<string | null>('get_setting', { key }),
  /** value 传 null 删除该键。 */
  setSetting: (key: string, value: string | null) =>
    call<void>('set_setting', { key, value: value ?? null }),
  // ---------- 数据同步 ----------
  syncRun: () => call<SyncStatus>('sync_run'),
  syncResolve: (decisions: SyncDecisionInput[]) =>
    call<SyncStatus>('sync_resolve', { decisions }),
  syncStatus: () => call<SyncStatusInfo>('sync_status'),
  getSyncServerScript: () => call<SyncServerScript>('get_sync_server_script'),
  // ---------- AI 对话记录（原 localStorage 承载） ----------
  listChatSessions: (bookId: string, chapterId: string) =>
    call<ChatSession[]>('list_chat_sessions', { bookId, chapterId }),
  listChatMessages: (sessionId: string) =>
    call<ChatMessageRecord[]>('list_chat_messages', { sessionId }),
  saveChatMessages: (
    bookId: string,
    chapterId: string,
    sessionId: string,
    messages: ChatMessageInput[],
  ) => call<void>('save_chat_messages', { bookId, chapterId, sessionId, messages }),
  archiveChatConversation: (
    bookId: string,
    chapterId: string,
    messages: ChatMessageInput[],
    archivedAt?: string | null,
  ) =>
    call<void>('archive_chat_conversation', {
      bookId,
      chapterId,
      archivedAt: archivedAt ?? null,
      messages,
    }),
};

const mockStreams = new Map<string, { cancelled: boolean }>();
const USAGE_KEY = 'writers-studio.usage.v1';
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** mock 环境的对话会话登记表：sessionId -> 归属（浏览器预览不落 SQLite）。 */
const MOCK_CHAT_SESSIONS_KEY = 'writers-studio.mock.chatSessions';

function mockChatSessions(): Record<string, { bookId: string; chapterId: string }> {
  try {
    const raw = localStorage.getItem(MOCK_CHAT_SESSIONS_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return parsed as Record<string, { bookId: string; chapterId: string }>;
    }
  } catch {
    // 损坏数据直接重置
  }
  return {};
}

function saveMockChatSessions(sessions: Record<string, { bookId: string; chapterId: string }>) {
  localStorage.setItem(MOCK_CHAT_SESSIONS_KEY, JSON.stringify(sessions));
}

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
  return `就「${request.prompt}」，我的建议是：先让冲突落到一个具体物件上，再让人物做一次不可逆的选择。这样下一段既有推进，也留得住悬念。`;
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
      category: (payload.category as CodexEntity['category']) ?? entity.category,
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
    db.codexEntries[bookId] = (db.codexEntries[bookId] ?? []).filter(
      (item) => item.entityId !== entity.id,
    );
    db.codexRelations[bookId] = (db.codexRelations[bookId] ?? []).filter(
      (item) => item.fromId !== entity.id && item.toId !== entity.id,
    );
    db.codexEvents[bookId] = (db.codexEvents[bookId] ?? []).filter(
      (item) => item.entityId !== entity.id,
    );
    db.codexFacts[bookId] = (db.codexFacts[bookId] ?? []).filter(
      (item) => item.entityId !== entity.id,
    );
    db.codexStates[bookId] = (db.codexStates[bookId] ?? []).filter(
      (item) => item.entityId !== entity.id,
    );
    db.codexAliases[bookId] = (db.codexAliases[bookId] ?? []).filter(
      (item) => item.entityId !== entity.id,
    );
    db.codexThreads[bookId] = (db.codexThreads[bookId] ?? []).map((item) => ({
      ...item,
      parties: item.parties.filter((party) => party !== entity.id),
    }));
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
      bio: payload.bio ?? '',
      imageRef: null,
      prototype: '',
      factionId: null,
      lockedFields: '[]',
      lastChapter: null,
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
        fromChapterId: null,
        toChapterId: null,
        isSecret: payload.isSecret ?? false,
        evidence: payload.evidence ?? '',
        locked: false,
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
  if (payload.type === 'fact') {
    const entity = payload.entityName ? mockFindEntity(db, bookId, payload.entityName) : undefined;
    if (payload.entityName && !entity) {
      throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    }
    const text = payload.text.trim();
    if (!text) throw { code: 'validation', message: '事实内容不能为空' };
    db.codexFacts[bookId] = [
      ...(db.codexFacts[bookId] ?? []),
      {
        id: newId(),
        bookId,
        entityId: entity?.id ?? null,
        text,
        facet: payload.facet || 'detail',
        slot: payload.slot ?? null,
        limits: null,
        fromChapterId: null,
        toChapterId: null,
        sourceChapterId: null,
        evidence: payload.evidence ?? '',
        origin: 'ai',
        locked: false,
        isPinned: false,
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    return;
  }
  if (payload.type === 'fact_close') {
    const text = payload.text.trim();
    db.codexFacts[bookId] = (db.codexFacts[bookId] ?? []).map((item) =>
      (!payload.entityName ||
        item.entityId === mockFindEntity(db, bookId, payload.entityName)?.id) &&
      item.text === text
        ? { ...item, toChapterId: null, updatedAt: now() }
        : item,
    );
    return;
  }
  if (payload.type === 'state') {
    const entity = mockFindEntity(db, bookId, payload.entityName);
    if (!entity) throw { code: 'validation', message: `实体「${payload.entityName}」不存在` };
    db.codexStates[bookId] = [
      ...(db.codexStates[bookId] ?? []),
      {
        id: newId(),
        bookId,
        entityId: entity.id,
        key: payload.key,
        value: payload.value ?? '',
        fromChapterId: null,
        toChapterId: null,
        evidence: payload.evidence ?? '',
        origin: 'ai',
        locked: false,
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    return;
  }
  if (payload.type === 'thread') {
    const parties = (payload.parties ?? [])
      .map((name) => mockFindEntity(db, bookId, name)?.id)
      .filter((id): id is string => Boolean(id));
    db.codexThreads[bookId] = [
      ...(db.codexThreads[bookId] ?? []),
      {
        id: newId(),
        bookId,
        kind: payload.kind || 'hook',
        title: payload.title.trim(),
        summary: payload.summary ?? '',
        parties,
        plantedChapterId: null,
        dueChapterId: null,
        status: 'open',
        lastBeatChapterId: null,
        deliveredChapterId: null,
        beats: [],
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    return;
  }
  if (payload.type === 'thread_beat') {
    const list = db.codexThreads[bookId] ?? [];
    const thread = list.find((item) => item.title === payload.title.trim());
    if (!thread) throw { code: 'validation', message: `剧情线「${payload.title}」不存在` };
    db.codexThreads[bookId] = list.map((item) =>
      item.id === thread.id
        ? {
            ...item,
            status: item.status === 'open' ? 'advancing' : item.status,
            beats: [...item.beats, { chapterId: null, note: payload.note }],
            updatedAt: now(),
          }
        : item,
    );
    return;
  }
  if (payload.type === 'summary') {
    const list = db.codexSummaries[bookId] ?? [];
    const record: CodexChapterSummary = {
      chapterId: String(payload.chapter),
      bookId,
      summary: payload.summary ?? '',
      endingMood: payload.endingMood ?? '',
      threadsTouched: (payload.threadsTouched ?? []).map(
        (title) =>
          (db.codexThreads[bookId] ?? []).find((item) => item.title === title)?.id ?? title,
      ),
      updatedAt: now(),
    };
    db.codexSummaries[bookId] = [
      ...list.filter((item) => item.chapterId !== record.chapterId),
      record,
    ];
    return;
  }
  // event
  const eventPayload = payload as Extract<CodexProposal['payload'], { type: 'event' }>;
  const entity = mockFindEntity(db, bookId, eventPayload.entityName);
  if (!entity) throw { code: 'validation', message: `实体「${eventPayload.entityName}」不存在` };
  db.codexEvents[bookId] = [
    ...(db.codexEvents[bookId] ?? []),
    {
      id: newId(),
      bookId,
      entityId: entity.id,
      entityName: entity.name,
      kind: eventPayload.kind,
      title: eventPayload.title,
      detail: eventPayload.detail ?? '',
      chapterIndex: eventPayload.chapterIndex,
      storyTime: eventPayload.storyTime ?? '',
      importance: 0,
      createdAt: now(),
      updatedAt: now(),
    },
  ];
  if (eventPayload.kind === 'death' || eventPayload.kind === 'fall') {
    db.codexEntities[bookId] = mockEntityList(db, bookId).map((item) =>
      item.id === entity.id
        ? {
            ...item,
            status: eventPayload.kind === 'death' ? 'dead' : 'destroyed',
            updatedAt: now(),
          }
        : item,
    );
  }
}

const mockApi: typeof tauriApi = {
  appInfo: async () => ({
    dataDir: '浏览器预览（localStorage mock）',
    dbPath: 'localStorage://writers-studio.mock.v1',
    platform: 'browser',
  }),
  // 浏览器预览没有后端，登记表恒为空。
  listBackgroundTasks: async () => [],
  listProviders: async () => loadMock().providers,
  getSearchSettings: async () => ({ hasApiKey: false }),
  saveSearchApiKey: async (apiKey) => ({ hasApiKey: Boolean(apiKey) }),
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
    delete db.drafts[id];
    delete db.codexEntities[id];
    delete db.codexEntries[id];
    delete db.codexRelations[id];
    delete db.codexEvents[id];
    delete db.codexProposals[id];
    saveMock(db);
  },
  listChapters: async (bookId) => loadMock().chapters[bookId] ?? [],
  listDrafts: async (bookId) => loadMock().drafts[bookId] ?? [],
  createDraft: async (bookId) => {
    const db = loadMock();
    if (!db.books.some((book) => book.id === bookId)) {
      throw { code: 'not_found', message: '书籍不存在' };
    }
    const draft: Draft = {
      id: newId(),
      bookId,
      title: '',
      content: '',
      createdAt: now(),
      updatedAt: now(),
    };
    db.drafts[bookId] = [draft, ...(db.drafts[bookId] ?? [])];
    saveMock(db);
    return draft;
  },
  updateDraft: async (id, input) => {
    const db = loadMock();
    let found: Draft | null = null;
    for (const bookId of Object.keys(db.drafts)) {
      const list = db.drafts[bookId];
      const index = list.findIndex((draft) => draft.id === id);
      if (index < 0) continue;
      const updated: Draft = {
        ...list[index],
        title: input.title ?? list[index].title,
        content: input.content ?? list[index].content,
        updatedAt: now(),
      };
      list[index] = updated;
      found = updated;
      break;
    }
    if (!found) throw { code: 'not_found', message: '草稿不存在' };
    // 列表按 updatedAt 倒序，与 Rust 侧 ORDER BY 保持一致。
    for (const bookId of Object.keys(db.drafts)) {
      db.drafts[bookId].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    }
    saveMock(db);
    return found;
  },
  deleteDraft: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.drafts)) {
      db.drafts[bookId] = db.drafts[bookId].filter((draft) => draft.id !== id);
    }
    saveMock(db);
  },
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
      bio: input.bio ?? '',
      imageRef: input.imageRef ?? null,
      prototype: input.prototype ?? '',
      factionId: input.factionId ?? null,
      lockedFields: JSON.stringify(input.lockedFields ?? []),
      lastChapter: input.lastChapter ?? null,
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
      fromChapterId: input.fromChapterId ?? null,
      toChapterId: input.toChapterId ?? null,
      isSecret: input.isSecret ?? false,
      evidence: input.evidence ?? '',
      locked: false,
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
  extractCodex: async (bookId, chapterId) => {
    const db = loadMock();
    const chapter = Object.values(db.chapters)
      .flat()
      .find((item) => item.id === chapterId);
    if (!chapter?.content?.trim()) {
      throw { code: 'validation', message: '本章还没有正文，无法提取设定' };
    }
    // 预览环境没有真实模型：模拟「新实体进待确认、摘要自动入账」的行为。
    const pending: CodexProposal[] = [
      {
        id: newId(),
        bookId,
        payload: {
          type: 'entity',
          category: 'character',
          name: '雪夜来客',
          aliases: [],
          summary: '本章门口出现的新人物，身份未明',
        },
        evidence: '走廊尽头传来脚步声',
        duplicateOf: null,
        status: 'pending',
        source: 'extract',
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    db.codexProposals[bookId] = [...(db.codexProposals[bookId] ?? []), ...pending];
    saveMock(db);
    return { pending, posted: 1, dropped: 0 } satisfies CodexExtractResult;
  },
  extractCodexDraft: async (bookId, draftId) => {
    const db = loadMock();
    const draft = (db.drafts[bookId] ?? []).find((item) => item.id === draftId);
    if (!draft?.content?.trim()) {
      throw { code: 'validation', message: '这份草稿还没有内容，无法提取设定' };
    }
    // 预览环境没有真实模型：模拟「草稿提取全部进待确认队列」的行为。
    const pending: CodexProposal[] = [
      {
        id: newId(),
        bookId,
        payload: {
          type: 'entity',
          category: 'character',
          name: '苏浅',
          aliases: ['浅姐'],
          summary: '草稿里反复出现的女性角色，身手利落',
        },
        evidence: draft.content.slice(0, 20),
        duplicateOf: null,
        status: 'pending',
        source: 'extract',
        createdAt: now(),
        updatedAt: now(),
      },
      {
        id: newId(),
        bookId,
        payload: {
          type: 'entity',
          category: 'faction',
          name: '听风楼',
          aliases: [],
          summary: '草稿提到的情报组织',
        },
        evidence: draft.content.slice(0, 20),
        duplicateOf: null,
        status: 'pending',
        source: 'extract',
        createdAt: now(),
        updatedAt: now(),
      },
    ];
    db.codexProposals[bookId] = [...(db.codexProposals[bookId] ?? []), ...pending];
    saveMock(db);
    return { pending, posted: 0, dropped: 0 } satisfies CodexExtractResult;
  },
  codexInbox: async (bookId) => {
    void bookId;
    return [];
  },
  undoCodexLedger: async () => {},
  undoCodexChapter: async () => 0,
  keepCodexChapter: async () => 0,
  suppressCodexProposal: async () => {},
  codexChapterSummaries: async (bookId) =>
    Object.values(loadMock().codexSummaries[bookId] ?? {}).flat(),
  codexPreview: async (bookId, chapterId, tailText) => {
    // 预览环境没有装配管线：返回空 Brief，界面显示空态。
    void bookId;
    void chapterId;
    void tailText;
    return {
      brief: {
        cornerstone: [],
        facts: [],
        threads: [],
        knowledge: { known: [], unknown: [] },
        recap: { previousSummary: null, previousMood: null, volumeGoal: null, volumeTone: null },
        plan: null,
        fresh: [],
      },
      style: '',
      tokens: { system: 0, style: 0, cornerstone: 0, facts: 0, threads: 0, recapPlan: 0, tail: 0 },
      dropped: [],
    };
  },
  // ---------- mock 账本 ----------
  codexAliases: async (bookId) => loadMock().codexAliases[bookId] ?? [],
  saveCodexAlias: async (bookId, input) => {
    const db = loadMock();
    const alias = input.alias.trim();
    if (!alias) throw { code: 'validation', message: '别名不能为空' };
    if (!mockEntityList(db, bookId).some((entity) => entity.id === input.entityId)) {
      throw { code: 'validation', message: '实体不存在' };
    }
    const list = db.codexAliases[bookId] ?? [];
    if (list.some((item) => item.alias === alias && item.id !== input.id)) {
      throw { code: 'validation', message: `别名「${alias}」已存在于这本书` };
    }
    const record: CodexAlias = {
      id: input.id ?? newId(),
      bookId,
      entityId: input.entityId,
      alias,
      createdAt: now(),
    };
    db.codexAliases[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexAlias: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexAliases)) {
      db.codexAliases[bookId] = db.codexAliases[bookId].filter((item) => item.id !== id);
    }
    saveMock(db);
  },
  codexFacts: async (bookId) => loadMock().codexFacts[bookId] ?? [],
  saveCodexFact: async (bookId, input) => {
    const db = loadMock();
    const text = input.text.trim();
    if (!text) throw { code: 'validation', message: '事实内容不能为空' };
    const max = (input.facet ?? 'detail') === 'rule' ? 150 : 80;
    if ([...text].length > max) {
      throw { code: 'validation', message: `事实内容不能超过 ${max} 字` };
    }
    const list = db.codexFacts[bookId] ?? [];
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexFact = existing
      ? {
          ...existing,
          entityId: input.entityId ?? null,
          text,
          facet: input.facet ?? existing.facet,
          slot: input.slot ?? null,
          fromChapterId: input.fromChapterId ?? existing.fromChapterId,
          toChapterId: input.toChapterId ?? existing.toChapterId,
          evidence: input.evidence ?? existing.evidence,
          locked: input.locked ?? existing.locked,
          isPinned: input.isPinned ?? existing.isPinned,
          updatedAt: now(),
        }
      : {
          id: newId(),
          bookId,
          entityId: input.entityId ?? null,
          text,
          facet: input.facet ?? 'detail',
          slot: input.slot ?? null,
          limits: input.limits ?? null,
          fromChapterId: input.fromChapterId ?? null,
          toChapterId: input.toChapterId ?? null,
          sourceChapterId: null,
          evidence: input.evidence ?? '',
          origin: 'manual',
          locked: input.locked ?? false,
          isPinned: input.isPinned ?? false,
          createdAt: now(),
          updatedAt: now(),
        };
    db.codexFacts[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexFact: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexFacts)) {
      db.codexFacts[bookId] = db.codexFacts[bookId].filter((item) => item.id !== id);
    }
    saveMock(db);
  },
  codexStates: async (bookId) => loadMock().codexStates[bookId] ?? [],
  saveCodexState: async (bookId, input) => {
    const db = loadMock();
    const list = db.codexStates[bookId] ?? [];
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexState = existing
      ? {
          ...existing,
          entityId: input.entityId,
          key: input.key,
          value: input.value ?? '',
          fromChapterId: input.fromChapterId ?? existing.fromChapterId,
          toChapterId: input.toChapterId ?? existing.toChapterId,
          evidence: input.evidence ?? existing.evidence,
          locked: input.locked ?? existing.locked,
          updatedAt: now(),
        }
      : {
          id: newId(),
          bookId,
          entityId: input.entityId,
          key: input.key,
          value: input.value ?? '',
          fromChapterId: input.fromChapterId ?? null,
          toChapterId: input.toChapterId ?? null,
          evidence: input.evidence ?? '',
          origin: 'manual',
          locked: input.locked ?? false,
          createdAt: now(),
          updatedAt: now(),
        };
    db.codexStates[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexState: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexStates)) {
      db.codexStates[bookId] = db.codexStates[bookId].filter((item) => item.id !== id);
    }
    saveMock(db);
  },
  codexThreads: async (bookId) => loadMock().codexThreads[bookId] ?? [],
  saveCodexThread: async (bookId, input) => {
    const db = loadMock();
    const title = input.title.trim();
    if (!title) throw { code: 'validation', message: '剧情线标题不能为空' };
    const list = db.codexThreads[bookId] ?? [];
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexThread = existing
      ? {
          ...existing,
          kind: input.kind ?? existing.kind,
          title,
          summary: input.summary ?? existing.summary,
          parties: input.parties ?? existing.parties,
          plantedChapterId: input.plantedChapterId ?? existing.plantedChapterId,
          dueChapterId: input.dueChapterId ?? existing.dueChapterId,
          status: input.status ?? existing.status,
          lastBeatChapterId: input.lastBeatChapterId ?? existing.lastBeatChapterId,
          deliveredChapterId: input.deliveredChapterId ?? existing.deliveredChapterId,
          beats: input.beats ?? existing.beats,
          updatedAt: now(),
        }
      : {
          id: newId(),
          bookId,
          kind: input.kind ?? 'hook',
          title,
          summary: input.summary ?? '',
          parties: input.parties ?? [],
          plantedChapterId: input.plantedChapterId ?? null,
          dueChapterId: input.dueChapterId ?? null,
          status: input.status ?? 'open',
          lastBeatChapterId: input.lastBeatChapterId ?? null,
          deliveredChapterId: input.deliveredChapterId ?? null,
          beats: input.beats ?? [],
          createdAt: now(),
          updatedAt: now(),
        };
    db.codexThreads[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexThread: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexThreads)) {
      db.codexThreads[bookId] = db.codexThreads[bookId].filter((item) => item.id !== id);
    }
    saveMock(db);
  },
  codexTimeline: async (bookId) => loadMock().codexTimeline[bookId] ?? [],
  saveCodexTimeline: async (bookId, input) => {
    const db = loadMock();
    const list = db.codexTimeline[bookId] ?? [];
    const existing = list.find((item) => item.chapterId === input.chapterId);
    const record: CodexTimeline = {
      chapterId: input.chapterId ?? null,
      bookId,
      chapterNo: input.chapterId
        ? (existing?.chapterNo ?? 1)
        : (input.chapterNo ?? 1),
      storyTime: input.storyTime ?? existing?.storyTime ?? '',
      events: input.events ?? existing?.events ?? '[]',
      outcome: input.outcome ?? existing?.outcome ?? '',
      updatedAt: now(),
    };
    db.codexTimeline[bookId] = [
      ...list.filter((item) => item.chapterId !== input.chapterId),
      record,
    ];
    saveMock(db);
    return record;
  },
  codexKnowledge: async (bookId) => {
    const db = loadMock();
    if (!(db.codexOptions[bookId]?.knowledgeEnabled ?? false)) return [];
    return db.codexKnowledge[bookId] ?? [];
  },
  saveCodexKnowledge: async (bookId, input) => {
    const db = loadMock();
    const list = db.codexKnowledge[bookId] ?? [];
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexKnowledge = existing
      ? {
          ...existing,
          knowerId: input.knowerId,
          targetType: input.targetType,
          targetId: input.targetId,
          learnedChapterId: input.learnedChapterId ?? existing.learnedChapterId,
          how: input.how ?? existing.how,
          updatedAt: now(),
        }
      : {
          id: newId(),
          bookId,
          knowerId: input.knowerId,
          targetType: input.targetType,
          targetId: input.targetId,
          learnedChapterId: input.learnedChapterId ?? null,
          how: input.how ?? 'seen',
          createdAt: now(),
          updatedAt: now(),
        };
    db.codexKnowledge[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexKnowledge: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexKnowledge)) {
      db.codexKnowledge[bookId] = db.codexKnowledge[bookId].filter((item) => item.id !== id);
    }
    saveMock(db);
  },
  codexChapterSummary: async (chapterId) => {
    const db = loadMock();
    for (const list of Object.values(db.codexSummaries)) {
      const hit = list.find((item) => item.chapterId === chapterId);
      if (hit) return hit;
    }
    return null;
  },
  saveCodexChapterSummary: async (bookId, input) => {
    const db = loadMock();
    if ([...input.summary.trim()].length > 300) {
      throw { code: 'validation', message: '章摘要不能超过 300 字' };
    }
    const list = db.codexSummaries[bookId] ?? [];
    const existing = list.find((item) => item.chapterId === input.chapterId);
    const record: CodexChapterSummary = {
      chapterId: input.chapterId,
      bookId,
      summary: input.summary,
      endingMood: input.endingMood ?? existing?.endingMood ?? '',
      threadsTouched: input.threadsTouched ?? existing?.threadsTouched ?? [],
      updatedAt: now(),
    };
    db.codexSummaries[bookId] = [
      ...list.filter((item) => item.chapterId !== input.chapterId),
      record,
    ];
    saveMock(db);
    return record;
  },
  codexVolumePlans: async (bookId) => loadMock().codexVolumePlans[bookId] ?? [],
  saveCodexVolumePlan: async (bookId, input) => {
    const db = loadMock();
    const title = input.title.trim();
    if (!title) throw { code: 'validation', message: '卷计划标题不能为空' };
    const list = db.codexVolumePlans[bookId] ?? [];
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexVolumePlan = existing
      ? {
          ...existing,
          title,
          fromChapterId: input.fromChapterId ?? existing.fromChapterId,
          toChapterId: input.toChapterId ?? existing.toChapterId,
          goal: input.goal ?? existing.goal,
          plannedEnding: input.plannedEnding ?? existing.plannedEnding,
          tone: input.tone ?? existing.tone,
          updatedAt: now(),
        }
      : {
          id: newId(),
          bookId,
          title,
          fromChapterId: input.fromChapterId ?? null,
          toChapterId: input.toChapterId ?? null,
          goal: input.goal ?? '',
          plannedEnding: input.plannedEnding ?? '',
          tone: input.tone ?? '',
          createdAt: now(),
          updatedAt: now(),
        };
    db.codexVolumePlans[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexVolumePlan: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexVolumePlans)) {
      db.codexVolumePlans[bookId] = db.codexVolumePlans[bookId].filter(
        (item) => item.id !== id,
      );
    }
    saveMock(db);
  },
  codexChapterPlan: async (chapterId) => {
    const db = loadMock();
    for (const list of Object.values(db.codexChapterPlans)) {
      const hit = list.find((item) => item.chapterId === chapterId);
      if (hit) return hit;
    }
    return null;
  },
  codexStyleProfile: async (bookId) => loadMock().codexStyleProfile[bookId] ?? null,
  saveCodexStyleProfile: async (bookId, input) => {
    const db = loadMock();
    const existing = db.codexStyleProfile[bookId];
    const record: CodexStyleProfile = {
      bookId,
      bannedWords: input.bannedWords ?? existing?.bannedWords ?? [],
      mustKeep: input.mustKeep ?? existing?.mustKeep ?? [],
      characterVoice: input.characterVoice ?? existing?.characterVoice ?? [],
      updatedAt: now(),
    };
    db.codexStyleProfile[bookId] = record;
    saveMock(db);
    return record;
  },
  codexStyleSamples: async (bookId) => loadMock().codexStyleSamples[bookId] ?? [],
  saveCodexStyleSample: async (bookId, input) => {
    const db = loadMock();
    const text = input.text.trim();
    if (!text) throw { code: 'validation', message: '样章文本不能为空' };
    if ([...text].length > 800) {
      throw { code: 'validation', message: '样章文本不能超过 800 字' };
    }
    const list = db.codexStyleSamples[bookId] ?? [];
    const active = input.active ?? false;
    if (active && list.some((item) => item.active && item.id !== input.id)) {
      throw { code: 'validation', message: '每本书只能启用一段样章，请先停用当前启用段' };
    }
    const existing = input.id ? list.find((item) => item.id === input.id) : undefined;
    const record: CodexStyleSample = existing
      ? {
          ...existing,
          text,
          sourceChapterId: input.sourceChapterId ?? existing.sourceChapterId,
          active,
        }
      : {
          id: newId(),
          bookId,
          text,
          sourceChapterId: input.sourceChapterId ?? null,
          active,
          createdAt: now(),
        };
    db.codexStyleSamples[bookId] = [
      ...list.filter((item) => item.id !== record.id),
      record,
    ];
    saveMock(db);
    return record;
  },
  deleteCodexStyleSample: async (id) => {
    const db = loadMock();
    for (const bookId of Object.keys(db.codexStyleSamples)) {
      db.codexStyleSamples[bookId] = db.codexStyleSamples[bookId].filter(
        (item) => item.id !== id,
      );
    }
    saveMock(db);
  },
  codexOptions: async (bookId) =>
    loadMock().codexOptions[bookId] ?? { knowledgeEnabled: false },
  saveCodexOptions: async (bookId, input) => {
    const db = loadMock();
    const record: CodexOptions = { knowledgeEnabled: input.knowledgeEnabled };
    db.codexOptions[bookId] = record;
    saveMock(db);
    return record;
  },
  codexLegacyStyleEntries: async (bookId) =>
    (loadMock().codexEntries[bookId] ?? []).filter((entry) => entry.kind === 'style'),
  // 预览页无 Tauri 后端：埋点静默丢弃，指标返回空值。
  logCodexMaintenance: async () => {},
  codexMetrics: async (bookId) => ({
    postedTotal: 0,
    undoneTotal: 0,
    pendingExtract: 0,
    autoPostRate: 0,
    undoRate: 0,
    inboxBacklog: (loadMock().codexProposals[bookId] ?? []).filter((p) => p.status === 'pending')
      .length,
    maintenance: [],
  }),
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

    // 讨论模式：模拟一次设定集查询，正文改写走改写卡（预览不模拟卡片流）。
    if (onStep) {
      const steps: Pick<AgentStep, 'kind' | 'label'>[] = [
        { kind: 'tool_call', label: '查询设定集：陈默' },
        { kind: 'tool_result', label: '命中 1 条实体' },
      ];
      for (const step of steps) {
        await sleep(120);
        onStep({ ...step, generationId });
      }
    }

    // 气泡里流式输出讨论回答。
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
      action: 'chat',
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
  // 正文流水线（ADR 0007）：预览页只提供只读存储，无启动入口（03 接入）。
  getProseRun: async (runId) => {
    const db = loadMock();
    for (const list of Object.values(db.proseRuns)) {
      const hit = list.find((item) => item.id === runId);
      if (hit) return hit;
    }
    throw { code: 'not_found', message: `未找到流水线运行 ${runId}` };
  },
  listProseRuns: async (chapterId) => {
    const db = loadMock();
    const runs: ProseRun[] = [];
    for (const list of Object.values(db.proseRuns)) {
      runs.push(...list.filter((item) => item.chapterId === chapterId));
    }
    return runs;
  },
  cancelProseRun: async (runId) => {
    const db = loadMock();
    for (const [bookId, list] of Object.entries(db.proseRuns)) {
      const hit = list.find((item) => item.id === runId);
      if (!hit) continue;
      if (hit.state !== 'finished' && hit.state !== 'blocked') {
        hit.state = 'blocked';
        hit.log = [
          ...hit.log,
          {
            seq: hit.log.length + 1,
            kind: 'blocked',
            beat: hit.beatIndex,
            payload: { reason: '用户取消' },
          },
        ];
        db.proseRuns[bookId] = list;
        saveMock(db);
      }
      return hit;
    }
    throw { code: 'not_found', message: `未找到流水线运行 ${runId}` };
  },
  // 状态变更命令：预览环境只做状态机的最小模拟（无模型调用）。
  startProseRun: async (input) => {
    const db = loadMock();
    const runs = db.proseRuns[input.bookId] ?? [];
    if (runs.some((item) => item.state !== 'finished' && item.state !== 'blocked')) {
      throw { code: 'validation', message: '本章已有进行中的写作' };
    }
    const run: ProseRun = {
      id: newId(),
      bookId: input.bookId,
      chapterId: input.chapterId,
      tier: input.tier,
      state: 'choosing',
      beatIndex: 0,
      beatCount: 1,
      sampleText: input.tier === 'daily' ? (input.sample ?? null) : null,
      log: [],
    };
    db.proseRuns[input.bookId] = [...runs, run];
    saveMock(db);
    return { run };
  },
  confirmProseCard: async (runId) => {
    const run = await mockApi.getProseRun(runId);
    run.state = 'choosing';
    run.log = [
      ...run.log,
      { seq: run.log.length + 1, kind: 'choice', beat: 0, payload: { confirmedCard: true } },
    ];
    mockUpsertRun(run);
    return { run };
  },
  chooseOutline: async (runId, optionId) => {
    const run = await mockApi.getProseRun(runId);
    run.state = 'drafting';
    run.log = [
      ...run.log,
      {
        seq: run.log.length + 1,
        kind: 'choice',
        beat: run.beatIndex,
        payload: { optionId, summary: '', offPlan: false, by: 'user' },
      },
    ];
    mockUpsertRun(run);
    return { run };
  },
  resolveCapped: async (runId, action) => {
    const run = await mockApi.getProseRun(runId);
    if (action === 'accept') {
      run.state = 'finished';
    } else {
      run.state = 'revising';
    }
    mockUpsertRun(run);
    return { run };
  },
  resumeProseRun: async (runId) => {
    const run = await mockApi.getProseRun(runId);
    run.state = 'drafting';
    mockUpsertRun(run);
    return { run };
  },
  reviseLastBeat: async (bookId, chapterId, feedback) => {
    const db = loadMock();
    const runs = db.proseRuns[bookId] ?? [];
    const original = [...runs].reverse().find((item) => item.tier === 'daily');
    const landed = original?.log.filter((entry) => entry.kind === 'landed').at(-1);
    if (!original || !landed) {
      throw { code: 'validation', message: '没有可以重写的段落' };
    }
    const run: ProseRun = {
      id: newId(),
      bookId,
      chapterId,
      tier: 'daily',
      state: 'drafting',
      beatIndex: original.beatIndex,
      beatCount: original.beatCount,
      sampleText: null,
      log: [
        {
          seq: 1,
          kind: 'choice',
          beat: original.beatIndex,
          payload: { reviseOfRunId: original.id, feedback },
        },
      ],
    };
    db.proseRuns[bookId] = [...runs, run];
    saveMock(db);
    return { run };
  },
  rollbackProseRun: async (runId, toBeat) => {
    const run = await mockApi.getProseRun(runId);
    run.beatIndex = toBeat;
    run.state = 'choosing';
    run.log = [
      ...run.log.filter((entry) => entry.beat < toBeat),
      {
        seq: run.log.filter((entry) => entry.beat < toBeat).length + 1,
        kind: 'rollback',
        beat: toBeat,
        payload: { toBeat },
      },
    ];
    mockUpsertRun(run);
    return { run };
  },
  // ---------- app_settings 通用键值：浏览器预览直接落到同名 localStorage 键 ----------
  getSetting: async (key) => localStorage.getItem(key),
  setSetting: async (key, value) => {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  },
  // ---------- 数据同步：浏览器预览无真实同步，返回空态 ----------
  syncRun: async () => ({ state: 'synced', conflicts: [], lastSyncedAt: now() }),
  syncResolve: async () => ({ state: 'synced', conflicts: [], lastSyncedAt: now() }),
  syncStatus: async () => ({
    remoteUrlConfigured: false,
    lastSyncedAt: null,
    pendingConflicts: [],
  }),
  getSyncServerScript: async () => ({
    script: '# 浏览器预览环境不提供同步脚本，请在桌面端查看。',
    command: '',
  }),
  // ---------- AI 对话记录：mock 仍存 localStorage，不参与迁移 ----------
  listChatSessions: async (bookId, chapterId) => {
    const sessions = mockChatSessions();
    const hit = Object.entries(sessions).find(
      ([, session]) => session.bookId === bookId && session.chapterId === chapterId,
    );
    if (hit) {
      return [{ id: hit[0], bookId, chapterId, archivedAt: null, createdAt: now(), updatedAt: now() }];
    }
    // 兼容旧 mock 数据：历史上直接存在 chat:{book}:{chapter} 键下。
    const legacyKey = `chat:${bookId}:${chapterId}`;
    if (localStorage.getItem(legacyKey) !== null) {
      return [{ id: legacyKey, bookId, chapterId, archivedAt: null, createdAt: now(), updatedAt: now() }];
    }
    return [];
  },
  listChatMessages: async (sessionId) => {
    const raw = localStorage.getItem(sessionId);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    if (!Array.isArray(parsed)) return [];
    return parsed.map((item) => {
      const { id, role, content, ...payload } = item as Record<string, unknown>;
      return {
        id: String(id),
        sessionId,
        role: String(role),
        content: String(content ?? ''),
        payload,
        createdAt: now(),
        updatedAt: now(),
      };
    });
  },
  saveChatMessages: async (bookId, chapterId, sessionId, messages) => {
    const sessions = mockChatSessions();
    sessions[sessionId] = { bookId, chapterId };
    saveMockChatSessions(sessions);
    localStorage.setItem(
      sessionId,
      JSON.stringify(
        messages.map((item) => ({
          ...(item.payload ?? {}),
          id: item.id,
          role: item.role,
          content: item.content,
        })),
      ),
    );
  },
  archiveChatConversation: async (bookId, chapterId, messages) => {
    const key = `chat-archive:${bookId}:${chapterId}`;
    const raw = localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    const list: unknown[] = Array.isArray(parsed) ? parsed : [];
    list.unshift({
      id: newId(),
      archivedAt: Date.now(),
      messages: messages.map((item) => ({
        ...(item.payload ?? {}),
        id: item.id,
        role: item.role,
        content: item.content,
      })),
    });
    localStorage.setItem(key, JSON.stringify(list.slice(0, 20)));
  },
};

export const api = isTauri ? tauriApi : mockApi;

/**
 * 前端关键状态上报：写进后端同一份日志文件（app_data_dir/logs/agent.log.*），
 * 用于对照「后端已完成但前端未复位」类卡死问题。浏览器预览模式只打 console。
 */
export const frontendLog = (level: 'info' | 'warn' | 'error', message: string): void => {
  if (!isTauri) {
    console[level](`[frontend] ${message}`);
    return;
  }
  void call<void>('frontend_log', { level, message }).catch(() => {
    console.warn(`[frontend] 日志上报失败：${message}`);
  });
};

/** 把 Rust 的 { code, message } 或任意异常转成可展示文案。 */
export function errorMessage(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object' && 'message' in error) {
    return String((error as { message: unknown }).message);
  }
  return '操作失败，请查看控制台日志';
}
