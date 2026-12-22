import { useEffect, useState, type CSSProperties } from 'react';
import { useLocation } from 'react-router';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { Badge } from '@astryxdesign/core/Badge';
import { Markdown } from '@astryxdesign/core/Markdown';
import { Avatar } from '@astryxdesign/core/Avatar';
import { Token } from '@astryxdesign/core/Token';
import {
  ChatComposer,
  ChatComposerDrawer,
  ChatComposerInput,
  ChatLayout,
  ChatMessage,
  ChatMessageBubble,
  ChatMessageList,
} from '@astryxdesign/core/Chat';
import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import {
  ChatBubbleLeftRightIcon,
  CpuChipIcon,
} from '@heroicons/react/24/outline';
import type { Book, Chapter, Model } from '../api/types';
import { api } from '../api/client';
import { useEditorStore } from '../stores/editorStore';
import {
  ACTION_LABEL,
  useChat,
  type ChatMessage as ChatMessageModel,
} from '../hooks/useChat';

const QUICK_ACTIONS: { action: 'continue' | 'consistency' | 'polish'; label: string }[] = [
  { action: 'continue', label: '续写 300 字' },
  { action: 'consistency', label: '查一致性' },
  { action: 'polish', label: '润色这段' },
];

/* composer 外壳圆角：对齐项目一般元素（按钮/胶囊）的 --radius-element。 */
const COMPOSER_RADIUS = { '--_chat-composer-radius': 'var(--radius-element)' } as CSSProperties;
/* 输入框高度：默认单行 22px 的三倍。 */
const INPUT_MIN_HEIGHT = 66;

/** 助手消息正文：Markdown 内容 / 流式占位 / 错误卡 / 候选卡。 */
function AssistantBody({
  message,
  onInsert,
  onDiscard,
}: {
  message: ChatMessageModel;
  onInsert: () => void;
  onDiscard: () => void;
}) {
  const showCandidate =
    !message.streaming && !message.errorText && Boolean(message.content);

  return (
    <>
      {message.content ? (
        <ChatMessageBubble variant="ghost">
          <Markdown density="compact">{message.content}</Markdown>
        </ChatMessageBubble>
      ) : message.streaming ? (
        <ChatMessageBubble variant="ghost">
          <Text type="supporting" color="secondary">
            正在生成…
          </Text>
        </ChatMessageBubble>
      ) : null}

      {message.errorText ? (
        <ChatMessageBubble variant="ghost">
          <Stack className="chat-error" direction="vertical" gap={1}>
            <Text type="label">{message.errorTitle ?? '生成失败'}</Text>
            <Text type="supporting" color="secondary">
              {message.errorText}
            </Text>
          </Stack>
        </ChatMessageBubble>
      ) : null}

      {showCandidate ? (
        <ChatMessageBubble variant="ghost" width="100%">
          <Stack className="candidate" direction="vertical" gap={2}>
            <Stack direction="horizontal" gap={1.5} vAlign="center">
              <Badge label="候选" variant="success" />
              <Text type="supporting" color="secondary">
                {message.cancelled ? '已中断，保留已生成部分' : '不会自动改稿'}
              </Text>
            </Stack>
            {message.inserted ? (
              <Text type="supporting" color="secondary">
                已插入正文末尾。
              </Text>
            ) : (
              <Stack direction="horizontal" gap={2}>
                <Button
                  label="插入正文"
                  variant="primary"
                  size="sm"
                  onClick={onInsert}
                />
                <Button label="丢弃" size="sm" onClick={onDiscard} />
              </Stack>
            )}
          </Stack>
        </ChatMessageBubble>
      ) : null}
    </>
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
  const onInsert = useEditorStore((state) => state.insertText);
  const { messages, isStreaming, send, stop, insert, discard } = useChat({
    book,
    chapter,
    chapterContent,
    selection,
    onInsert,
  });
  const [input, setInput] = useState('');
  const [models, setModels] = useState<Model[]>([]);
  const [modelId, setModelId] = useState<string | null>(null);

  // 供应商与模型列表来自设置页的配置；面板常驻挂载，靠回到工作台时重拉来跟上配置变化。
  const location = useLocation();
  useEffect(() => {
    if (location.pathname !== '/workbench') return;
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
    <ChatLayout
      density="compact"
      composer={
        <ChatComposer
          density="compact"
          style={COMPOSER_RADIUS}
          input={<ChatComposerInput style={{ minHeight: INPUT_MIN_HEIGHT }} />}
          value={input}
          onChange={setInput}
          placeholder={chapter ? '问点什么，或直接说你想怎么写…' : '先新建一章'}
          isDisabled={!chapter}
          isStopShown={isStreaming}
          onStop={stop}
          onSubmit={(value) => {
            const prompt = value.trim();
            if (!prompt) return;
            setInput('');
            void send('chat', prompt, modelId);
          }}
          drawer={
            chapter ? (
              <ChatComposerDrawer
                count={QUICK_ACTIONS.length}
                label="快捷动作"
                defaultIsCollapsed>
                {QUICK_ACTIONS.map((item) => (
                  <Token
                    key={item.action}
                    label={item.label}
                    isDisabled={isStreaming}
                    onClick={() => void send(item.action, '', modelId)}
                  />
                ))}
              </ChatComposerDrawer>
            ) : undefined
          }
          footerActions={
            models.length > 0 ? (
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
            ) : null
          }
        />
      }>
      <ChatMessageList
        density="compact"
        isStreaming={isStreaming}
        emptyState={emptyState}>
        {messages.map((message) =>
          message.role === 'user' ? (
            <ChatMessage key={message.id} sender="user">
              <ChatMessageBubble>{message.content}</ChatMessageBubble>
            </ChatMessage>
          ) : (
            <ChatMessage
              key={message.id}
              sender="assistant"
              avatar={<Avatar name="Agent" size="md" />}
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
                onInsert={() => insert(message.id)}
                onDiscard={() => discard(message.id)}
              />
            </ChatMessage>
          ),
        )}
      </ChatMessageList>
    </ChatLayout>
  );
}
