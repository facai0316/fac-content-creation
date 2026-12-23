import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api/client';
import { useCodexStore } from '../stores/codexStore';
import type {
  AgentStep,
  Book,
  Chapter,
  ChatTurn,
  GenerationAction,
  GenerationCard,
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

/** 过程条步骤：思考（带累计文本，进行中滚动）或工具调用。 */
export interface ChatStep {
  kind: 'thinking' | 'tool';
  label: string;
  detail?: string;
  running?: boolean;
  /** 工具执行失败：过程条上显示 ✗，detail 是错误摘要。 */
  failed?: boolean;
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  /** 快捷动作的展示标签；自由对话时为空。 */
  action?: GenerationAction;
  streaming?: boolean;
  cancelled?: boolean;
  /** react 工具轮次耗尽被截断：消息下方挂「轮次耗尽」提示与继续入口。 */
  exhausted?: boolean;
  /** 续写/改写提交卡：模型通过工具（或码字动作）提交的正文，等作者确认。 */
  cards?: GenerationCard[];
  /** 提取结果消息：只显示说明文字，不出现候选卡。 */
  extracted?: boolean;
  /** react 循环的过程步骤（思考/工具调用），按发生顺序。 */
  steps?: ChatStep[];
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

/** 每本书的每一章各自一份对话记录，互不串上下文。 */
const chatStorageKey = (bookId: string | null, chapterId: string | null) =>
  bookId && chapterId ? `chat:${bookId}:${chapterId}` : null;

/** 归档库：每本书每章一份，新会话时把当前对话整体挪进来。
    暂无翻阅入口，数据先落着，以后做历史会话浏览直接读这个键。 */
const ARCHIVE_LIMIT = 20;
const chatArchiveKey = (bookId: string, chapterId: string) =>
  `chat-archive:${bookId}:${chapterId}`;

interface ArchivedConversation {
  id: string;
  archivedAt: number;
  messages: ChatMessage[];
}

function archiveConversation(key: string, messages: ChatMessage[]) {
  if (!messages.length) return;
  try {
    const raw = localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    const list: ArchivedConversation[] = Array.isArray(parsed) ? parsed : [];
    list.unshift({ id: newId(), archivedAt: Date.now(), messages });
    localStorage.setItem(key, JSON.stringify(list.slice(0, ARCHIVE_LIMIT)));
  } catch {
    // 归档失败不阻断新会话
  }
}

function loadStoredMessages(key: string | null): ChatMessage[] {
  if (!key) return [];
  try {
    const raw = localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    if (!Array.isArray(parsed)) return [];
    // 旧版 steps 是 string[]：归一成结构化 ChatStep；旧坏数据里字面 \n
    // （模型不守协议时漏出的转义序列）清洗成真实换行，Markdown 才能分段。
    return (parsed as ChatMessage[]).map((message) => ({
      ...message,
      content: message.content?.replace(/\\n/g, '\n'),
      steps: Array.isArray(message.steps)
        ? message.steps.map((step) =>
            typeof step === 'string' ? { kind: 'tool' as const, label: step } : step,
          )
        : undefined,
    }));
  } catch {
    return [];
  }
}

export const ACTION_LABEL: Record<GenerationAction, string> = {
  chat: '讨论',
  continue: '续写',
  consistency: '审核',
  polish: '修订',
  setup: '搭设',
  extract: '取设定',
};

/** 自动提取兜底开关的 localStorage 键；值 'off' 表示关闭，默认开启。 */
const AUTO_EXTRACT_KEY = 'writers-studio.autoExtract';

export function autoExtractEnabled(): boolean {
  try {
    return localStorage.getItem(AUTO_EXTRACT_KEY) !== 'off';
  } catch {
    return true;
  }
}

/** 把一步过程事件应用到消息上（纯函数，供批量刷新循环使用）。 */
function applyStep(message: ChatMessage, step: AgentStep): ChatMessage {
  // 续写/改写提交卡：工具调用直接变成卡片，作者点确认才进正文。
  if (step.kind === 'card' && step.card) {
    return {
      ...message,
      cards: [...(message.cards ?? []), { ...step.card, status: 'pending' as const }],
    };
  }
  // 工具结果只是给模型的回执，默认不进过程条；
  // 失败结果回标到刚才那次调用上：✗ 状态 + 错误摘要可展开。
  if (step.kind === 'tool_result') {
    if (!step.failed) {
      return message;
    }
    const steps = message.steps ?? [];
    const lastToolIndex = steps.findLastIndex((item) => item.kind === 'tool');
    if (lastToolIndex === -1) {
      return message;
    }
    const lastTool = steps[lastToolIndex];
    return {
      ...message,
      steps: [
        ...steps.slice(0, lastToolIndex),
        { ...lastTool, failed: true, detail: step.label },
        ...steps.slice(lastToolIndex + 1),
      ],
    };
  }
  const steps = message.steps ?? [];
  if (step.kind === 'thinking') {
    // 同一轮思考原地替换：文本滚动、状态保持进行中。
    const last = steps[steps.length - 1];
    if (last?.kind === 'thinking') {
      return {
        ...message,
        steps: [
          ...steps.slice(0, -1),
          { ...last, detail: step.detail ?? last.detail, running: true },
        ],
      };
    }
    return {
      ...message,
      steps: [
        ...steps,
        { kind: 'thinking', label: step.label, detail: step.detail ?? undefined, running: true },
      ],
    };
  }
  // 工具调用：结束上一段思考，追加调用行。
  return {
    ...message,
    steps: [
      ...steps.map((item) =>
        item.kind === 'thinking' ? { ...item, running: false } : item,
      ),
      { kind: 'tool', label: step.label },
    ],
  };
}

export function useChat({
  book,
  chapter,
  chapterContent,
  selection,
  onInsert,
  replaceText,
}: {
  book: Book | null;
  chapter: Chapter | null;
  chapterContent: string;
  selection: string;
  onInsert: (text: string) => void;
  replaceText: (anchor: string, text: string) => void;
}) {
  const [messages, setMessages] = useState<ChatMessage[]>(() =>
    loadStoredMessages(chatStorageKey(book?.id ?? null, chapter?.id ?? null)),
  );
  // 记录当前 messages 归属的存储键，避免换章瞬间把旧对话写进新章节的记录里。
  const [messagesKey, setMessagesKey] = useState<string | null>(() =>
    chatStorageKey(book?.id ?? null, chapter?.id ?? null),
  );
  const [isStreaming, setIsStreaming] = useState(false);
  const generationRef = useRef<string | null>(null);
  const messagesRef = useRef(messages);
  messagesRef.current = messages;
  const chatKeyRef = useRef<string | null>(
    chatStorageKey(book?.id ?? null, chapter?.id ?? null),
  );

  // 流式事件按帧合并：思考增量每条都带全量文本（单步最长 4000 字），逐条
  // setMessages 会让主线程被事件洪水压垮——结束时积压一次性渲染就是那次
  // 「短暂卡死」。这里 80ms 批量应用增量与过程步骤，结束时同步清空缓冲。
  const streamBufferRef = useRef<{ id: string; delta: string; steps: AgentStep[] }>({
    id: '',
    delta: '',
    steps: [],
  });
  const flushTimerRef = useRef<number | null>(null);
  const flushStreamBuffer = useCallback(() => {
    if (flushTimerRef.current !== null) {
      window.clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    const buffer = streamBufferRef.current;
    if (!buffer.id || (!buffer.delta && buffer.steps.length === 0)) return;
    const { id, delta, steps } = buffer;
    streamBufferRef.current = { id, delta: '', steps: [] };
    setMessages((prev) =>
      prev.map((message) => {
        if (message.id !== id) return message;
        let next = message;
        if (delta) next = { ...next, content: next.content + delta };
        for (const step of steps) next = applyStep(next, step);
        return next;
      }),
    );
  }, []);
  const queueStreamEvent = useCallback(
    (id: string, event: { kind: 'delta'; delta: string } | { kind: 'step'; step: AgentStep }) => {
      const buffer = streamBufferRef.current;
      if (buffer.id !== id) {
        streamBufferRef.current = { id, delta: '', steps: [] };
      }
      if (event.kind === 'delta') {
        streamBufferRef.current.delta += event.delta;
      } else {
        streamBufferRef.current.steps.push(event.step);
      }
      if (flushTimerRef.current === null) {
        flushTimerRef.current = window.setTimeout(flushStreamBuffer, 80);
      }
    },
    [flushStreamBuffer],
  );
  // 卸载时清掉挂起的定时器，避免对已卸载组件 setState。
  useEffect(() => {
    return () => {
      if (flushTimerRef.current !== null) {
        window.clearTimeout(flushTimerRef.current);
        flushTimerRef.current = null;
      }
    };
  }, []);

  // 换章就换一段对话（各自持久化），避免把上一章的上下文带进来。
  useEffect(() => {
    const key = chatStorageKey(book?.id ?? null, chapter?.id ?? null);
    if (chatKeyRef.current === key) return;
    chatKeyRef.current = key;
    if (generationRef.current) {
      void api.cancelGeneration(generationRef.current);
      generationRef.current = null;
    }
    setIsStreaming(false);
    setMessages(loadStoredMessages(key));
    setMessagesKey(key);
  }, [book?.id, chapter?.id]);

  // 聊天记录持久化到 localStorage，刷新后恢复；流式生成中不落盘，结束后再写。
  useEffect(() => {
    const key = chatStorageKey(book?.id ?? null, chapter?.id ?? null);
    if (!key || messagesKey !== key) return;
    if (messages.some((message) => message.streaming)) return;
    try {
      localStorage.setItem(key, JSON.stringify(messages));
    } catch {
      // 存储失败（如空间不足）不阻断对话
    }
  }, [messagesKey, messages, book?.id, chapter?.id]);

  const send = useCallback(
    async (action: GenerationAction, prompt: string, modelId?: string | null) => {
      if (!book || !chapter || isStreaming) return;
      const trimmed = prompt.trim();
      if ((action === 'chat' || action === 'setup') && !trimmed) return;

      const assistantId = newId();
      const generationId = newId();

      // 提取走独立的非流式命令，结果只进提案队列等确认，不产生候选稿。
      if (action === 'extract') {
        setMessages((prev) => [
          ...prev,
          { id: newId(), role: 'user', content: '扫描本章设定', action },
          { id: assistantId, role: 'assistant', content: '', action, streaming: true },
        ]);
        setIsStreaming(true);
        try {
          const proposals = await api.extractCodex(
            book.id,
            chapter.id,
            chapterContent,
            modelId ?? null,
          );
          // 提案已入队，刷新设定集数据（右栏候选与注入预览跟手）。
          await useCodexStore.getState().loadBook(book.id);
          setMessages((prev) =>
            prev.map((message) =>
              message.id === assistantId
                ? {
                    ...message,
                    content: proposals.length
                      ? `已提取 ${proposals.length} 条设定提案，到右栏「设定」里确认入库。`
                      : '本章没有提取到值得记录的新设定。',
                    streaming: false,
                    extracted: true,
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
          setIsStreaming(false);
        }
        return;
      }

      // 用户气泡显示输入内容；纯动作发送（无输入）时显示动作标签。
      const label = trimmed || ACTION_LABEL[action];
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
          steps: [],
        },
      ]);
      setIsStreaming(true);
      generationRef.current = generationId;

      // 讨论/搭设走流式 react 工具循环，其余保持 direct 单次调用。
      const isReact = action === 'chat' || action === 'setup';
      try {
        const result = await api.generateStream(
          generationId,
          {
            bookId: book.id,
            chapterId: chapter.id,
            action,
            mode: isReact ? 'react' : 'direct',
            modelId: modelId ?? null,
            // 码字的补充要求与审核的检查重点都走 prompt，后端装配进任务指令。
            prompt: trimmed,
            selection: action === 'polish' ? selection.trim() || null : null,
            chapterContent,
            history,
          },
          (delta) => {
            queueStreamEvent(assistantId, { kind: 'delta', delta });
          },
          (step) => {
            queueStreamEvent(assistantId, { kind: 'step', step });
          },
        );
        // 流结束先清空缓冲：最终回写要基于完整累计内容。
        flushStreamBuffer();
        // 搭设完成后刷新设定集，右栏候选与注入预览跟手。
        if (action === 'setup') {
          await useCodexStore.getState().loadBook(book.id);
        }
        setMessages((prev) =>
          prev.map((message) => {
            if (message.id !== assistantId) return message;
            // 搭设没有提出新提案时补一句说明；有提案走底部常驻提案 Banner。
            let note = '';
            if (action === 'setup') {
              const pending = useCodexStore
                .getState()
                .proposals.filter((proposal) => proposal.status === 'pending')
                .length;
              if (pending === 0) {
                note = '\n\n这次没有提出新提案。';
              }
            }
            // 码字的续写/改写结果直接映射成提交卡：确认后追加或替换正文。
            const card: GenerationCard | null =
              action === 'continue'
                ? { kind: 'continue', text: result.content, anchor: null, status: 'pending' }
                : action === 'polish'
                  ? {
                      kind: 'rewrite',
                      text: result.content,
                      anchor: selection.trim() || null,
                      status: 'pending',
                    }
                  : null;
            // 流式增量已把正文累计在前端气泡里：结束时不能回写成
            // result.content——react 循环里它只是最后一轮的正文，工具轮会
            // 清空累计文本（表现为「流式正常、结束时页面一闪内容消失」，
            // 落盘的也是空内容）。仅在没收到任何增量时用 result 兜底。
            return {
              ...message,
              content: (message.content || result.content) + note,
              // 流结束：思考步骤全部收尾。
              steps: message.steps?.map((item) =>
                item.kind === 'thinking' ? { ...item, running: false } : item,
              ),
              cards: card ? [...(message.cards ?? []), card] : message.cards,
              streaming: false,
              cancelled: result.cancelled,
              exhausted: result.exhausted || message.exhausted,
              model: result.model,
              completionTokens: result.completionTokens,
            };
          }),
        );
        // 回复后自动提取兜底：不阻塞 UI，失败静默；续写不在列（正文未落库）。
        if (
          autoExtractEnabled() &&
          (action === 'chat' || action === 'polish' || action === 'consistency')
        ) {
          void api
            .extractCodex(
              book.id,
              chapter.id,
              `${chapterContent}\n\n${result.content}`,
              modelId ?? null,
            )
            .then(() => useCodexStore.getState().loadBook(book.id))
            .catch(() => {
              // 静默：兜底提取失败不打扰对话。
            });
        }
      } catch (error) {
        // 出错路径同样先清缓冲，已生成内容完整保留后再挂错误信息。
        flushStreamBuffer();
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

  /** 新会话：当前对话整体归档后清空上下文，从头开始新一轮。 */
  const startNewConversation = useCallback(() => {
    if (isStreaming || !book || !chapter) return;
    const key = chatStorageKey(book.id, chapter.id);
    if (messagesKey === key) {
      archiveConversation(chatArchiveKey(book.id, chapter.id), messagesRef.current);
    }
    setMessages([]);
  }, [book, chapter, isStreaming, messagesKey]);

  /** 确认提交卡：续写追加到正文末尾；改写按锚点替换，找不到锚点退化追加。 */
  const confirmCard = useCallback(
    (messageId: string, cardIndex: number) => {
      const target = messagesRef.current.find(
        (message) => message.id === messageId,
      );
      const card = target?.cards?.[cardIndex];
      if (!card || card.status !== 'pending' || !card.text.trim()) return;
      const anchor = card.kind === 'rewrite' ? card.anchor?.trim() || selection.trim() : '';
      if (anchor) {
        replaceText(anchor, card.text);
      } else {
        onInsert(card.text);
      }
      setMessages((prev) =>
        prev.map((message) =>
          message.id !== messageId
            ? message
            : {
                ...message,
                cards: message.cards?.map((item, index) =>
                  index === cardIndex ? { ...item, status: 'inserted' as const } : item,
                ),
              },
        ),
      );
    },
    [onInsert, replaceText, selection],
  );

  /** 丢弃提交卡；码字消息（正文只在卡里）随之整体移除。 */
  const discardCard = useCallback((messageId: string, cardIndex: number) => {
    setMessages((prev) =>
      prev.flatMap((message) => {
        if (message.id !== messageId) return [message];
        const cards = (message.cards ?? []).filter((_, index) => index !== cardIndex);
        // 码字的续写/改写消息正文与卡片同文，卡片丢完消息就没有可展示的内容了。
        const cardOnly =
          message.action === 'continue' || message.action === 'polish';
        if (cardOnly && cards.length === 0 && !message.errorText) return [];
        return [{ ...message, cards }];
      }),
    );
  }, []);

  return {
    messages,
    isStreaming,
    send,
    stop,
    confirmCard,
    discardCard,
    startNewConversation,
  };
}
