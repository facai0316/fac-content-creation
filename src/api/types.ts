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
  /** 改写锚点：正文里被替换的原文片段；续写与无锚改写为空。 */
  anchor?: string | null;
}

/** 前端侧卡片：带确认状态，随消息持久化。 */
export interface GenerationCard extends GenerationCardPayload {
  status: 'pending' | 'inserted' | 'discarded';
}

/** react 工具循环里的一次思考/工具调用/卡片，展示为消息内过程条或提交卡。 */
export interface AgentStep {
  generationId: string;
  kind: 'thinking' | 'tool_call' | 'tool_result' | 'card';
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
  /** direct 单次调用；react 走流式工具循环（讨论/搭设）。 */
  mode?: 'direct' | 'react';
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
  | { type: 'entry'; entityName: string; kind: string; title: string; content: string }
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
    };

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
