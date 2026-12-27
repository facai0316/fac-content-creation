import { useCallback, useEffect, useRef, useState } from 'react';
import { api, frontendLog } from '../api/client';
import { useCodexStore } from '../stores/codexStore';
import { useProposalStore } from '../stores/proposalStore';
import type { ChapterQuote, DraftQuote } from '../stores/editorStore';
import type {
  AgentStep,
  Book,
  Chapter,
  ChatTurn,
  CodexExtractResult,
  GenerationCard,
  GenerationResult,
  SegmentSegmentState,
  SegmentSessionState,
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

/** 过程条步骤：思考（带滑动窗口文本，进行中滚动 + 活性指示）或工具调用。 */
export interface ChatStep {
  kind: 'thinking' | 'tool';
  label: string;
  detail?: string;
  running?: boolean;
  /** thinking 活性指示：本轮思考累计字数 / 已耗时（毫秒）。 */
  thinkingTotalChars?: number;
  thinkingElapsedMs?: number;
  /** 工具执行失败：过程条上显示 ✗，detail 是错误摘要。 */
  failed?: boolean;
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  /** 历史消息的动作标签来源；新消息不再写动作，仅旧记录里的旧值会显示「对话」。 */
  action?: string;
  /** 用户消息附带的正文引用：气泡上显示徽标，上下文里拼引用块。 */
  quote?: ChapterQuote;
  /** 用户消息附带的草稿引用，可多条（ADR 0006）：随消息持久化进上下文。
      旧消息的单条 draftQuote 字段在加载时已归一成单元素数组。 */
  draftQuotes?: DraftQuote[];
  streaming?: boolean;
  cancelled?: boolean;
  /** react 工具轮次耗尽被截断：消息下方挂「轮次耗尽」提示与继续入口。 */
  exhausted?: boolean;
  /** 续写/改写提交卡：模型通过卡片工具提交的正文，等作者确认。 */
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
    // 流式中断留下的 streaming 卡：清掉标记恢复按钮（部分正文可确认/丢弃）。
    return (parsed as ChatMessage[]).map((message) => {
      // 旧版草稿引用是单条 draftQuote：归一成 draftQuotes 数组，历史消息照常显示。
      const { draftQuote, ...rest } = message as ChatMessage & {
        draftQuote?: DraftQuote;
      };
      const normalized: ChatMessage = { ...rest } as ChatMessage;
      if (draftQuote && !normalized.draftQuotes) {
        normalized.draftQuotes = [draftQuote];
      }
      return {
        ...normalized,
        content: normalized.content?.replace(/\\n/g, '\n'),
        steps: Array.isArray(normalized.steps)
          ? normalized.steps.map((step) =>
              typeof step === 'string' ? { kind: 'tool' as const, label: step } : step,
            )
          : undefined,
        cards: normalized.cards?.map((card) =>
          card.streaming ? { ...card, streaming: false } : card,
        ),
      };
    });
  } catch {
    return [];
  }
}

/** 动作标签：生成动作已收缩到「讨论」一项；历史记录里的旧动作值统一显示「对话」。 */
export const ACTION_LABEL: Record<string, string> = {
  chat: '讨论',
};

/** 气泡标题：旧动作值不再有对应模式，统一归「对话」。 */
export function messageActionLabel(action?: string): string {
  if (!action) return 'Agent';
  return ACTION_LABEL[action] ?? '对话';
}

/** 引用块：拼在用户输入之前进入 Agent 上下文，也在后续轮次的历史里原样保留。 */
export function composeQuoteBlock(quote: ChapterQuote): string {
  return (
    `用户引用了 第${quote.chapterNo}章，第${quote.startLine}行 ～ 第${quote.endLine}行的内容，` +
    `原始文本如下：\n\n\`\`\`\n${quote.text}\n\`\`\`\n\n`
  );
}

/** 草稿引用块：明确告知这是讨论草稿而非正文，避免模型当成稿件内容。 */
export function composeDraftBlock(draft: DraftQuote): string {
  return (
    `用户引用了「讨论草稿」《${draft.title}》，这是作者记录的想法/提纲，不是正文，` +
    `全文如下：\n\n\`\`\`\n${draft.text}\n\`\`\`\n\n`
  );
}

/** 多份草稿引用按引用顺序各拼一个块。 */
function composeDraftBlocks(drafts?: DraftQuote[]): string {
  return (drafts ?? []).map(composeDraftBlock).join('');
}

/** 自动提取兜底开关的 localStorage 键；值 'off' 表示关闭，默认开启。 */
const AUTO_EXTRACT_KEY = 'writers-studio.autoExtract';

export function autoExtractEnabled(): boolean {
  try {
    return localStorage.getItem(AUTO_EXTRACT_KEY) !== 'off';
  } catch {
    return true;
  }
}

/** 独立的设定提取：调用后端后刷新提案队列与设定集。
    每轮讨论结束后（自动提取）与章节定稿后（workspaceStore）两处调用。 */
export async function extractCodex(
  bookId: string,
  chapterId: string,
): Promise<CodexExtractResult> {
  const result = await api.extractCodex(bookId, chapterId);
  await useProposalStore.getState().loadBook(bookId);
  void useCodexStore.getState().loadBook(bookId);
  return result;
}

/** segment 合并卡：按 sessionId 找到目标卡（无则新建），把清单/分段事件合并进去。
    isFinal（终卡）定型该段为 ready 并可携带调整后的清单；流式预览置 generating。 */
function mergeSegmentCard(
  message: ChatMessage,
  payload: NonNullable<AgentStep['card']>,
  isFinal: boolean,
): ChatMessage {
  const cards = message.cards ?? [];
  const index = cards.findIndex(
    (card) =>
      card.kind === 'segment' && (!payload.sessionId || card.sessionId === payload.sessionId),
  );
  const base: GenerationCard =
    index >= 0
      ? cards[index]
      : {
          kind: 'segment',
          text: '',
          status: 'pending',
          sessionId: payload.sessionId ?? undefined,
          segments: [],
        };
  const plan = isFinal && payload.plan?.length ? payload.plan : base.plan;
  const segments = [...(base.segments ?? [])];
  if (payload.segmentIndex != null) {
    const position = segments.findIndex((segment) => segment.index === payload.segmentIndex);
    const next: SegmentSegmentState = {
      index: payload.segmentIndex,
      text: payload.text ?? '',
      status: isFinal ? 'ready' : 'generating',
      isTruncated: payload.isTruncated ?? undefined,
    };
    if (position >= 0) {
      // 已作废的段不被流式事件拉回 generating。
      const status =
        !isFinal && segments[position].status === 'discarded' ? 'discarded' : next.status;
      segments[position] = { ...segments[position], ...next, status };
    } else {
      segments.push(next);
    }
    segments.sort((a, b) => a.index - b.index);
  }
  const card: GenerationCard = {
    ...base,
    kind: 'segment',
    text: '',
    plan,
    segments,
    streaming: !isFinal,
    status: 'pending',
  };
  return {
    ...message,
    cards: index >= 0 ? cards.map((item, i) => (i === index ? card : item)) : [...cards, card],
  };
}

/** 把一步过程事件应用到消息上（纯函数，供批量刷新循环使用）。 */
function applyStep(message: ChatMessage, step: AgentStep): ChatMessage {
  // segment 合并卡：多轮共用同一 sessionId，清单与分段按事件增量合并。
  if (step.card?.kind === 'segment' && (step.kind === 'card_delta' || step.kind === 'card')) {
    return mergeSegmentCard(message, step.card, step.kind === 'card');
  }
  // 卡片正文流式预览：text 是截至目前累计的部分正文，原地替换最后一张
  // streaming 卡；尚未出现流式卡（或已定型）时新开一张。
  if (step.kind === 'card_delta' && step.card) {
    const cards = message.cards ?? [];
    const last = cards[cards.length - 1];
    if (last?.streaming && last.kind === step.card.kind) {
      return {
        ...message,
        cards: [...cards.slice(0, -1), { ...last, text: step.card.text }],
      };
    }
    return {
      ...message,
      cards: [...cards, { ...step.card, status: 'pending' as const, streaming: true }],
    };
  }
  // 续写/改写提交卡：工具调用直接变成卡片，作者点确认才进正文。
  // 同类流式卡还在的话原地定型，避免「半截卡 + 全卡」重复展示。
  if (step.kind === 'card' && step.card) {
    const cards = message.cards ?? [];
    const last = cards[cards.length - 1];
    if (last?.streaming && last.kind === step.card.kind) {
      return {
        ...message,
        cards: [...cards.slice(0, -1), { ...step.card, status: 'pending' as const }],
      };
    }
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
    // 同一轮思考原地替换：滑动窗口文本滚动、活性指示跟进、状态保持进行中。
    const last = steps[steps.length - 1];
    if (last?.kind === 'thinking') {
      return {
        ...message,
        steps: [
          ...steps.slice(0, -1),
          {
            ...last,
            detail: step.detail ?? last.detail,
            thinkingTotalChars: step.thinkingTotalChars ?? last.thinkingTotalChars,
            thinkingElapsedMs: step.thinkingElapsedMs ?? last.thinkingElapsedMs,
            running: true,
          },
        ],
      };
    }
    return {
      ...message,
      steps: [
        ...steps,
        {
          kind: 'thinking',
          label: step.label,
          detail: step.detail ?? undefined,
          thinkingTotalChars: step.thinkingTotalChars ?? undefined,
          thinkingElapsedMs: step.thinkingElapsedMs ?? undefined,
          running: true,
        },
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
  replaceLines,
  replaceContent,
}: {
  book: Book | null;
  chapter: Chapter | null;
  chapterContent: string;
  selection: string;
  onInsert: (text: string) => void;
  replaceText: (anchor: string, text: string) => void;
  replaceLines: (startLine: number, endLine: number, text: string) => void;
  replaceContent: (text: string) => void;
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
  // ref 只在 effect 里同步（渲染期写 ref 会打断 React Compiler 的优化假设）。
  useEffect(() => {
    messagesRef.current = messages;
  });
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

  /** 找到消息里的 segment 合并卡。 */
  const segmentCardOf = useCallback((messageId: string): GenerationCard | null => {
    const message = messagesRef.current.find((item) => item.id === messageId);
    return message?.cards?.find((item) => item.kind === 'segment') ?? null;
  }, []);

  /** 这条助手消息之前最近一条用户消息（含引用块），作为写段轮的唯一历史。 */
  const originalUserTurn = useCallback((messageId: string): ChatTurn[] => {
    const list = messagesRef.current;
    const position = list.findIndex((item) => item.id === messageId);
    for (let index = position - 1; index >= 0; index -= 1) {
      const message = list[index];
      if (message.role !== 'user') continue;
      const content =
        composeDraftBlocks((message.draftQuotes ?? []).filter((draft) => draft.text.trim())) +
        (message.quote ? composeQuoteBlock(message.quote) : '') +
        message.content;
      if (content.trim()) return [{ role: 'user', content }];
    }
    return [];
  }, []);

  /** 分段接力收尾：定型卡片与思考行；中断留下的 generating 段按有无文本
      归为 ready（保留可插入/重写）或 discarded。 */
  const finalizeSegmentMessage = useCallback((assistantId: string, exhausted: boolean) => {
    generationRef.current = null;
    setIsStreaming(false);
    flushStreamBuffer();
    setMessages((prev) =>
      prev.map((message) =>
        message.id === assistantId
          ? {
              ...message,
              streaming: false,
              exhausted: message.exhausted || exhausted,
              steps: message.steps?.map((step) =>
                step.kind === 'thinking' ? { ...step, running: false } : step,
              ),
              cards: message.cards?.map((card) => {
                const next = card.streaming ? { ...card, streaming: false } : card;
                if (next.kind === 'segment' && next.segments) {
                  return {
                    ...next,
                    segments: next.segments.map((segment) => {
                      if (segment.status !== 'generating') return segment;
                      return segment.text.trim()
                        ? { ...segment, status: 'ready' }
                        : { ...segment, status: 'discarded' };
                    }),
                  };
                }
                return next;
              }),
            }
          : message,
      ),
    );
  }, [flushStreamBuffer]);

  /** 偷懒模式分段接力：第一轮排段（或从给定 writeIndex 直接写段），之后每轮
      写一段自动续写，直到收尾段/取消/出错/无产出。所有轮次的卡片事件都合并
      到 assistantId 这一条消息上；中间轮不进对话历史（只保留最初的用户消息）。 */
  const runSegmentRounds = useCallback(
    async (opts: {
      assistantId: string;
      modelId?: string | null;
      thinkingEffort?: 'off' | 'low' | 'medium' | 'high' | null;
      /** 最初的用户消息（含引用块），写段轮作为唯一历史。 */
      history: ChatTurn[];
      /** 第一轮的任务指令（排段轮）；写段轮留空由后端按段序生成。 */
      prompt: string;
      session: SegmentSessionState;
    }) => {
      if (!book || !chapter) return;
      const { assistantId } = opts;
      setIsStreaming(true);
      let plan = [...opts.session.plan];
      const written = new Map<number, string>(
        opts.session.segments.map((segment) => [segment.index, segment.text]),
      );
      let sessionId = opts.session.sessionId ?? newId();
      let writeIndex = opts.session.writeIndex ?? null;
      let prompt = opts.prompt;
      let exhausted = false;
      // 最初的用户消息：send 流程里是本轮 prompt（此时还不叫历史），
      // 继续接力的流程里是历史里唯一那条。第一轮仍带完整历史，
      // 后续接力轮只带这一条。
      const originalTurn: ChatTurn[] = opts.prompt.trim()
        ? [{ role: 'user', content: opts.prompt }]
        : opts.history;
      let history = opts.history;
      // 轮次上限：排段 1 轮 + 每段 1 轮，余量兜模型调整清单。
      for (let rounds = 0; rounds < plan.length + 4; rounds += 1) {
        const generationId = newId();
        generationRef.current = generationId;
        const roundWriteIndex = writeIndex;
        let result: GenerationResult;
        try {
          result = await api.generateStream(
            generationId,
            {
              bookId: book.id,
              chapterId: chapter.id,
              modelId: opts.modelId ?? null,
              prompt,
              chapterContent,
              history,
              thinkingEffort: opts.thinkingEffort ?? null,
              action: 'lazy',
              segmentSession: {
                sessionId,
                plan,
                segments: [...written].map(([index, text]) => ({ index, text })),
                writeIndex: roundWriteIndex,
              },
            },
            (delta) => {
              queueStreamEvent(assistantId, { kind: 'delta', delta });
            },
            (step) => {
              // 流式预览的半截 JSON 里取不到 index 时用本轮 writeIndex 兜底。
              let payload = step;
              if (
                step.kind === 'card_delta' &&
                step.card?.kind === 'segment' &&
                step.card.segmentIndex == null &&
                roundWriteIndex != null
              ) {
                payload = { ...step, card: { ...step.card, segmentIndex: roundWriteIndex } };
              }
              queueStreamEvent(assistantId, { kind: 'step', step: payload });
              // 本地同步会话进度，供下一轮请求装配。
              if (step.kind === 'card' && step.card?.kind === 'segment') {
                if (step.card.sessionId) sessionId = step.card.sessionId;
                if (step.card.plan?.length) plan = [...step.card.plan];
                if (step.card.segmentIndex != null && step.card.text) {
                  written.set(step.card.segmentIndex, step.card.text);
                }
              }
            },
          );
        } catch (error) {
          const info = generationErrorInfo(error);
          frontendLog(
            'error',
            `[chat] 分段接力轮抛错 run=${generationId} code=${info.code} ${info.title}`,
          );
          finalizeSegmentMessage(assistantId, false);
          setMessages((prev) =>
            prev.map((message) =>
              message.id === assistantId
                ? {
                    ...message,
                    errorCode: info.code,
                    errorTitle: info.title,
                    errorText: info.message,
                  }
                : message,
            ),
          );
          return;
        }
        if (result.cancelled) return finalizeSegmentMessage(assistantId, exhausted);
        exhausted = result.exhausted;
        if (roundWriteIndex == null) {
          // 排段轮：拿到清单后从第一段开始接力；模型没给清单就停。
          if (!plan.length || exhausted) return finalizeSegmentMessage(assistantId, exhausted);
          writeIndex = plan[0].index;
        } else {
          if (!written.has(roundWriteIndex) || exhausted) {
            return finalizeSegmentMessage(assistantId, exhausted);
          }
          const position = plan.findIndex((item) => item.index === roundWriteIndex);
          if (position === -1 || position === plan.length - 1 || plan[position].isClosing) {
            return finalizeSegmentMessage(assistantId, exhausted);
          }
          writeIndex = plan[position + 1].index;
        }
        // 中间轮不进对话历史：只保留最初那条用户消息（含引用块）。
        prompt = '';
        history = originalTurn;
      }
      return finalizeSegmentMessage(assistantId, exhausted);
    },
    [book, chapter, chapterContent, queueStreamEvent, flushStreamBuffer, finalizeSegmentMessage],
  );

  const send = useCallback(
    async (
      prompt: string,
      modelId?: string | null,
      quote?: ChapterQuote | null,
      draftQuotes?: DraftQuote[] | null,
      thinkingEffort?: 'off' | 'low' | 'medium' | 'high' | null,
      action?: 'discuss' | 'daily' | 'lazy' | 'auto' | null,
    ) => {
      if (!book || !chapter || isStreaming) return;
      const trimmed = prompt.trim();
      const writing = action === 'daily' || action === 'lazy' || action === 'auto';
      if (
        !trimmed &&
        !writing &&
        !(quote && quote.text.trim()) &&
        !(draftQuotes && draftQuotes.some((draft) => draft.text.trim()))
      )
        return;

      const assistantId = newId();
      const generationId = newId();

      // 用户气泡显示输入内容；写作模式留空发送时显示档位名，纯引用发送显示「讨论」。
      const label =
        trimmed ||
        (action === 'daily' ? '日常' : action === 'lazy' ? '偷懒' : action === 'auto' ? '全能' : '讨论');
      // 引用块与草稿块只进 Agent 上下文（本轮 prompt 与后续轮次的历史），
      // 气泡正文保持用户原文，引用以徽标形式单独展示。
      const quotedPrompt =
        composeDraftBlocks(draftQuotes ?? undefined) +
        (quote ? composeQuoteBlock(quote) : '') +
        trimmed;
      // 被否决的提交卡进历史：让模型知道这段内容作者没有采纳，不要原样重提。
      // 历史不做前端截断：条数限制会与模型上下文窗口脱节，超窗裁剪统一由
      // 后端 fit_context 按模型 context_window 的 80% 预算处理。
      const history: ChatTurn[] = messagesRef.current
        .filter((message) => !message.errorText && !message.streaming)
        .map((message) => {
          const rejected = (message.cards ?? [])
            .filter((card) => card.status === 'discarded' && card.text.trim())
            .map((card) => {
              const kind = card.kind === 'rewrite' ? '改写卡' : '续写卡';
              return `【被否决的${kind}】（作者未采纳，不要原样重复提交）\n${card.text.trim()}`;
            })
            .join('\n\n');
          const base =
            composeDraftBlocks(
              (message.draftQuotes ?? []).filter((draft) => draft.text.trim()),
            ) +
            (message.quote ? composeQuoteBlock(message.quote) : '') +
            message.content;
          return {
            role: message.role,
            content: rejected ? `${base}\n\n${rejected}` : base,
          };
        });

      setMessages((prev) => [
        ...prev,
        {
          id: newId(),
          role: 'user',
          content: label,
          quote: quote ?? undefined,
          draftQuotes: draftQuotes?.length ? draftQuotes : undefined,
        },
        {
          id: assistantId,
          role: 'assistant',
          content: '',
          streaming: true,
          steps: [],
        },
      ]);
      setIsStreaming(true);
      generationRef.current = generationId;
      frontendLog(
        'info',
        `[chat] 前端发送 run=${generationId} prompt=${quotedPrompt.length}字 ` +
          `quote=${quote ? '有' : '无'} draftQuotes=${draftQuotes?.length ?? 0} history=${history.length}`,
      );

      // 偷懒模式：分段接力——第一轮排段，之后前端自动逐段接力；所有轮次的
      // 卡片合并到同一条助手消息上，中间轮不进对话历史。无提案工具，不兜底提取。
      if (action === 'lazy') {
        await runSegmentRounds({
          assistantId,
          modelId,
          thinkingEffort,
          history,
          prompt: quotedPrompt,
          session: { sessionId: newId(), plan: [], segments: [], writeIndex: null },
        });
        return;
      }
      let firstDelta = true;

      // 讨论模式走流式 react 工具循环：只读检索工具 + 正文工具 + 改写卡，
      // 作者要求润色/改写引用片段时由 Agent 提交改写卡。
      try {
        const result = await api.generateStream(
          generationId,
          {
            bookId: book.id,
            chapterId: chapter.id,
            modelId: modelId ?? null,
            prompt: quotedPrompt,
            chapterContent,
            history,
            thinkingEffort: thinkingEffort ?? null,
            action: action ?? null,
          },
          (delta) => {
            if (firstDelta) {
              firstDelta = false;
              frontendLog('info', `[chat] 收到首个正文增量 run=${generationId}`);
            }
            queueStreamEvent(assistantId, { kind: 'delta', delta });
          },
          (step) => {
            queueStreamEvent(assistantId, { kind: 'step', step });
          },
        );
        frontendLog(
          'info',
          `[chat] generateStream 已返回 run=${generationId} content=${result.content.length}字 ` +
            `cancelled=${result.cancelled} exhausted=${result.exhausted} elapsed=${result.elapsedMs}ms`,
        );
        // 流结束先清空缓冲：最终回写要基于完整累计内容。
        flushStreamBuffer();
        setMessages((prev) =>
          prev.map((message) => {
            if (message.id !== assistantId) return message;
            // 改写正文通过卡片工具提交（ai://step 的 card 事件）。流式增量已
            // 累计在气泡里：结束时不能回写成 result.content——react 循环里它
            // 只是最后一轮的正文，仅在没收到任何增量时用 result 兜底。
            return {
              ...message,
              content: message.content || result.content,
              // 流结束：思考步骤全部收尾。
              steps: message.steps?.map((item) =>
                item.kind === 'thinking' ? { ...item, running: false } : item,
              ),
              // 流结束：流式卡片全部定型（终卡事件已就位；异常中断时保留
              // 部分正文但恢复按钮，作者可确认或丢弃）。
              cards: message.cards?.map((card) =>
                card.streaming ? { ...card, streaming: false } : card,
              ),
              streaming: false,
              cancelled: result.cancelled,
              exhausted: result.exhausted || message.exhausted,
              model: result.model,
              completionTokens: result.completionTokens,
            };
          }),
        );
        // 轮次结束后兜底提取设定：开着自动提取先提取再刷新，关着直接刷新
        // （轮内没有提案工具，列表只可能因卡片确认而变化）。
        const refreshProposals = () => useProposalStore.getState().loadBook(book.id);
        if (autoExtractEnabled()) {
          void extractCodex(book.id, chapter.id).then(refreshProposals, refreshProposals);
        } else {
          void refreshProposals();
        }
      } catch (error) {
        // 出错路径同样先清缓冲，已生成内容完整保留后再挂错误信息。
        flushStreamBuffer();
        const info = generationErrorInfo(error);
        frontendLog(
          'error',
          `[chat] generateStream 抛错 run=${generationId} code=${info.code} ${info.title}: ${info.message}`,
        );
        setMessages((prev) =>
          prev.map((message) =>
            message.id === assistantId
              ? {
                  ...message,
                  streaming: false,
                  cards: message.cards?.map((card) =>
                    card.streaming ? { ...card, streaming: false } : card,
                  ),
                  errorCode: info.code,
                  errorTitle: info.title,
                  errorText: info.message,
                }
              : message,
          ),
        );
      } finally {
        frontendLog(
          'info',
          `[chat] 前端状态复位（isStreaming=false） run=${generationId} 首增量=${!firstDelta}`,
        );
        generationRef.current = null;
        setIsStreaming(false);
      }
    },
    [book, chapter, chapterContent, isStreaming, queueStreamEvent, flushStreamBuffer, runSegmentRounds],
  );

  const stop = useCallback(() => {
    const generationId = generationRef.current;
    if (!generationId) return;
    frontendLog('warn', `[chat] 用户点击停止 run=${generationId}`);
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

  /** 确认提交卡：续写追加到正文末尾；改写按卡的定位方式分流——整章覆盖、
      行号区间替换、锚点替换，锚点找不到退化追加。 */
  const confirmCard = useCallback(
    (messageId: string, cardIndex: number) => {
      const target = messagesRef.current.find(
        (message) => message.id === messageId,
      );
      const card = target?.cards?.[cardIndex];
      if (!card || card.status !== 'pending' || !card.text.trim()) return;
      if (card.kind === 'rewrite' && card.wholeChapter) {
        replaceContent(card.text);
      } else if (card.kind === 'rewrite' && (card.startLine ?? 0) >= 1) {
        replaceLines(card.startLine!, card.endLine ?? card.startLine!, card.text);
      } else {
        const anchor = card.kind === 'rewrite' ? card.anchor?.trim() || selection.trim() : '';
        if (anchor) {
          replaceText(anchor, card.text);
        } else {
          onInsert(card.text);
        }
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
    [onInsert, replaceText, replaceLines, replaceContent, selection],
  );

  /** 丢弃提交卡：卡片保留在消息里标记为已否决（灰显），
      并在下一轮上下文里以「被否决」身份出现，避免模型原样重提。 */
  const discardCard = useCallback((messageId: string, cardIndex: number) => {
    setMessages((prev) =>
      prev.map((message) =>
        message.id !== messageId
          ? message
          : {
              ...message,
              cards: message.cards?.map((item, index) =>
                index === cardIndex ? { ...item, status: 'discarded' as const } : item,
              ),
            },
      ),
    );
  }, []);

  // ---------- 偷懒模式分段卡 ----------

  /** 卡片写段进度：下一段 = 清单里第一个没有 ready/inserted 段的项。 */
  const nextPlanIndex = (card: GenerationCard): number | null => {
    const plan = card.plan ?? [];
    const done = new Set(
      (card.segments ?? [])
        .filter((segment) => segment.status === 'ready' || segment.status === 'inserted')
        .map((segment) => segment.index),
    );
    return plan.find((item) => !done.has(item.index))?.index ?? null;
  };

  /** 从卡片现状拼装分段会话状态（只保留 ready/inserted 的段文本）。 */
  const sessionFromCard = (
    card: GenerationCard,
    writeIndex: number | null,
    keptBelow?: number,
  ): SegmentSessionState => ({
    sessionId: card.sessionId ?? newId(),
    plan: card.plan ?? [],
    segments: (card.segments ?? [])
      .filter(
        (segment) =>
          (keptBelow == null || segment.index <= keptBelow) &&
          (segment.status === 'ready' || segment.status === 'inserted'),
      )
      .map((segment) => ({ index: segment.index, text: segment.text })),
    writeIndex,
  });

  const setSegmentCard = (
    messageId: string,
    updater: (card: GenerationCard) => GenerationCard,
  ) => {
    setMessages((prev) =>
      prev.map((message) =>
        message.id !== messageId
          ? message
          : {
              ...message,
              cards: message.cards?.map((item) =>
                item.kind === 'segment' ? updater(item) : item,
              ),
            },
      ),
    );
  };

  /** 继续分段接力：从清单里第一个未写出的段接着写（「继续」按钮）。 */
  const continueSegment = useCallback(
    (
      messageId: string,
      modelId?: string | null,
      thinkingEffort?: 'off' | 'low' | 'medium' | 'high' | null,
    ) => {
      if (isStreaming) return;
      const card = segmentCardOf(messageId);
      const next = card ? nextPlanIndex(card) : null;
      if (!card || next == null) return;
      setMessages((prev) =>
        prev.map((message) =>
          message.id !== messageId
            ? message
            : {
                ...message,
                streaming: true,
                errorText: undefined,
                errorCode: undefined,
                errorTitle: undefined,
              },
        ),
      );
      void runSegmentRounds({
        assistantId: messageId,
        modelId,
        thinkingEffort,
        history: originalUserTurn(messageId),
        prompt: '',
        session: sessionFromCard(card, next),
      });
    },
    [isStreaming, runSegmentRounds, segmentCardOf, originalUserTurn],
  );

  /** 丢弃某段：该段及之后的已生成段全部作废，不自动重写（「继续」从该段重启）。 */
  const discardSegment = useCallback((messageId: string, index: number) => {
    setSegmentCard(messageId, (item) => ({
      ...item,
      segments: item.segments?.map((segment) =>
        segment.index >= index &&
        (segment.status === 'ready' || segment.status === 'generating')
          ? { ...segment, status: 'discarded' }
          : segment,
      ),
    }));
  }, []);

  /** 插入分段：单段（顺序解锁——前序段必须都已插入）或全部已生成段按序
      追加到正文末尾。 */
  const insertSegment = useCallback(
    (messageId: string, index: number | null) => {
      const card = segmentCardOf(messageId);
      if (!card) return;
      const segments = card.segments ?? [];
      const inserted = new Set(
        segments.filter((segment) => segment.status === 'inserted').map((segment) => segment.index),
      );
      const targets =
        index == null
          ? segments.filter((segment) => segment.status === 'ready')
          : segments.filter(
              (segment) =>
                segment.index === index &&
                segment.status === 'ready' &&
                // 顺序解锁：更小的段序号必须都已插入
                segments.every(
                  (prior) => prior.index >= index || inserted.has(prior.index),
                ),
            );
      if (!targets.length) return;
      const text = targets
        .slice()
        .sort((a, b) => a.index - b.index)
        .map((segment) => segment.text)
        .join('\n\n');
      onInsert(text);
      const targetIndexes = new Set(targets.map((segment) => segment.index));
      setSegmentCard(messageId, (item) => ({
        ...item,
        segments: item.segments?.map((segment) =>
          targetIndexes.has(segment.index) ? { ...segment, status: 'inserted' } : segment,
        ),
      }));
    },
    [onInsert, segmentCardOf],
  );

  return {
    messages,
    isStreaming,
    send,
    stop,
    confirmCard,
    discardCard,
    continueSegment,
    discardSegment,
    insertSegment,
    startNewConversation,
  };
}
