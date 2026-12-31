/**
 * 启动一次性迁移：旧 localStorage 里的 AI 对话记录与偏好写入 SQLite
 * （chat_session/chat_message 与 app_settings），全部成功后清除旧键。
 *
 * 幂等：键不存在直接跳过；单条失败保留旧键下次启动重试，不阻塞启动。
 * 浏览器预览（mock）不迁移。
 */

import { api, isTauri } from '../api/client';

/** 偏好键（key 沿用旧命名，不新增体系）。 */
const PREFERENCE_KEYS = [
  'writers-studio.selectedBook',
  'studio-theme-mode',
  'writers-studio.composerMode',
  'writers-studio.thinkingEffort',
];
const CHAPTER_KEY_PREFIX = 'writers-studio.chapter.';
const DRAFT_KEY_PREFIX = 'writers-studio.draft.';

/** 旧对话键：chat:{bookId}:{chapterId}（id 均不含冒号）。 */
const CHAT_KEY = /^chat:([^:]+):([^:]+)$/;
const CHAT_ARCHIVE_KEY = /^chat-archive:([^:]+):([^:]+)$/;

interface LegacyMessage {
  id: string;
  role: string;
  content: string;
  [key: string]: unknown;
}

interface LegacyArchivedConversation {
  archivedAt: number;
  messages: LegacyMessage[];
}

/** id/role/content 进列，其余字段整体进 payload。 */
function toRecord(message: LegacyMessage) {
  const { id, role, content, ...payload } = message;
  return { id, role, content, payload };
}

function parseJson(raw: string | null): unknown {
  try {
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

async function migrateChat(bookId: string, chapterId: string, key: string) {
  const parsed = parseJson(localStorage.getItem(key));
  if (!Array.isArray(parsed)) return;
  const messages = parsed as LegacyMessage[];
  if (!messages.length) return;
  await api.saveChatMessages(
    bookId,
    chapterId,
    typeof crypto !== 'undefined' && 'randomUUID' in crypto
      ? crypto.randomUUID()
      : `session-${Math.random().toString(16).slice(2)}`,
    messages.map(toRecord),
  );
}

async function migrateChatArchives(
  bookId: string,
  chapterId: string,
  key: string,
) {
  const parsed = parseJson(localStorage.getItem(key));
  if (!Array.isArray(parsed)) return;
  for (const item of parsed as LegacyArchivedConversation[]) {
    if (!Array.isArray(item.messages) || !item.messages.length) continue;
    await api.archiveChatConversation(
      bookId,
      chapterId,
      item.messages.map(toRecord),
      new Date(item.archivedAt).toISOString(),
    );
  }
}

export async function migrateLegacyStorage(): Promise<void> {
  if (!isTauri) return;
  const keys: string[] = [];
  for (let i = 0; i < localStorage.length; i += 1) {
    const key = localStorage.key(i);
    if (key) keys.push(key);
  }
  for (const key of keys) {
    try {
      const chatMatch = CHAT_KEY.exec(key);
      if (chatMatch) {
        await migrateChat(chatMatch[1], chatMatch[2], key);
        localStorage.removeItem(key);
        continue;
      }
      const archiveMatch = CHAT_ARCHIVE_KEY.exec(key);
      if (archiveMatch) {
        await migrateChatArchives(archiveMatch[1], archiveMatch[2], key);
        localStorage.removeItem(key);
        continue;
      }
      const value = localStorage.getItem(key);
      if (value === null) continue;
      if (
        PREFERENCE_KEYS.includes(key) ||
        key.startsWith(CHAPTER_KEY_PREFIX) ||
        key.startsWith(DRAFT_KEY_PREFIX)
      ) {
        await api.setSetting(key, value);
        localStorage.removeItem(key);
      }
    } catch {
      // 单条失败：保留旧键下次重试，不阻塞启动。
    }
  }
}
