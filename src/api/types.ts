/** 与 Rust 侧 DTO 一一对应（serde camelCase）。 */

export interface Provider {
  id: string;
  name: string;
  kind: string;
  baseUrl: string;
  hasApiKey: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface ProviderInput {
  id?: string | null;
  name: string;
  kind: string;
  baseUrl: string;
  apiKey?: string | null;
}

export interface SearchSettings {
  hasApiKey: boolean;
}

export interface Model {
  id: string;
  providerId: string;
  name: string;
  displayName: string;
  contextWindow: number;
  temperature: number;
  isDefault: boolean;
}

export interface ModelInput {
  id?: string | null;
  providerId: string;
  name: string;
  displayName: string;
  contextWindow: number;
  temperature: number;
  isDefault: boolean;
}

export interface ProviderWithModels {
  provider: Provider;
  models: Model[];
}

/** 管线模型槽位：讨论（聊天与流水线梗概/审核）、码字（出文与修订）、提取。 */
export type ModelSlot = 'discuss' | 'write' | 'extract';

export interface ModelPreferences {
  discuss: string | null;
  write: string | null;
  extract: string | null;
}

export interface Book {
  id: string;
  title: string;
  subtitle: string | null;
  synopsis: string | null;
  status: string;
  chapterCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface BookInput {
  title: string;
  subtitle?: string | null;
  synopsis?: string | null;
}

export interface Chapter {
  id: string;
  bookId: string;
  title: string;
  orderIndex: number;
  content: string;
  wordCount: number;
  status: string;
  createdAt: string;
  updatedAt: string;
}

export interface ChapterUpdate {
  title?: string | null;
  content?: string | null;
  status?: string | null;
}

/** 书级讨论草稿：多份挂书、不挂章；标题独立成列，空标题显示「未命名草稿」。 */
export interface Draft {
  id: string;
  bookId: string;
  title: string;
  content: string;
  createdAt: string;
  updatedAt: string;
}

export interface DraftUpdate {
  title?: string | null;
  content?: string | null;
}

export interface RemoteModel {
  id: string;
  ownedBy: string | null;
}

export interface AppInfo {
  dataDir: string;
  dbPath: string;
  platform: string;
}

/** 后台任务状态：queued/running 未结束，succeeded/failed 已结束。 */
export type TaskStatus = 'queued' | 'running' | 'succeeded' | 'failed';

/** 后台任务登记表里的一条（后端 BackgroundTaskDto）。 */
export interface BackgroundTask {
  id: string;
  /** 任务种类：extract_chapter / extract_draft。 */
  kind: string;
  /** 给作者看的任务名，如「提取设定：第 3 章 雪夜来客」。 */
  label: string;
  status: TaskStatus;
  /** 进度百分比 0-100；无法度量进度的任务为 null（按不确定进度展示）。 */
  progress: number | null;
  /** 当前阶段或结果的说明文字。 */
  message: string | null;
  /** 失败原因，仅 failed 状态携带。 */
  error: string | null;
  createdAt: string;
  finishedAt: string | null;
}

export interface ChatTurn {
  role: 'user' | 'assistant';
  content: string;
}

/** AI 对话会话：每本书每章一份现用会话（archivedAt 为 null），新会话时旧会话整体归档。 */
export interface ChatSession {
  id: string;
  bookId: string;
  chapterId: string;
  archivedAt: string | null;
  createdAt: string;
  updatedAt: string;
}

/** 落库的对话消息：cards/steps/draftQuotes 等扩展字段整体进 payload，不拆字段。 */
export interface ChatMessageRecord {
  id: string;
  sessionId: string;
  role: string;
  content: string;
  payload: Record<string, unknown> | null;
  createdAt: string;
  updatedAt: string;
}

/** 对话消息保存入参：payload 携带除 id/role/content 外的全部消息字段。 */
export interface ChatMessageInput {
  id: string;
  role: string;
  content: string;
  payload?: Record<string, unknown> | null;
}

/** 分段清单项：偷懒模式 plan_segments 的每段目标（index 从 1 连续编号）。 */
export interface SegmentPlanItem {
  index: number;
  goal: string;
  isClosing?: boolean;
}

/** segment 合并卡里的单段状态。 */
export interface SegmentSegmentState {
  index: number;
  text: string;
  status: 'generating' | 'ready' | 'inserted' | 'discarded';
  isTruncated?: boolean;
}

/** 偷懒模式分段会话状态：前端每轮请求带入，后端无状态。 */
export interface SegmentSessionState {
  /** 会话 ID：多轮共用，也是合并卡的 cardId。 */
  sessionId?: string | null;
  plan: SegmentPlanItem[];
  segments: { index: number; text: string }[];
  /** 本轮要写的段 index；null 表示本轮是排段轮。 */
  writeIndex?: number | null;
}

/** 提交卡载荷：模型通过工具提交正文，作者确认后才进稿件。
    segment 是偷懒模式的合并卡（多轮共用同一 sessionId）。 */
export interface GenerationCardPayload {
  kind: 'rewrite' | 'continue' | 'segment';
  text: string;
  /** 改写锚点：正文里被替换的原文片段；按行/整章定位时为空。 */
  anchor?: string | null;
  /** 按行定位替换的起始行（含，从 1 计，口径与引用块/grep 一致）。 */
  startLine?: number | null;
  /** 按行定位替换的结束行（含）；缺省与 startLine 相同。 */
  endLine?: number | null;
  /** 整章替换：text 为整章新正文，确认后覆盖当前草稿。 */
  wholeChapter?: boolean;
  /** segment 卡：分段会话 ID（多轮共用）。 */
  sessionId?: string | null;
  /** segment 卡：本轮写出的段序号。 */
  segmentIndex?: number | null;
  /** segment 卡：分段清单（排段轮携带完整清单；写段轮可带调整后的清单）。 */
  plan?: SegmentPlanItem[] | null;
  /** segment 卡：本段正文超过 500 字被后端截断。 */
  isTruncated?: boolean | null;
}

/** 前端侧卡片：带确认状态，随消息持久化。
    streaming = 卡片正文仍在流式生成（text 是部分正文，确认按钮隐藏）。
    segment 合并卡额外持有分段会话状态（segments 按 index 累计）。 */
export interface GenerationCard extends GenerationCardPayload {
  status: 'pending' | 'inserted' | 'discarded';
  streaming?: boolean;
  /** segment 合并卡：已生成各段（含状态）。 */
  segments?: SegmentSegmentState[];
}

/** react 工具循环里的一次思考/工具调用/卡片，展示为消息内过程条或提交卡。
    card_delta 是卡片正文的流式预览（card.text 为累计部分正文，原地替换）。 */
export interface AgentStep {
  generationId: string;
  kind: 'thinking' | 'tool_call' | 'tool_result' | 'card' | 'card_delta';
  label: string;
  /** thinking 步骤的累计思考文本（滑动窗口，前端原地替换）。 */
  detail?: string | null;
  /** thinking 活性指示：本轮思考累计字数与已耗时（毫秒），仅进行中携带。 */
  thinkingTotalChars?: number | null;
  thinkingElapsedMs?: number | null;
  /** 工具结果是否失败（kind = tool_result 时有意义）：失败时 label 是错误摘要。 */
  failed?: boolean;
  card?: GenerationCardPayload | null;
}

export interface GenerationRequest {
  modelId?: string | null;
  bookId: string;
  chapterId: string;
  prompt: string;
  chapterContent?: string | null;
  history: ChatTurn[];
  /** 思考档位：缺省跟随模型默认；off/low/medium/high 由前端选择器下发。 */
  thinkingEffort?: 'off' | 'low' | 'medium' | 'high' | null;
  /** 生成动作：缺省为讨论；写作三档差异见各模式（lazy = 分段接力）。 */
  action?: 'discuss' | 'daily' | 'lazy' | 'auto' | null;
  /** 偷懒模式分段会话状态：前端每轮带入，仅 action = lazy 时有意义。 */
  segmentSession?: SegmentSessionState | null;
}

export interface GenerationResult {
  content: string;
  model: string;
  promptTokens: number;
  completionTokens: number;
  elapsedMs: number;
  usageId: string;
  cancelled: boolean;
  /** react 工具轮次耗尽被截断：展示「轮次耗尽」提示与继续按钮。 */
  exhausted: boolean;
}

export interface UsageRecord {
  id: string;
  providerId: string | null;
  modelId: string | null;
  modelName: string;
  bookId: string | null;
  chapterId: string | null;
  action: string;
  status: string;
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
  createdAt: string;
}

// ---------- 设定集 ----------

export type CodexCategory =
  | 'character'
  | 'faction'
  | 'location'
  | 'item'
  | 'creature'
  | 'concept';

export interface CodexEntity {
  id: string;
  bookId: string;
  category: CodexCategory;
  name: string;
  aliases: string[];
  /** 一句话简介（不超过 30 字）。 */
  summary: string;
  status: string;
  isPinned: boolean;
  source: string;
  /** 人物/组织小传。 */
  bio: string;
  imageRef: string | null;
  prototype: string;
  factionId: string | null;
  /** 锁定字段的 JSON 数组（原文 JSON）。 */
  lockedFields: string;
  lastChapter: number | null;
  createdAt: string;
  updatedAt: string;
}

export interface CodexEntityInput {
  id?: string | null;
  category: CodexCategory;
  name: string;
  aliases: string[];
  summary?: string | null;
  status?: string | null;
  isPinned?: boolean;
  bio?: string | null;
  imageRef?: string | null;
  prototype?: string | null;
  factionId?: string | null;
  lockedFields?: string[] | null;
  lastChapter?: number | null;
}

export interface CodexEntry {
  id: string;
  bookId: string;
  /** NULL 表示全书级条目（规则/文风）。 */
  entityId: string | null;
  kind: string;
  title: string;
  content: string;
  isPinned: boolean;
  /** 起始生效章号（含），0 = 从头生效。 */
  fromChapter: number;
  /** 最后生效章号（含）；NULL = 一直生效。 */
  toChapter: number | null;
  createdAt: string;
  updatedAt: string;
}

export interface CodexEntryInput {
  id?: string | null;
  entityId?: string | null;
  kind: string;
  title: string;
  content?: string | null;
  isPinned?: boolean;
  fromChapter?: number | null;
  toChapter?: number | null;
}

export interface CodexRelation {
  id: string;
  bookId: string;
  fromId: string;
  toId: string;
  fromName: string;
  toName: string;
  relation: string;
  kind: string;
  note: string;
  fromChapter: number;
  toChapter: number | null;
  /** 起始生效章节 id（含），NULL = 从头生效。 */
  fromChapterId: string | null;
  /** 最后生效章节 id（含）；NULL = 一直生效。 */
  toChapterId: string | null;
  isSecret: boolean;
  evidence: string;
  locked: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface CodexRelationInput {
  id?: string | null;
  fromId: string;
  toId: string;
  relation: string;
  kind: string;
  note?: string | null;
  fromChapter?: number | null;
  /** 章节区间（章节 id 口径）：给了 from 时覆盖旧章号。 */
  fromChapterId?: string | null;
  toChapterId?: string | null;
  isSecret?: boolean;
  /** 锁定开关（缺省保持不变）；锁定的关系不能被提案修改或删除。 */
  locked?: boolean;
  evidence?: string | null;
}

export interface CodexEvent {
  id: string;
  bookId: string;
  entityId: string;
  entityName: string;
  kind: string;
  title: string;
  detail: string;
  /** NULL 表示开篇前历史。 */
  chapterIndex: number | null;
  storyTime: string;
  importance: number;
  createdAt: string;
  updatedAt: string;
}

export interface CodexEventInput {
  id?: string | null;
  entityId: string;
  kind: string;
  title: string;
  detail?: string | null;
  chapterIndex?: number | null;
  storyTime?: string | null;
  importance?: number | null;
}

/** 注入/预览用的实体整包。 */
export interface CodexBundle {
  entity: CodexEntity;
  entries: CodexEntry[];
  relations: CodexRelation[];
  events: CodexEvent[];
}

/** AI 提案载荷：实体引用一律用名字，确认物化时解析为 id。 */
export type CodexProposalPayload =
  | {
      type: 'entity';
      category: CodexCategory;
      name: string;
      aliases: string[];
      summary: string;
      bio?: string;
      /** 来源章号：物化时 first_chapter / last_chapter 记为该章顺序号。 */
      chapter?: number;
    }
  | {
      type: 'entry';
      entityName: string;
      kind: string;
      title: string;
      content: string;
      fromChapter: number;
    }
  /** 过期既有条目：toChapter 为最后生效章号（含）。 */
  | { type: 'entry_close'; entityName: string; title: string; toChapter: number }
  | {
      type: 'relation';
      fromName: string;
      toName: string;
      relation: string;
      kind: string;
      note: string;
      fromChapter: number;
      isSecret?: boolean;
      evidence?: string;
    }
  | {
      type: 'event';
      entityName: string;
      kind: string;
      title: string;
      detail: string;
      chapterIndex: number | null;
      storyTime: string;
    }
  /** 新增原子事实：entityName 为空表示全书级事实。 */
  | {
      type: 'fact';
      entityName: string;
      text: string;
      facet: string;
      slot?: string | null;
      fromChapter: number;
      evidence: string;
    }
  /** 关闭既有事实：实体 + 文本定位，toChapter 为最后生效章号（含）。 */
  | {
      type: 'fact_close';
      entityName: string;
      text: string;
      toChapter: number;
      evidence: string;
    }
  /** 状态推进：同实体同 key 的旧记录由物化自动关闭。 */
  | {
      type: 'state';
      entityName: string;
      key: string;
      value: string;
      fromChapter: number;
      evidence: string;
    }
  /** 新建剧情线：parties 是实体名列表。 */
  | {
      type: 'thread';
      kind: string;
      title: string;
      summary: string;
      parties: string[];
      plantedChapter: number;
      evidence: string;
    }
  /** 剧情线推进：按标题定位线，追加一拍。 */
  | { type: 'thread_beat'; title: string; chapter: number; note: string; evidence: string }
  /** 章摘要：threadsTouched 是剧情线标题列表。 */
  | {
      type: 'summary';
      chapter: number;
      summary: string;
      endingMood: string;
      threadsTouched: string[];
      evidence: string;
    }
  /** 时间线（每章一行）：故事内时间、事件列表与不可逆变化。 */
  | {
      type: 'timeline';
      chapter: number;
      storyTime: string;
      events: string[];
      outcome: string;
      evidence: string;
    }
  /** 编辑既有设定：只提交要改的字段，null = 保持不变。 */
  | {
      type: 'entity_edit';
      name: string;
      newName?: string | null;
      category?: string | null;
      aliases?: string[] | null;
      summary?: string | null;
    }
  /** 删除实体：条目/关系/事件随级联删除。 */
  | { type: 'entity_delete'; name: string }
  | {
      type: 'entry_edit';
      entityName: string;
      title: string;
      newTitle?: string | null;
      kind?: string | null;
      content?: string | null;
    }
  | { type: 'entry_delete'; entityName: string; title: string }
  | {
      type: 'relation_edit';
      fromName: string;
      toName: string;
      relation: string;
      newRelation?: string | null;
      kind?: string | null;
      note?: string | null;
    }
  | { type: 'relation_delete'; fromName: string; toName: string; relation: string }
  | {
      type: 'event_edit';
      entityName: string;
      title: string;
      newTitle?: string | null;
      kind?: string | null;
      detail?: string | null;
      chapterIndex?: number | null;
      storyTime?: string | null;
    }
  | { type: 'event_delete'; entityName: string; title: string };

export interface CodexProposal {
  id: string;
  bookId: string;
  payload: CodexProposalPayload;
  evidence: string;
  /** 别名去重命中的已有实体 id。 */
  duplicateOf: string | null;
  status: string;
  source: string;
  createdAt: string;
  updatedAt: string;
}

export interface CodexProposalDecision {
  confirmed: boolean;
  patch?: CodexProposalPayload | null;
}

/** 定稿抽取结果：新增类直接入账（收件箱），例外三类留在待确认队列。 */
export interface CodexExtractResult {
  pending: CodexProposal[];
  /** 自动入账条数（收件箱记录）。 */
  posted: number;
  /** 原句核对 / 去重 / 屏蔽丢弃的条数。 */
  dropped: number;
}

/** 收件箱单条入账记录。 */
export interface CodexLedgerEntry {
  id: string;
  chapterId: string | null;
  kind: string;
  summary: string;
  /** 提案载荷里的原句，收件箱展示用。 */
  evidence: string;
  status: string;
  createdAt: string;
}

/** 收件箱按章分组：超过 10 章未处理标记 stale（待查），不阻塞续写。 */
export interface CodexInboxGroup {
  chapterId: string;
  chapterNo: number;
  stale: boolean;
  entries: CodexLedgerEntry[];
}

/** 维护耗时埋点分项：处理提案 / 改作战图 / 核时间线 / 文风页（08 阶段口径）。 */
export type CodexMaintenanceSurface = 'proposal' | 'plan' | 'timeline' | 'style';

/** 一章的维护耗时分项（秒）。 */
export interface CodexMaintenanceRow {
  chapterId: string;
  chapterNo: number;
  proposalSecs: number;
  planSecs: number;
  timelineSecs: number;
  styleSecs: number;
  totalSecs: number;
}

/** 实测指标统计（08 阶段）：埋点聚合 + 次指标。 */
export interface CodexMetrics {
  postedTotal: number;
  undoneTotal: number;
  pendingExtract: number;
  autoPostRate: number;
  undoRate: number;
  inboxBacklog: number;
  maintenance: CodexMaintenanceRow[];
}

/** 一条知情记录：谁 + 知道/不知道什么（已解析为可读文本）。 */
export interface CodexKnowledgeLine {
  who: string;
  target: string;
}

/** 知情边界：出场角色已知道的目标 + 尚不知情的相关出场人物。 */
export interface CodexKnowledgeBoundary {
  known: CodexKnowledgeLine[];
  unknown: CodexKnowledgeLine[];
}

/** 前情：上一章摘要与情绪落点、当前卷目标与基调。 */
export interface CodexRecap {
  previousSummary: string | null;
  previousMood: string | null;
  volumeGoal: string | null;
  volumeTone: string | null;
}

/** 本章作战图：实体与剧情线已解析为名字。 */
export interface CodexChapterPlanBrief {
  intent: string;
  goal: string;
  cast: string[];
  location: string | null;
  threads: string[];
  endingMood: string;
}

/** 按出场实体分组的事实：一句话简介 + 当前有效事实/状态/一跳关系。 */
export interface CodexEntityFacts {
  entityId: string;
  name: string;
  category: CodexCategory;
  summary: string;
  facts: CodexFact[];
  states: CodexState[];
  relations: CodexRelation[];
}

/** 分层装配结果（续写与右栏预览同源）。 */
export interface CodexBrief {
  cornerstone: CodexFact[];
  facts: CodexEntityFacts[];
  threads: CodexThread[];
  knowledge: CodexKnowledgeBoundary;
  recap: CodexRecap;
  plan: CodexChapterPlanBrief | null;
  /** 本章新生效的事实与状态。 */
  fresh: string[];
}

/** 逐层 token 估算。 */
export interface CodexBriefTokens {
  system: number;
  style: number;
  cornerstone: number;
  facts: number;
  threads: number;
  recapPlan: number;
  tail: number;
}

/** 右栏预览：Brief + 文风段 + 逐层 token + 被裁掉的条目。 */
export interface CodexPreview {
  brief: CodexBrief;
  /** 文风段正文（空 = 未配置或全部被预算裁掉）。 */
  style: string;
  tokens: CodexBriefTokens;
  dropped: string[];
}

// ---------- 账本（0007）----------

export interface CodexAlias {
  id: string;
  bookId: string;
  entityId: string;
  alias: string;
  createdAt: string;
}

export interface CodexAliasInput {
  id?: string | null;
  entityId: string;
  alias: string;
}

export interface CodexFact {
  id: string;
  bookId: string;
  /** NULL = 全书级事实。 */
  entityId: string | null;
  text: string;
  facet: string;
  /** 同类替换分组；NULL 不替换。 */
  slot: string | null;
  /** JSON 或 NULL（原文 JSON）。 */
  limits: string | null;
  fromChapterId: string | null;
  toChapterId: string | null;
  sourceChapterId: string | null;
  evidence: string;
  origin: string;
  locked: boolean;
  isPinned: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface CodexFactInput {
  id?: string | null;
  entityId?: string | null;
  text: string;
  facet?: string;
  slot?: string | null;
  limits?: string | null;
  fromChapterId?: string | null;
  toChapterId?: string | null;
  evidence?: string | null;
  locked?: boolean;
  isPinned?: boolean;
}

export interface CodexState {
  id: string;
  bookId: string;
  entityId: string;
  key: string;
  value: string;
  fromChapterId: string | null;
  toChapterId: string | null;
  evidence: string;
  origin: string;
  locked: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface CodexStateInput {
  id?: string | null;
  entityId: string;
  key: string;
  value?: string | null;
  fromChapterId?: string | null;
  toChapterId?: string | null;
  evidence?: string | null;
  locked?: boolean;
}

/** 剧情线上的一拍：章 id + 一句话推进记录。 */
export interface CodexThreadBeat {
  chapterId: string | null;
  note: string;
}

export interface CodexThread {
  id: string;
  bookId: string;
  kind: string;
  title: string;
  summary: string;
  parties: string[];
  plantedChapterId: string | null;
  /** 唯一排期字段；NULL = 不排期，只做长期未推进提示。 */
  dueChapterId: string | null;
  status: string;
  lastBeatChapterId: string | null;
  deliveredChapterId: string | null;
  beats: CodexThreadBeat[];
  createdAt: string;
  updatedAt: string;
}

export interface CodexThreadInput {
  id?: string | null;
  kind?: string;
  title: string;
  summary?: string | null;
  parties?: string[] | null;
  plantedChapterId?: string | null;
  dueChapterId?: string | null;
  status?: string;
  lastBeatChapterId?: string | null;
  deliveredChapterId?: string | null;
  beats?: CodexThreadBeat[] | null;
}

export interface CodexTimeline {
  /** 对应章节；预埋行（章节尚不存在）为 null。 */
  chapterId: string | null;
  bookId: string;
  /** 章号（从 1 起）。 */
  chapterNo: number;
  storyTime: string;
  /** JSON 数组原文（事件项结构沿用旧事件字段）。 */
  events: string;
  outcome: string;
  updatedAt: string;
}

export interface CodexTimelineInput {
  /** 对应章节 id；预埋行传 null 并给 chapterNo。 */
  chapterId?: string | null;
  /** 预埋行的章号；有 chapterId 时忽略。 */
  chapterNo?: number | null;
  storyTime?: string | null;
  /** JSON 数组原文；为空表示清空或保持（由调用方决定）。 */
  events?: string | null;
  outcome?: string | null;
}

export interface CodexKnowledge {
  id: string;
  bookId: string;
  knowerId: string;
  targetType: string;
  targetId: string;
  learnedChapterId: string | null;
  how: string;
  createdAt: string;
  updatedAt: string;
}

export interface CodexKnowledgeInput {
  id?: string | null;
  knowerId: string;
  targetType: string;
  targetId: string;
  learnedChapterId?: string | null;
  how?: string;
}

export interface CodexChapterSummary {
  chapterId: string;
  bookId: string;
  summary: string;
  endingMood: string;
  threadsTouched: string[];
  updatedAt: string;
}

export interface CodexChapterSummaryInput {
  chapterId: string;
  summary: string;
  endingMood?: string | null;
  threadsTouched?: string[] | null;
}

export interface CodexVolumePlan {
  id: string;
  bookId: string;
  title: string;
  fromChapterId: string | null;
  toChapterId: string | null;
  goal: string;
  plannedEnding: string;
  tone: string;
  createdAt: string;
  updatedAt: string;
}

export interface CodexVolumePlanInput {
  id?: string | null;
  title: string;
  fromChapterId?: string | null;
  toChapterId?: string | null;
  goal?: string | null;
  plannedEnding?: string | null;
  tone?: string | null;
}

/** 作战卡节拍：流水线按拍生成正文的最小单元。 */
export interface CodexBeat {
  /** 出场实体 id。 */
  cast: string[];
  goal: string;
  obstacle: string;
  entryState: string;
  exitState: string;
}

export interface CodexChapterPlan {
  chapterId: string;
  bookId: string;
  intent: string;
  goal: string;
  cast: string[];
  locationId: string | null;
  threads: string[];
  endingMood: string;
  /** 写前检查结果（JSON 数组原文）。 */
  conflicts: string;
  beats: CodexBeat[];
  constraints: string[];
  updatedAt: string;
}

/** 角色语音：文风档案里每个角色的语气与口头禅。 */
export interface CodexCharacterVoice {
  entityId?: string | null;
  style: string;
  catchphrase: string;
}

export interface CodexStyleProfile {
  bookId: string;
  bannedWords: string[];
  mustKeep: string[];
  characterVoice: CodexCharacterVoice[];
  updatedAt: string;
}

export interface CodexStyleProfileInput {
  bannedWords?: string[] | null;
  mustKeep?: string[] | null;
  characterVoice?: CodexCharacterVoice[] | null;
}

export interface CodexStyleSample {
  id: string;
  bookId: string;
  text: string;
  sourceChapterId: string | null;
  active: boolean;
  createdAt: string;
}

export interface CodexStyleSampleInput {
  id?: string | null;
  text: string;
  sourceChapterId?: string | null;
  active?: boolean;
}

/** 书级设定集选项（book.codex_options 的投影）。 */
export interface CodexOptions {
  knowledgeEnabled: boolean;
}

export interface CodexOptionsInput {
  knowledgeEnabled: boolean;
}

// ---------- 正文流水线（ADR 0007） ----------

/** 流水线档位：同一状态机服务三档，差异只在暂停点。 */
export type ProseTier = 'daily' | 'lazy' | 'auto';

/** 运行状态（后端小写蛇形序列化）。filling_card/writing 为 ADR 0008 的
    Agent 主导状态；drafting/reviewing/revising 仅旧运行可见，恢复时后端归一。 */
export type ProseRunState =
  | 'awaiting_card'
  | 'choosing'
  | 'filling_card'
  | 'writing'
  | 'drafting'
  | 'reviewing'
  | 'revising'
  | 'capped'
  | 'landed'
  | 'finished'
  | 'blocked';

/** 决策日志里的一条（只追加，seq 从 1 起递增）。 */
export interface ProseLogEntry {
  seq: number;
  kind: string;
  beat: number;
  payload: unknown;
}

/** 流水线运行。 */
export interface ProseRun {
  id: string;
  bookId: string;
  chapterId: string;
  tier: ProseTier;
  state: ProseRunState;
  beatIndex: number;
  /** 卡快照里的节拍数。 */
  beatCount: number;
  sampleText: string | null;
  log: ProseLogEntry[];
}

/** prose://update 载荷：chapterContent 仅在刚入稿时携带（入稿后的整章正文）。 */
export interface ProseUpdate {
  run: ProseRun;
  chapterContent?: string;
}

/** prose://chunk 载荷：某拍出文增量。 */
export interface ProseChunk {
  runId: string;
  beat: number;
  delta: string;
}

/** prose://step 载荷：瞬时过程事件（思考/补卡产出/收尾叙述流式），不落库。 */
export interface ProseStep {
  runId: string;
  kind: 'thinking' | 'card' | 'narration';
  label: string;
  detail?: string;
  thinkingTotalChars?: number;
  thinkingElapsedMs?: number;
}

/** start_prose_run 入参：sample 日常档必填，intent 作为作者补充进卡快照。 */
export interface ProseRunStartInput {
  bookId: string;
  chapterId: string;
  tier: ProseTier;
  sample?: string | null;
  intent?: string | null;
  /** 前端未落库的正文，启动时一并落库。 */
  chapterContent?: string | null;
}

/** 状态变更命令的返回：chapterContent 仅在 resolveCapped(accept) 刚入稿时携带。 */
export interface ProseCommandOutcome {
  run: ProseRun;
  chapterContent?: string;
}

// ---------- 数据同步 ----------

/** synced = 整轮完成（含上传）；conflict = 本地已合并、正文冲突待裁决（未上传）。 */
export type SyncState = 'synced' | 'conflict';

/** 冲突清单里的一条：正文表同一行双侧都改，等待作者裁决。 */
export interface SyncConflict {
  table: string;
  rowId: string;
  /** 人类可读名（章节 / 草稿取 title）。 */
  label: string;
  /** 合并时抓取的远端整行，「用服务上的」裁决时就地覆盖本地。 */
  remoteRow: Record<string, unknown>;
}

/** syncRun / syncResolve 的返回。 */
export interface SyncStatus {
  state: SyncState;
  conflicts: SyncConflict[];
  lastSyncedAt: string | null;
}

/** 同步页静态状态查询。 */
export interface SyncStatusInfo {
  remoteUrlConfigured: boolean;
  lastSyncedAt: string | null;
  pendingConflicts: SyncConflict[];
}

/** 裁决动作：use_remote 覆盖本地 / use_local 保留本地（上传覆盖远端）/ skip 留在待决清单。 */
export type SyncDecisionAction = 'use_remote' | 'use_local' | 'skip';

export interface SyncDecisionInput {
  table: string;
  rowId: string;
  action: SyncDecisionAction;
}

/** 服务器启动脚本与启动命令文本（同步页一键复制用）。 */
export interface SyncServerScript {
  script: string;
  command: string;
}
