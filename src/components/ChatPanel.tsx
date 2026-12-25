import { useEffect, useRef, useState, type CSSProperties } from 'react';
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
} from '@astryxdesign/core/Chat';
import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import {
  ChatBubbleLeftRightIcon,
  CpuChipIcon,
  SparklesIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import type { Book, Chapter, GenerationAction, Model } from '../api/types';
import { api } from '../api/client';
import { useEditorStore } from '../stores/editorStore';
import type { ChapterQuote } from '../stores/editorStore';
import { useUiStore } from '../stores/uiStore';
import { useProposalStore } from '../stores/proposalStore';
import { normalizeMarkdown } from '../lib/markdownText';
import {
  ACTION_LABEL,
  useChat,
  autoExtractEnabled,
  type ChatMessage as ChatMessageModel,
  type ChatStep,
} from '../hooks/useChat';
import { GenerationCardView } from './GenerationCardView';

/* composer 模式：讨论/码字/全能统一走 react 工具循环，差别在后端装配
   （讨论/审核=设定集与正文只读查询，码字=续写卡+改写卡，全能=全部工具）。
   码字按有无选区自动路由为修订或续写，最终提哪种卡由模型选工具。
   搭设/审核是 header 快捷方式（幽灵按钮、最小尺寸），取设定由自动提取兜底。 */
type ComposerMode = 'discuss' | 'write' | 'omni';

const COMPOSER_MODES: { value: ComposerMode; label: string }[] = [
  { value: 'discuss', label: '讨论' },
  { value: 'write', label: '码字' },
  { value: 'omni', label: '全能' },
];

/* 自动提取兜底开关的持久化键；与 useChat 的读取保持一致。 */
const AUTO_EXTRACT_KEY = 'writers-studio.autoExtract';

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
      return {
        key: `${index}-thinking`,
        name: step.label,
        target: detail ? tailChars(detail, 48) : undefined,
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
    };
  });
  const running = steps.some((step) => step.kind === 'thinking' && step.running);
  const summary = summarizeSteps(calls, running);
  return (
    <ChatToolCalls className="chat-agent-steps" calls={calls} label={summary} />
  );
}

/** 折叠摘要：同类动作合并计数；有动作在跑时以最新一条结尾。 */
function summarizeSteps(
  calls: { name: string; target?: string; status: string }[],
  running: boolean,
): string | undefined {
  if (calls.length <= 1) {
    return undefined;
  }
  const counts = new Map<string, number>();
  for (const call of calls) {
    if (call.status === 'running') {
      continue;
    }
    counts.set(call.name, (counts.get(call.name) ?? 0) + 1);
  }
  const parts = [...counts.entries()].map(([name, count]) =>
    count > 1 ? `${name} ×${count}` : name,
  );
  if (running) {
    const current = calls.findLast((call) => call.status === 'running');
    if (current) {
      parts.push(`${current.name}…`);
    }
  }
  return parts.length > 0 ? parts.join(' · ') : undefined;
}

/** 取文本尾部做单行滚动展示。 */
function tailChars(text: string, max: number): string {
  const compact = text.replace(/\s+/g, ' ');
  return compact.length <= max ? compact : `…${compact.slice(-max)}`;
}

/* From Uiverse.io by mahdisad19 - https://uiverse.io/mahdisad19/young-fish-14
   MIT License, Copyright (c) mobinkakei (Mobeen), mahdisad19 */
/** 「正在生成」的几何形 loading（圆/三角/方 + 游走圆点）：SVG 动画装饰，
    原样用原生元素还原，不走 astryx 布局组件；样式见 app.css 的 .shape-loader-*。 */
function ShapeLoader() {
  return (
    <div className="shape-loader-group" role="status" aria-label="正在生成">
      <div className="shape-loader">
        <svg viewBox="0 0 80 80">
          <circle r="32" cy="40" cx="40" />
        </svg>
      </div>
      <div className="shape-loader shape-loader--triangle">
        <svg viewBox="0 0 86 80">
          <polygon points="43 8 79 72 7 72" />
        </svg>
      </div>
      <div className="shape-loader">
        <svg viewBox="0 0 80 80">
          <rect height="64" width="64" y="8" x="8" />
        </svg>
      </div>
    </div>
  );
}

/** 引用徽标：composer 输入框上方与用户气泡里共用；带 onRemove 的仅是 composer 那份。 */
function QuoteChip({
  quote,
  onRemove,
}: {
  quote: ChapterQuote;
  onRemove?: () => void;
}) {
  return (
    <Stack className="quote-chip" direction="horizontal" gap={1} vAlign="center">
      <Text type="supporting" color="secondary">
        引用 · 第{quote.chapterNo}章 第{quote.startLine}～{quote.endLine}行
      </Text>
      {onRemove ? (
        <Button
          label="移除引用"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="移除引用"
          icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
          onClick={onRemove}
        />
      ) : null}
    </Stack>
  );
}

/** 助手消息正文：过程条 + 气泡卡片 + 提交卡。
    码字动作的正文与卡片同文，气泡隐藏避免重复展示。 */
function AssistantBody({
  message,
  onConfirmCard,
  onDiscardCard,
  onContinue,
}: {
  message: ChatMessageModel;
  onConfirmCard: (messageId: string, cardIndex: number) => void;
  onDiscardCard: (messageId: string, cardIndex: number) => void;
  onContinue: () => void;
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
            <Markdown density="compact">{normalizeMarkdown(message.content)}</Markdown>
          </ChatMessageBubble>
        ) : message.streaming ? (
          <Stack className="chat-generating" direction="horizontal" vAlign="center">
            <ShapeLoader />
          </Stack>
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

      {cards.map((card, index) => (
        <GenerationCardView
          key={`${index}-${card.kind}`}
          card={card}
          onConfirm={() => onConfirmCard(message.id, index)}
          onDiscard={() => onDiscardCard(message.id, index)}
        />
      ))}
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
  const [mode, setMode] = useState<ComposerMode>('discuss');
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
  const [models, setModels] = useState<Model[]>([]);
  const [modelId, setModelId] = useState<string | null>(null);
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
      if (alive) setModels(groups.flatMap((group) => group.models));
    });
    return () => {
      alive = false;
    };
  }, [location.pathname]);

  const activeModel = models.find((model) => model.id === modelId) ?? null;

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
                {/* 引用徽标挂在输入框上方；移除后本轮发送不再携带引用。 */}
                {quote ? <QuoteChip quote={quote} onRemove={clearQuote} /> : null}
                <ChatComposerInput style={{ minHeight: INPUT_MIN_HEIGHT }} />
              </Stack>
            }
            value={input}
            onChange={setInput}
            placeholder={
              !chapter
                ? '先新建一章'
                : mode === 'write'
                  ? selection.trim()
                    ? '要怎么改选中片段？可留空直接润色…'
                    : '要写成什么样？续写、改写都行，可留空直接续写…'
                  : mode === 'omni'
                    ? '续写、改写、提案、查证都能做，直接说需求…'
                    : '问点什么，或直接说你想怎么写…'
            }
            isDisabled={!chapter}
            isStopShown={isStreaming}
            onStop={stop}
            onSubmit={(value) => {
              const prompt = value.trim();
              if (
                !prompt &&
                (mode === 'discuss' || mode === 'omni') &&
                !(quote && quote.text.trim())
              )
                return;
              setInput('');
              clearQuote();
              // 码字的路由：有选区改选中片段，无选区从正文末尾续写。
              const action: GenerationAction =
                mode === 'omni'
                  ? 'omni'
                  : mode === 'discuss'
                    ? 'chat'
                    : selection.trim()
                      ? 'polish'
                      : 'continue';
              void send(action, prompt, modelId, quote);
            }}
            /* 快捷方式（搭设/审核/新会话）放输入框上方一行的左上角，outline 描边、最小尺寸；
               模式选择在同一行的右上角；模型选择留在左下角。 */
            headerActions={
              <>
                <Button
                  label="搭设"
                  size="sm"
                  variant="ghost"
                  isDisabled={!input.trim()}
                  tooltip="把输入框里的世界观描述拆成设定提案"
                  onClick={() => {
                    const prompt = input.trim();
                    if (!prompt) return;
                    setInput('');
                    void send('setup', prompt, modelId);
                  }}
                />
                <Button
                  label="审核"
                  size="sm"
                  variant="ghost"
                  tooltip="检查本章与设定集的一致性"
                  onClick={() => {
                    const prompt = input.trim();
                    setInput('');
                    void send('consistency', prompt, modelId);
                  }}
                />
                <Button
                  label="新会话"
                  size="sm"
                  variant="ghost"
                  isDisabled={!chapter || isStreaming}
                  tooltip="归档当前对话并清空上下文，开始新一轮"
                  onClick={startNewConversation}
                />
              </>
            }
            headerContext={
              <SegmentedControl
                size="sm"
                value={mode}
                onChange={(value) => setMode(value as ComposerMode)}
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
                    items={models.map((model) => ({
                      label: model.displayName,
                      onClick: () => setModelId(model.id),
                    }))}
                  />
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
                  {message.quote ? <QuoteChip quote={message.quote} /> : null}
                  <Markdown density="compact">
                    {normalizeMarkdown(message.content)}
                  </Markdown>
                </ChatMessageBubble>
              </ChatMessage>
            ) : (
              <ChatMessage
                key={message.id}
                sender="assistant"
                name={
                  message.action && message.action !== 'chat'
                    ? ACTION_LABEL[message.action]
                    : 'Agent'
                }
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
                  onContinue={() => void send('chat', '请继续', modelId)}
                />
              </ChatMessage>
            ),
          )}
        </ChatMessageList>
      </ChatLayout>
    </div>
  );
}
