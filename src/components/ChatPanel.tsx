import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type CSSProperties } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { Markdown } from '@astryxdesign/core/Markdown';
import { Banner } from '@astryxdesign/core/Banner';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import {
  ChatComposer,
  ChatComposerInput,
  ChatLayout,
  ChatMessage,
  ChatMessageBubble,
  ChatMessageList,
  ChatToolCalls,
  type ChatComposerTrigger,
} from '@astryxdesign/core/Chat';
import {
  DropdownMenu,
  DropdownMenuGroup,
  DropdownMenuItem,
} from '@astryxdesign/core/DropdownMenu';
import {
  createStaticSource,
  TypeaheadItem,
  type SearchableItem,
} from '@astryxdesign/core/Typeahead';
import {
  BookOpenIcon,
  ChatBubbleLeftRightIcon,
  CheckIcon,
  ClipboardDocumentCheckIcon,
  ClipboardDocumentIcon,
  CpuChipIcon,
  LightBulbIcon,
  LinkIcon,
  PencilSquareIcon,
  SparklesIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import type { Book, Chapter, ProviderWithModels } from '../api/types';
import { api } from '../api/client';
import { useEditorStore, countWords } from '../stores/editorStore';
import type { ChapterQuote, DraftQuote } from '../stores/editorStore';
import { draftLabel, useDraftStore } from '../stores/draftStore';
import { useUiStore } from '../stores/uiStore';
import { useProposalStore } from '../stores/proposalStore';
import { useProseRunStore } from '../stores/proseRunStore';
import { normalizeMarkdown } from '../lib/markdownText';
import {
  messageActionLabel,
  useChat,
  autoExtractEnabled,
  type ChatMessage as ChatMessageModel,
  type ChatStep,
} from '../hooks/useChat';
import { GenerationCardView } from './GenerationCardView';
import { SegmentCardView } from './SegmentCardView';
import { ProseRunView } from './ProseRunView';
import { useToast } from '@astryxdesign/core/Toast';

/* composer 模式：讨论走 Agent（改写卡在讨论里提交）；日常/偷懒/全能三个
   写作模式直接启动对应档位的流水线，不经过 Agent（ADR 0007）。
   模式选择持久化到 localStorage，重进工作台保持上次的档位。 */
type ComposerMode = 'discuss' | 'daily' | 'lazy' | 'auto';

const COMPOSER_MODES: { value: ComposerMode; label: string }[] = [
  { value: 'discuss', label: '讨论' },
  { value: 'daily', label: '日常' },
  { value: 'lazy', label: '偷懒' },
  { value: 'auto', label: '全能' },
];

/* 模式选择的持久化键。 */
const COMPOSER_MODE_KEY = 'writers-studio.composerMode';

/* 自动提取兜底开关的持久化键；与 useChat 的读取保持一致。 */
const AUTO_EXTRACT_KEY = 'writers-studio.autoExtract';

/* 思考档位：off=关闭思考，low/medium/high 映射 reasoning_effort + GLM thinking 开关；
   null = 跟随模型默认（不下发参数）。localStorage 持久化，随每次发送传递。 */
type ThinkingEffort = 'off' | 'low' | 'medium' | 'high';
const THINKING_EFFORT_KEY = 'writers-studio.thinkingEffort';
const THINKING_EFFORTS: { value: ThinkingEffort; label: string }[] = [
  { value: 'off', label: '关闭思考' },
  { value: 'low', label: '低' },
  { value: 'medium', label: '中' },
  { value: 'high', label: '高' },
];

/* composer 外壳圆角：对齐项目卡片（Card）的 --radius-container，
   与正文区其他卡片保持一致。 */
const COMPOSER_RADIUS = { '--_chat-composer-radius': 'var(--radius-container)' } as CSSProperties;
/* 输入框高度：默认单行 22px 的六倍。 */
const INPUT_MIN_HEIGHT = 132;

/** 过程条：思考与工具调用映射成 ChatToolCalls，多条折叠、点击展开。
    思考行单行滚动最新片段，展开看全文；工具行「动词：目标」拆开展示。
    折叠摘要按动作聚合计数：「查询设定集 ×3 · 提交提案 ×5」。 */
function AgentStepsBar({ steps }: { steps: ChatStep[] }) {
  const calls = steps.map((step, index) => {
    if (step.kind === 'thinking') {
      const detail = step.detail?.trim();
      // 呈现：「思考 · xx秒 · xxk 丨 滚动片段」——不给 running 状态（去掉
      // spinner loading 动画），活性由秒数与字数跳动表达；展开看全文不变。
      const seconds =
        step.thinkingElapsedMs != null ? Math.round(step.thinkingElapsedMs / 1000) : null;
      const header =
        seconds != null
          ? `思考 · ${seconds}秒 · ${formatThinkingChars(step.thinkingTotalChars ?? 0)}`
          : step.label;
      const preview = detail ? thinkingPreview(detail, 48) : undefined;
      return {
        key: `${index}-thinking`,
        name: preview ? `${header} 丨 ${preview}` : header,
        countKey: step.label,
        status: step.running ? ('running' as const) : ('complete' as const),
        resultDetail: detail ? <Markdown density="compact">{normalizeMarkdown(detail)}</Markdown> : undefined,
      };
    }
    const [name, ...rest] = step.label.split('：');
    return {
      key: `${index}-${step.label}`,
      name,
      target: rest.join('：') || undefined,
      status: step.failed ? ('error' as const) : ('complete' as const),
      errorMessage: step.failed ? step.detail : undefined,
      countKey: name,
    };
  });
  const running = steps.some((step) => step.kind === 'thinking' && step.running);
  const summary = summarizeSteps(calls, running);
  return (
    <ChatToolCalls className="chat-agent-steps" calls={calls} label={summary} />
  );
}

/** 折叠摘要：按 countKey 聚合计数（思考行不计入滚动片段），有动作在跑时以最新一条结尾。 */
function summarizeSteps(
  calls: { name: string; countKey: string; target?: string; status: string }[],
  running: boolean,
): string | undefined {
  if (calls.length <= 1) {
    return undefined;
  }
  const counts = new Map<string, number>();
  for (const call of calls) {
    // running 的那条不计数，循环外以「xx…」结尾表达进行中。
    if (call.status === 'running') {
      continue;
    }
    counts.set(call.countKey, (counts.get(call.countKey) ?? 0) + 1);
  }
  const parts = [...counts.entries()].map(([name, count]) =>
    count > 1 ? `${name} ×${count}` : name,
  );
  if (running) {
    const current = calls.findLast((call) => call.status === 'running');
    if (current) {
      parts.push(`${current.countKey}…`);
    }
  }
  return parts.length > 0 ? parts.join(' · ') : undefined;
}

/** 思考字数格式化：≤300 显示原数，超过自动换算 k（如 0.5k、12.3k、100k）。 */
function formatThinkingChars(n: number): string {
  if (n <= 300) {
    return `${n}`;
  }
  const k = n / 1000;
  const fixed = k >= 100 ? k.toFixed(0) : k.toFixed(1);
  return `${fixed.endsWith('.0') ? fixed.slice(0, -2) : fixed}k`;
}

/** 思考滚动片段：取尾部，开头不加省略号，仅在发生截断（尾部折叠）时补 "..."。 */
function thinkingPreview(text: string, max: number): string {
  const compact = text.replace(/\s+/g, ' ');
  return compact.length <= max ? compact : `${compact.slice(-max)}...`;
}

/** 长粘贴转 token 的默认阈值（useChatPasteAsToken 的 default），超过则交给内置 token 流程。 */
const PASTE_TOKEN_THRESHOLD = 200;

/** 多行文本粘贴：显式插 <br>（与 Shift+Enter 同构），而不是含 \n 的纯文本节点。
    Chrome 会在后续编辑（继续打字/IME 上屏）把 \n 文本节点规范化成块级 <div>，
    而 ChatComposerInput 的 serialize 只认 <br>，<div> 会被拍平——气泡里换行就丢了。
    返回 true 表示本处理器已接管，内置粘贴流程不再执行。 */
function handleComposerPaste(
  event: ClipboardEvent<HTMLDivElement>,
  text: string,
): boolean {
  if (!text.includes('\n') || text.length > PASTE_TOKEN_THRESHOLD) {
    return false;
  }
  event.preventDefault();
  const editable = event.currentTarget;
  const selection = window.getSelection();
  const range = selection && selection.rangeCount > 0 ? selection.getRangeAt(0) : null;
  if (!range || !editable.contains(range.startContainer)) {
    // 选区异常时不接管，退回内置粘贴路径。
    return false;
  }
  range.deleteContents();
  const fragment = document.createDocumentFragment();
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const insertedNodes: Node[] = [];
  lines.forEach((line, index) => {
    if (index > 0) {
      const br = document.createElement('br');
      fragment.appendChild(br);
      insertedNodes.push(br);
    }
    if (line) {
      const textNode = document.createTextNode(line);
      fragment.appendChild(textNode);
      insertedNodes.push(textNode);
    }
  });
  range.insertNode(fragment);
  // 光标落进插入内容末尾（不是 editable 末尾——中间粘贴时两者不同）；
  // 落点是文本节点内部时，保证 IME 接着输入不出错。
  const lastInserted = lines.length > 0 ? insertedNodes[insertedNodes.length - 1] : null;
  if (lastInserted && lastInserted.nodeType === Node.TEXT_NODE) {
    range.setStart(lastInserted, lastInserted.nodeValue?.length ?? 0);
  } else if (lastInserted) {
    range.setStartAfter(lastInserted);
  }
  range.collapse(true);
  selection?.removeAllRanges();
  selection?.addRange(range);
  return true;
}

/** 引用徽标：composer 输入框上方与用户气泡里共用；带 onRemove 的仅是 composer 那份。
    正文引用用 BookOpenIcon + 默认 muted 底色，与草稿引用区分。 */
function QuoteChip({
  quote,
  onRemove,
}: {
  quote: ChapterQuote;
  onRemove?: () => void;
}) {
  return (
    <Stack className="quote-chip" direction="horizontal" gap={1} vAlign="center">
      <Icon icon={BookOpenIcon} size="xsm" color="inherit" />
      <Text type="supporting" color="inherit">
        引用 · 第{quote.chapterNo}章 第{quote.startLine}～{quote.endLine}行
      </Text>
      {onRemove ? (
        <Button
          label="移除引用"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="移除引用"
          /* sm 按钮自带 28px 最小高度会把徽标撑高，压到一行文字高与气泡徽标一致。 */
          style={{ height: '1lh', width: '1lh', minHeight: 0 }}
          icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
          onClick={onRemove}
        />
      ) : null}
    </Stack>
  );
}

/** 草稿引用徽标（ADR 0006）：与正文引用徽标同构；气泡里与 composer 里共用。
    草稿用 PencilSquareIcon + violet/orange 底色（与草稿编辑区同口径），与正文引用区分。 */
function DraftQuoteChip({
  draft,
  onRemove,
}: {
  draft: DraftQuote;
  onRemove?: () => void;
}) {
  return (
    <Stack className="quote-chip quote-chip--draft" direction="horizontal" gap={1} vAlign="center">
      <Icon icon={PencilSquareIcon} size="xsm" color="inherit" />
      <Text type="supporting" color="inherit">
        草稿 · {draft.title}
      </Text>
      {onRemove ? (
        <Button
          label="移除草稿引用"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="移除草稿引用"
          /* sm 按钮自带 28px 最小高度会把徽标撑高，压到一行文字高与气泡徽标一致。 */
          style={{ height: '1lh', width: '1lh', minHeight: 0 }}
          icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
          onClick={onRemove}
        />
      ) : null}
    </Stack>
  );
}

/** 消息气泡复制按钮：幽灵态图标按钮，复制原文，成功后短暂切换为对勾反馈。 */
function CopyMessageButton({ content }: { content: string }) {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timerRef.current), []);
  const copy = () => {
    navigator.clipboard.writeText(content).then(() => {
      setCopied(true);
      window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopied(false), 1500);
    });
  };
  const disabled = !content.trim();
  return (
    <Icon
      icon={copied ? ClipboardDocumentCheckIcon : ClipboardDocumentIcon}
      size="xsm"
      className="chat-copy-icon"
      label={copied ? '已复制' : '复制全文'}
      style={{ cursor: disabled ? 'default' : 'pointer' }}
      onClick={disabled ? undefined : copy}
    />
  );
}

/** 助手消息正文：过程条 + 气泡卡片 + 提交卡（segment 合并卡走 SegmentCardView）。
    码字动作的正文与卡片同文，气泡隐藏避免重复展示。 */
function AssistantBody({
  message,
  onConfirmCard,
  onDiscardCard,
  onContinue,
  onSegmentInsert,
  onSegmentDiscard,
  onSegmentContinue,
}: {
  message: ChatMessageModel;
  onConfirmCard: (messageId: string, cardIndex: number) => void;
  onDiscardCard: (messageId: string, cardIndex: number) => void;
  onContinue: () => void;
  onSegmentInsert: (messageId: string, index: number | null) => void;
  onSegmentDiscard: (messageId: string, index: number) => void;
  onSegmentContinue: (messageId: string) => void;
}) {
  const cards = message.cards ?? [];
  const duplicatedByCard = cards.some((card) => card.text === message.content);
  const showBubble =
    message.streaming ||
    Boolean(message.content && !duplicatedByCard);

  return (
    <Stack direction="vertical" gap={2}>
      {message.steps?.length ? <AgentStepsBar steps={message.steps} /> : null}

      {showBubble ? (
        message.content ? (
          // 气泡宽度走 app.css（.astryx-chat-message-bubble[data-sender='assistant']）：
          // 与过程条统一钳在 --chat-w，这里的 width prop 是内联样式会压过 CSS。
          <ChatMessageBubble>
            <Stack direction="vertical" gap={0.5}>
              <Markdown density="compact">
                {normalizeMarkdown(message.content)}
              </Markdown>
              <Stack direction="horizontal" hAlign="end">
                <CopyMessageButton content={message.content} />
              </Stack>
            </Stack>
          </ChatMessageBubble>
        ) : null
      ) : null}

      {message.cancelled ? (
        <Text type="supporting" color="secondary">
          已中断，保留已生成内容。
        </Text>
      ) : null}

      {/* 轮次耗尽：工具循环被截断，作者可一键继续。 */}
      {message.exhausted && !message.streaming ? (
        <Banner
          status="warning"
          collapsible={false}
          title="工具轮次已达上限，这条回复可能不完整"
          endContent={
            <Button label="点击继续" size="sm" variant="primary" onClick={onContinue} />
          }
        />
      ) : null}

      {message.errorText ? (
        <Stack className="chat-error" direction="vertical" gap={1}>
          <Text type="label">{message.errorTitle ?? '生成失败'}</Text>
          <Text type="supporting" color="secondary">
            {message.errorText}
          </Text>
        </Stack>
      ) : null}

      {cards.map((card, index) =>
        card.kind === 'segment' ? (
          <SegmentCardView
            key={`segment-${card.sessionId ?? index}`}
            card={card}
            messageStreaming={Boolean(message.streaming)}
            onInsert={(segmentIndex) => onSegmentInsert(message.id, segmentIndex)}
            onDiscard={(segmentIndex) => onSegmentDiscard(message.id, segmentIndex)}
            onContinue={() => onSegmentContinue(message.id)}
          />
        ) : (
          <GenerationCardView
            key={`${index}-${card.kind}`}
            card={card}
            onConfirm={() => onConfirmCard(message.id, index)}
            onDiscard={() => onDiscardCard(message.id, index)}
          />
        ),
      )}
    </Stack>
  );
}

export function ChatPanel({
  book,
  chapter,
}: {
  book: Book;
  chapter: Chapter | null;
}) {
  const chapterContent = useEditorStore((state) => state.content);
  const selection = useEditorStore((state) => state.selection);
  const quote = useEditorStore((state) => state.quote);
  const clearQuote = useEditorStore((state) => state.clearQuote);
  const draftQuotes = useEditorStore((state) => state.draftQuotes);
  const clearDraftQuote = useEditorStore((state) => state.clearDraftQuote);
  const quoteDraft = useEditorStore((state) => state.quoteDraft);
  const onInsert = useEditorStore((state) => state.insertText);
  const replaceText = useEditorStore((state) => state.replaceText);
  const replaceLines = useEditorStore((state) => state.replaceLines);
  const replaceContent = useEditorStore((state) => state.replaceContent);
  const {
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
  } = useChat({
    book,
    chapter,
    chapterContent,
    selection,
    onInsert,
    replaceText,
    replaceLines,
    replaceContent,
  });
  const [input, setInput] = useState('');
  // 当前章节的流水线运行（store 里按创建时间升序），消息列表末尾渲染过程卡。
  const chapterRuns = useProseRunStore((state) =>
    chapter ? state.runsByChapter[chapter.id] : undefined,
  );
  const [mode, setMode] = useState<ComposerMode>(() => {
    try {
      const raw = localStorage.getItem(COMPOSER_MODE_KEY);
      return COMPOSER_MODES.some((item) => item.value === raw)
        ? (raw as ComposerMode)
        : 'discuss';
    } catch {
      return 'discuss';
    }
  });
  const changeMode = (value: ComposerMode) => {
    setMode(value);
    try {
      localStorage.setItem(COMPOSER_MODE_KEY, value);
    } catch {
      // 存储失败不阻断交互
    }
  };
  // 提案「去查看」：跳回工作台，右侧副栏自动展开并切到「提案」。
  const navigate = useNavigate();
  const viewProposals = () => {
    const ui = useUiStore.getState();
    ui.setSideTab('proposals');
    ui.openList();
    navigate('/workbench');
  };
  // 待确认提案数实时来自提案 store：有提案就在 composer 上方挂常驻 Banner。
  // 订阅引用稳定的 proposals 数组、过滤放渲染里——selector 里 filter 每次返回
  // 新数组，会让 useSyncExternalStore 判定快照永远在变，触发无限重渲染。
  const proposals = useProposalStore((state) => state.proposals);
  const pendingProposalCount = proposals.filter(
    (proposal) => proposal.status === 'pending',
  ).length;
  // 提案数据随面板挂载即拉取：banner 不依赖「设定」页签是否打开过。
  // 与 ProposalSidePanel 的加载可能重复，两次全量拉取开销可接受。
  const loadBook = useProposalStore((state) => state.loadBook);
  useEffect(() => {
    void loadBook(book.id);
  }, [book.id, loadBook]);
  // 外部滚动容器：让 ChatLayout 切到 fixed-dock 模式，dock 悬浮在栏底而非贴在
  // 滚动容器边缘，composer 的阴影才能溢出栏边铺到底板（包含块由 .chat-side 的
  // transform 提供，见 app.css）。
  const listScrollRef = useRef<HTMLDivElement>(null);
  // 模型列表按供应商分组展示（供应商名做菜单分组标题）。
  const [providerGroups, setProviderGroups] = useState<ProviderWithModels[]>([]);
  const models = useMemo(
    () => providerGroups.flatMap((group) => group.models),
    [providerGroups],
  );
  const [modelId, setModelId] = useState<string | null>(null);
  const [thinkingEffort, setThinkingEffort] = useState<ThinkingEffort | null>(() => {
    try {
      const raw = localStorage.getItem(THINKING_EFFORT_KEY);
      return THINKING_EFFORTS.some((item) => item.value === raw)
        ? (raw as ThinkingEffort)
        : null;
    } catch {
      return null;
    }
  });
  const thinkingLabel =
    THINKING_EFFORTS.find((item) => item.value === thinkingEffort)?.label ?? '默认';
  const changeThinkingEffort = (value: ThinkingEffort | null) => {
    setThinkingEffort(value);
    try {
      if (value) localStorage.setItem(THINKING_EFFORT_KEY, value);
      else localStorage.removeItem(THINKING_EFFORT_KEY);
    } catch {
      // 存储失败不阻断交互
    }
  };
  // 回复后自动提取兜底：默认开，写 localStorage，与 useChat 的读取保持一致。
  const [autoExtract, setAutoExtract] = useState(() => autoExtractEnabled());
  const toggleAutoExtract = () => {
    const next = !autoExtract;
    setAutoExtract(next);
    try {
      localStorage.setItem(AUTO_EXTRACT_KEY, next ? 'on' : 'off');
    } catch {
      // 存储失败不阻断交互
    }
  };

  // 供应商与模型列表来自设置页的配置；面板常驻挂载，但可能在任意路由下重挂载
  // （热更新、删书重建等），因此挂载即拉取，路由切换时重拉以跟上配置变化。
  const location = useLocation();
  useEffect(() => {
    let alive = true;
    void api.listProviders().then((groups) => {
      if (alive) setProviderGroups(groups);
    });
    return () => {
      alive = false;
    };
  }, [location.pathname]);

  const activeModel = models.find((model) => model.id === modelId) ?? null;

  // 草稿列表跟随书加载（ADR 0006）：引用按钮与 @ 触发共用这份数据；
  // 与草稿页共用同一个 store，同一本书只拉一次。
  const drafts = useDraftStore((state) => state.drafts);
  useEffect(() => {
    void useDraftStore.getState().open(book.id);
  }, [book.id]);
  // 空草稿没有可引用的正文，不出现在引用入口里。
  const quotableDrafts = useMemo(
    () => drafts.filter((draft) => draft.content.trim().length > 0),
    [drafts],
  );
  const draftQuoteSource = useMemo(
    () =>
      createStaticSource(
        quotableDrafts.map((draft) => ({
          id: draft.id,
          label: draftLabel(draft.title),
          auxiliaryData: { text: draft.content },
        })),
      ),
    [quotableDrafts],
  );
  // 输入 @ 唤起草稿 typeahead：上下选择、回车确认，选中即登记为草稿引用
  // （徽标挂在输入框上方），返回空串把 @查询文本从输入框里抹掉。
  const draftQuoteTrigger: ChatComposerTrigger = {
    character: '@',
    searchSource: draftQuoteSource,
    renderItem: (item: SearchableItem) => (
      <TypeaheadItem
        item={item}
        description={`${countWords((item.auxiliaryData as { text: string }).text)} 字`}
      />
    ),
    onSelect: (item: SearchableItem) => {
      quoteDraft({
        id: item.id,
        title: item.label,
        text: (item.auxiliaryData as { text: string }).text,
      });
      return '';
    },
  };

  // 「和 Agent 讨论」桥（ADR 0006）：草稿页发起，这里消费——能发就直接发一轮
  // 纯草稿讨论；正在生成或没有章节时 toast 说明并放弃，请求置空只处理一次。
  const showToast = useToast();
  const draftDiscussRequest = useUiStore((state) => state.draftDiscussRequest);
  const clearDraftDiscuss = useUiStore((state) => state.clearDraftDiscuss);
  useEffect(() => {
    if (!draftDiscussRequest) return;
    clearDraftDiscuss();
    if (!chapter) {
      showToast({ body: '先在正文区新建一章，再和 Agent 讨论草稿', type: 'error', uniqueID: 'draft-discuss' });
      return;
    }
    if (isStreaming) {
      showToast({ body: '正在生成中，等这轮结束后再讨论草稿', type: 'error', uniqueID: 'draft-discuss' });
      return;
    }
    void send(
      '',
      modelId,
      null,
      [
        {
          draftId: draftDiscussRequest.draftId,
          title: draftDiscussRequest.title,
          text: draftDiscussRequest.text,
        },
      ],
      thinkingEffort,
    );
  }, [
    draftDiscussRequest,
    chapter,
    isStreaming,
    modelId,
    thinkingEffort,
    send,
    clearDraftDiscuss,
    showToast,
  ]);

  // 三个写作模式：走与讨论同一个 Agent（全能能力集），差异留给后续迭代。
  // 三档当前行为一致：由 Agent 决定检索、续写/改写与设定提案，正文经提交卡确认入稿。
  /* 写作三档与讨论走同一个 Agent：正文引用、草稿引用随消息一起发给模型。 */
  const startWriting = (
    tier: 'daily' | 'lazy' | 'auto',
    intent: string,
    quote: ChapterQuote | null,
    draftQuotes: DraftQuote[],
  ) => {
    if (!chapter) {
      showToast({ body: '先在正文区新建一章，再启动写作', type: 'error', uniqueID: 'prose-start' });
      return;
    }
    if (isStreaming) {
      showToast({ body: 'Agent 还在回复，等这轮结束后再启动写作', type: 'error', uniqueID: 'prose-start' });
      return;
    }
    void send(intent, modelId, quote, draftQuotes, thinkingEffort, tier);
  };

  const emptyState = !chapter ? (
    <Stack direction="vertical" gap={2} hAlign="center" vAlign="center">
      <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
      <Text type="supporting" color="secondary">
        这本书还没有章节
        <br />
        先在正文区新建一章，再让 Agent 接着写。
      </Text>
    </Stack>
  ) : (
    <Stack direction="vertical" gap={2} hAlign="center" vAlign="center">
      <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
      <Text type="supporting" color="secondary">
        正在写《{book.title}》第 {chapter.orderIndex + 1} 章
        <br />
        可以让 Agent 续写、查一致性，或直接提问。
      </Text>
    </Stack>
  );

  return (
    <div ref={listScrollRef} className="chat-scroll">
      <ChatLayout
        density="compact"
        scrollRef={listScrollRef}
        composer={
          <Stack direction="vertical">
            {/* 待确认提案常驻入口：浮在 composer 上方，确认完自动消失。 */}
            {pendingProposalCount > 0 ? (
              <Stack paddingInline={2} paddingBlockEnd={1}>
                <Banner
                  status="info"
                  collapsible={false}
                  title={`有 ${pendingProposalCount} 条设定提案待确认`}
                  endContent={
                    <Button
                      label="去查看"
                      size="sm"
                      variant="primary"
                      onClick={viewProposals}
                    />
                  }
                />
              </Stack>
            ) : null}
            <ChatComposer
            density="compact"
            style={COMPOSER_RADIUS}
            input={
              <Stack direction="vertical" gap={1}>
                {/* 引用徽标挂在输入框上方，横排放不下自动换行；移除后本轮发送不再携带引用。 */}
                {quote || draftQuotes.length > 0 ? (
                  <Stack direction="horizontal" gap={1} vAlign="center" wrap="wrap">
                    {quote ? <QuoteChip quote={quote} onRemove={clearQuote} /> : null}
                    {draftQuotes.map((draft) => (
                      <DraftQuoteChip
                        key={draft.draftId}
                        draft={draft}
                        onRemove={() => clearDraftQuote(draft.draftId)}
                      />
                    ))}
                  </Stack>
                ) : null}
                <ChatComposerInput
                  style={{ minHeight: INPUT_MIN_HEIGHT }}
                  onPaste={handleComposerPaste}
                  triggers={[draftQuoteTrigger]}
                />
              </Stack>
            }
            value={input}
            onChange={setInput}
            placeholder={
              !chapter
                ? '先新建一章'
                : mode === 'discuss'
                  ? '问点什么，或直接说你想怎么写…'
                  : '说说这一章的要求，也可以留空直接发送；Agent 会查设定、续写并在提交卡里给你确认'
            }
            isDisabled={!chapter}
            isStopShown={isStreaming}
            onStop={stop}
            onSubmit={(value) => {
              const prompt = value.trim();
              const hasQuote = (quote && quote.text.trim()) || draftQuotes.some((draft) => draft.text.trim());
              // 讨论模式：必须有输入或引用；三个写作模式的输入是「本章的要求」，可以为空。
              if (!prompt && mode === 'discuss' && !hasQuote) return;
              setInput('');
              // 发送后清空输入框和引用徽标；引用内容已随消息发出。
              clearQuote();
              clearDraftQuote();
              if (mode !== 'discuss') {
                startWriting(mode, prompt, quote, draftQuotes);
                return;
              }
              void send(prompt, modelId, quote, draftQuotes, thinkingEffort);
            }}
            headerActions={
              <Button
                label="新会话"
                size="sm"
                variant="ghost"
                isDisabled={!chapter || isStreaming}
                tooltip="归档当前对话并清空上下文，开始新一轮"
                onClick={startNewConversation}
              />
            }
            headerContext={
              <SegmentedControl
                size="sm"
                value={mode}
                onChange={(value) => changeMode(value as ComposerMode)}
                label="对话模式">
                {COMPOSER_MODES.map((item) => (
                  <SegmentedControlItem
                    key={item.value}
                    value={item.value}
                    label={item.label}
                  />
                ))}
              </SegmentedControl>
            }
            footerActions={
              <>
                {/* 引用草稿：弹出本书草稿列表，点选即挂引用徽标，挂在抽取按钮左边。 */}
                <DropdownMenu
                  button={{
                    label: '引用草稿',
                    isIconOnly: true,
                    variant: 'ghost',
                    size: 'sm',
                    tooltip: '引用一份草稿，随下一条消息发给 AI',
                    icon: <Icon icon={LinkIcon} size="sm" color="inherit" />,
                  }}
                  hasChevron={false}
                  placement="above"
                  menuWidth={240}
                  menuMaxHeight={320}
                  items={
                    quotableDrafts.length > 0
                      ? quotableDrafts.map((draft) => ({
                          id: draft.id,
                          label: draftLabel(draft.title),
                          description: `${countWords(draft.content)} 字`,
                          onClick: () =>
                            quoteDraft({
                              id: draft.id,
                              title: draftLabel(draft.title),
                              text: draft.content,
                            }),
                        }))
                      : [{ label: '还没有可引用的草稿', isDisabled: true }]
                  }
                />
                <Button
                  label="自动提取设定"
                  isIconOnly
                  size="sm"
                  variant={autoExtract ? 'primary' : 'ghost'}
                  tooltip={
                    autoExtract
                      ? '回复后自动提取设定：已开启'
                      : '回复后自动提取设定：已关闭'
                  }
                  icon={<Icon icon={SparklesIcon} size="sm" color="inherit" />}
                  onClick={toggleAutoExtract}
                />
                <DropdownMenu
                  button={{
                    label: `思考：${thinkingLabel}`,
                    variant: 'ghost',
                    size: 'sm',
                    icon: <Icon icon={LightBulbIcon} size="sm" />,
                    children: `思考：${thinkingLabel}`,
                  }}
                  menuWidth={160}
                  placement="above">
                  <DropdownMenuItem
                    label="默认（跟随模型）"
                    endContent={
                      thinkingEffort === null ? (
                        <Icon icon={CheckIcon} size="xsm" color="inherit" />
                      ) : undefined
                    }
                    onClick={() => changeThinkingEffort(null)}
                  />
                  {THINKING_EFFORTS.map((item) => (
                    <DropdownMenuItem
                      key={item.value}
                      label={item.label}
                      endContent={
                        thinkingEffort === item.value ? (
                          <Icon icon={CheckIcon} size="xsm" color="inherit" />
                        ) : undefined
                      }
                      onClick={() => changeThinkingEffort(item.value)}
                    />
                  ))}
                </DropdownMenu>
                {models.length > 0 ? (
                  <DropdownMenu
                    button={{
                      label: activeModel?.displayName ?? '默认模型',
                      variant: 'ghost',
                      size: 'sm',
                      icon: <Icon icon={CpuChipIcon} size="sm" />,
                      children: activeModel?.displayName ?? '默认模型',
                    }}
                    menuWidth={220}
                    menuMaxHeight={320}
                    placement="above">
                    {providerGroups
                      .filter((group) => group.models.length > 0)
                      .map((group) => (
                        <DropdownMenuGroup
                          key={group.provider.id}
                          title={group.provider.name}>
                          {group.models.map((model) => (
                            <DropdownMenuItem
                              key={model.id}
                              label={model.displayName}
                              endContent={
                                model.id === modelId ? (
                                  <Icon icon={CheckIcon} size="xsm" color="inherit" />
                                ) : undefined
                              }
                              onClick={() => setModelId(model.id)}
                            />
                          ))}
                        </DropdownMenuGroup>
                      ))}
                  </DropdownMenu>
                ) : null}
              </>
            }
          />
          </Stack>
        }>
        <ChatMessageList
          density="compact"
          isStreaming={isStreaming}
          emptyState={emptyState}>
          {messages.map((message) =>
            message.role === 'user' ? (
              <ChatMessage key={message.id} sender="user">
                {/* 宽度钳制与底色区分走 app.css（astryx-chat-message-bubble[data-sender='user']）：
                    width prop 会把 max-width 归零并定宽，不适合做「内容自适应 + px 上限」。 */}
                <ChatMessageBubble>
                  <Stack direction="vertical" gap={1}>
                    {message.quote || (message.draftQuotes?.length ?? 0) > 0 ? (
                      <Stack
                        className="quote-chip-row"
                        direction="horizontal"
                        gap={1}
                        vAlign="center"
                        wrap="wrap">
                        {message.quote ? <QuoteChip quote={message.quote} /> : null}
                        {(message.draftQuotes ?? []).map((draft) => (
                          <DraftQuoteChip key={draft.draftId} draft={draft} />
                        ))}
                      </Stack>
                    ) : null}
                    <Markdown density="compact">
                      {normalizeMarkdown(message.content)}
                    </Markdown>
                    <Stack direction="horizontal" hAlign="end">
                      <CopyMessageButton content={message.content} />
                    </Stack>
                  </Stack>
                </ChatMessageBubble>
              </ChatMessage>
            ) : (
              <ChatMessage
                key={message.id}
                sender="assistant"
                name={messageActionLabel(message.action)}
                metadata={
                  message.model ? (
                    <Text type="supporting" color="secondary">
                      {message.model}
                      {message.completionTokens
                        ? ` · ${message.completionTokens} tokens`
                        : ''}
                    </Text>
                  ) : undefined
                }>
                <AssistantBody
                  message={message}
                  onConfirmCard={confirmCard}
                  onDiscardCard={discardCard}
                  onContinue={() =>
                    void send('请继续', modelId, null, null, thinkingEffort)
                  }
                  onSegmentInsert={(messageId, index) => insertSegment(messageId, index)}
                  onSegmentDiscard={(messageId, index) => discardSegment(messageId, index)}
                  onSegmentContinue={(messageId) =>
                    continueSegment(messageId, modelId, thinkingEffort)
                  }
                />
              </ChatMessage>
            ),
          )}
          {/* 当前章节的流水线运行过程卡：按创建时间升序，终态保留显示。 */}
          {(chapterRuns ?? []).map((run) => (
            <ProseRunView key={run.id} run={run} />
          ))}
        </ChatMessageList>
      </ChatLayout>
    </div>
  );
}
