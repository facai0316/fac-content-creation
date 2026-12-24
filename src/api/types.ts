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

/** 管线模型槽位：不同职能的管线各自配置默认模型。 */
export type ModelSlot = 'discuss' | 'write' | 'extract' | 'omni';

export interface ModelPreferences {
  discuss: string | null;
  write: string | null;
  extract: string | null;
  omni: string | null;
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

export interface RemoteModel {
  id: string;
  ownedBy: string | null;
}

export interface AppInfo {
  dataDir: string;
  dbPath: string;
  platform: string;
}

export type GenerationAction =
  | 'chat'
  | 'continue'
  | 'consistency'
  | 'polish'
  | 'setup'
  | 'omni'
  | 'extract';

export interface ChatTurn {
  role: 'user' | 'assistant';
  content: string;
}

/** 续写/改写提交卡载荷：模型通过工具提交正文，作者确认后才进稿件。 */
export interface GenerationCardPayload {
  /** continue 追加到正文末尾；rewrite 替换锚点片段。 */
  kind: 'continue' | 'rewrite';
  text: string;
  /** 改写锚点：正文里被替换的原文片段；按行/整章定位时为空。 */
  anchor?: string | null;
  /** 按行定位替换的起始行（含，从 1 计，口径与引用块/grep 一致）。 */
  startLine?: number | null;
  /** 按行定位替换的结束行（含）；缺省与 startLine 相同。 */
  endLine?: number | null;
  /** 整章替换：text 为整章新正文，确认后覆盖当前草稿。 */
  wholeChapter?: boolean;
}

/** 前端侧卡片：带确认状态，随消息持久化。
    streaming = 卡片正文仍在流式生成（text 是部分正文，确认按钮隐藏）。 */
export interface GenerationCard extends GenerationCardPayload {
  status: 'pending' | 'inserted' | 'discarded';
  streaming?: boolean;
}

/** react 工具循环里的一次思考/工具调用/卡片，展示为消息内过程条或提交卡。
    card_delta 是卡片正文的流式预览（card.text 为累计部分正文，原地替换）。 */
export interface AgentStep {
  generationId: string;
  kind: 'thinking' | 'tool_call' | 'tool_result' | 'card' | 'card_delta';
  label: string;
  /** thinking 步骤的累计思考文本（全量下发，前端原地替换）。 */
  detail?: string | null;
  /** 工具结果是否失败（kind = tool_result 时有意义）：失败时 label 是错误摘要。 */
  failed?: boolean;
  card?: GenerationCardPayload | null;
}

export interface GenerationRequest {
  modelId?: string | null;
  bookId: string;
  chapterId: string;
  action: GenerationAction;
  prompt: string;
  selection?: string | null;
  chapterContent?: string | null;
  history: ChatTurn[];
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
  summary: string;
  status: string;
  isPinned: boolean;
  source: string;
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
  | { type: 'entity'; category: CodexCategory; name: string; aliases: string[]; summary: string }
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

/** 右栏「注入预览」：本章将被注入的整包 + 最终文本块。 */
export interface CodexPreview {
  bundles: CodexBundle[];
  block: string;
}
