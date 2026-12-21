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

export type GenerationAction = 'chat' | 'continue' | 'consistency' | 'polish';

export interface ChatTurn {
  role: 'user' | 'assistant';
  content: string;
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
