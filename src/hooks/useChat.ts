import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api/client';
import type {
  Book,
  Chapter,
  ChatTurn,
  GenerationAction,
} from '../api/types';

export interface GenerationErrorInfo {
  code: string;
  title: string;
  message: string;
}

/** 把 Rust 的 error code 翻译成能指导用户下一步的提示。 */
export function generationErrorInfo(error: unknown): GenerationErrorInfo {
  const code =
    error && typeof error === 'object' && 'code' in error
      ? String((error as { code: unknown }).code)
      : 'unknown';
  const raw =
    error && typeof error === 'object' && 'message' in error
      ? String((error as { message: unknown }).message)
      : '';
  switch (code) {
    case 'missing_model':
      return {
        code,
        title: '还没有配置模型',
        message: '到「设置」里添加供应商和模型，再回来对话。',
      };
    case 'invalid_key':
      return {
        code,
        title: 'API Key 不可用',
        message: raw || 'Key 可能已过期或被删除，请到设置页重新保存。',
      };
    case 'network':
      return {
        code,
        title: '网络连接失败',
        message: raw || '检查网络、代理或供应商地址后重试。',
      };
    case 'provider':
      return {
        code,
        title: '供应商返回错误',
        message: raw || '模型服务暂时不可用，稍后再试。',
      };
    case 'cancelled':
      return { code, title: '已停止生成', message: '已保留生成到一半的内容。' };
    default:
      return {
        code,
        title: '生成失败',
        message: raw || '请稍后重试，或查看日志。',
      };
  }
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  /** 快捷动作的展示标签；自由对话时为空。 */
  action?: GenerationAction;
  streaming?: boolean;
  cancelled?: boolean;
  inserted?: boolean;
  model?: string;
  completionTokens?: number;
  errorCode?: string;
  errorTitle?: string;
  errorText?: string;
}

const newId = () =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `msg-${Math.random().toString(16).slice(2)}`;

export const ACTION_LABEL: Record<GenerationAction, string> = {
  chat: '对话',
  continue: '续写 300 字',
  consistency: '查一致性',
  polish: '润色这段',
};

export function useChat({
  book,
  chapter,
  chapterContent,
  selection,
  onInsert,
}: {
  book: Book | null;
  chapter: Chapter | null;
  chapterContent: string;
  selection: string;
  onInsert: (text: string) => void;
}) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [isStreaming, setIsStreaming] = useState(false);
  const generationRef = useRef<string | null>(null);
  const messagesRef = useRef(messages);
  messagesRef.current = messages;
  const chapterRef = useRef<string | null>(chapter?.id ?? null);

  // 换章就换一段对话，避免把上一章的上下文带进来。
  useEffect(() => {
    if (chapterRef.current === (chapter?.id ?? null)) return;
    chapterRef.current = chapter?.id ?? null;
    if (generationRef.current) {
      void api.cancelGeneration(generationRef.current);
      generationRef.current = null;
    }
    setIsStreaming(false);
    setMessages([]);
  }, [chapter?.id]);

  const send = useCallback(
    async (action: GenerationAction, prompt: string) => {
      if (!book || !chapter || isStreaming) return;
      const trimmed = prompt.trim();
      if (action === 'chat' && !trimmed) return;

      const label = action === 'chat' ? trimmed : ACTION_LABEL[action];
      const assistantId = newId();
      const generationId = newId();
      const history: ChatTurn[] = messagesRef.current
        .filter((message) => !message.errorText && !message.streaming)
        .slice(-6)
        .map((message) => ({ role: message.role, content: message.content }));

      setMessages((prev) => [
        ...prev,
        { id: newId(), role: 'user', content: label, action },
        {
          id: assistantId,
          role: 'assistant',
          content: '',
          action,
          streaming: true,
        },
      ]);
      setIsStreaming(true);
      generationRef.current = generationId;

      try {
        const result = await api.generateStream(
          generationId,
          {
            bookId: book.id,
            chapterId: chapter.id,
            action,
            prompt: action === 'chat' ? trimmed : '',
            selection: action === 'polish' ? selection.trim() || null : null,
            chapterContent,
            history,
          },
          (delta) => {
            setMessages((prev) =>
              prev.map((message) =>
                message.id === assistantId
                  ? { ...message, content: message.content + delta }
                  : message,
              ),
            );
          },
        );
        setMessages((prev) =>
          prev.map((message) =>
            message.id === assistantId
              ? {
                  ...message,
                  content: result.content,
                  streaming: false,
                  cancelled: result.cancelled,
                  model: result.model,
                  completionTokens: result.completionTokens,
                }
              : message,
          ),
        );
      } catch (error) {
        const info = generationErrorInfo(error);
        setMessages((prev) =>
          prev.map((message) =>
            message.id === assistantId
              ? {
                  ...message,
                  streaming: false,
                  errorCode: info.code,
                  errorTitle: info.title,
                  errorText: info.message,
                }
              : message,
          ),
        );
      } finally {
        generationRef.current = null;
        setIsStreaming(false);
      }
    },
    [book, chapter, chapterContent, isStreaming, selection],
  );

  const stop = useCallback(() => {
    const generationId = generationRef.current;
    if (!generationId) return;
    void api.cancelGeneration(generationId);
  }, []);

  const insert = useCallback(
    (messageId: string) => {
      const target = messagesRef.current.find(
        (message) => message.id === messageId,
      );
      if (!target || !target.content.trim() || target.errorText) return;
      onInsert(target.content);
      setMessages((prev) =>
        prev.map((message) =>
          message.id === messageId ? { ...message, inserted: true } : message,
        ),
      );
    },
    [onInsert],
  );

  const discard = useCallback((messageId: string) => {
    setMessages((prev) => prev.filter((message) => message.id !== messageId));
  }, []);

  return { messages, isStreaming, send, stop, insert, discard };
}
