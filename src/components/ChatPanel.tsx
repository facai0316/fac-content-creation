import { useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Badge } from '@astryxdesign/core/Badge';
import { Icon } from '@astryxdesign/core/Icon';
import { ChatBubbleLeftRightIcon } from '@heroicons/react/24/outline';
import type { Book, Chapter } from '../api/types';
import {
  ACTION_LABEL,
  useChat,
  type ChatMessage,
} from '../hooks/useChat';

const QUICK_ACTIONS: { action: 'continue' | 'consistency' | 'polish'; label: string }[] = [
  { action: 'continue', label: '续写 300 字' },
  { action: 'consistency', label: '查一致性' },
  { action: 'polish', label: '润色这段' },
];

function AssistantMessage({
  message,
  onInsert,
  onDiscard,
}: {
  message: ChatMessage;
  onInsert: () => void;
  onDiscard: () => void;
}) {
  return (
    <Stack className="msg msg-assistant" direction="vertical" gap={1.5}>
      <Stack className="msg-meta" direction="horizontal" gap={1.5} vAlign="center">
        <Text type="supporting" color="secondary">
          {message.action && message.action !== 'chat'
            ? ACTION_LABEL[message.action]
            : 'Agent'}
        </Text>
        {message.model ? (
          <Text type="supporting" color="secondary">
            {message.model}
            {message.completionTokens ? ` · ${message.completionTokens} tokens` : ''}
          </Text>
        ) : null}
        {message.streaming ? <Stack className="stream-caret" /> : null}
      </Stack>

      {message.content ? (
        <Stack className="msg-text">
          <Text type="body">{message.content}</Text>
        </Stack>
      ) : message.streaming ? (
        <Text type="supporting" color="secondary">
          正在生成…
        </Text>
      ) : null}

      {message.errorText ? (
        <Stack className="chat-error" direction="vertical" gap={1}>
          <Text type="label">{message.errorTitle ?? '生成失败'}</Text>
          <Text type="supporting" color="secondary">
            {message.errorText}
          </Text>
        </Stack>
      ) : null}

      {!message.streaming && !message.errorText && message.content ? (
        <Stack
          className="candidate"
          direction="vertical"
          gap={2}
          paddingBlock={2}>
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
              <Button label="插入正文" variant="primary" size="sm" onClick={onInsert} />
              <Button label="丢弃" size="sm" onClick={onDiscard} />
            </Stack>
          )}
        </Stack>
      ) : null}
    </Stack>
  );
}

export function ChatPanel({
  book,
  chapter,
  chapterContent,
  selection,
  onInsert,
}: {
  book: Book;
  chapter: Chapter | null;
  chapterContent: string;
  selection: string;
  onInsert: (text: string) => void;
}) {
  const { messages, isStreaming, send, stop, insert, discard } = useChat({
    book,
    chapter,
    chapterContent,
    selection,
    onInsert,
  });
  const [input, setInput] = useState('');
  const canSend = Boolean(chapter) && !isStreaming && input.trim().length > 0;

  const submit = () => {
    if (!canSend) return;
    const prompt = input;
    setInput('');
    void send('chat', prompt);
  };

  return (
    <Stack className="chat" direction="vertical">
      <Stack className="chat-scroll" direction="vertical" gap={3}>
        {!chapter ? (
          <Stack className="chat-empty" hAlign="center" vAlign="center" gap={2}>
            <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
            <Text type="supporting" color="secondary">
              这本书还没有章节
              <br />
              先在正文区新建一章，再让 Agent 接着写。
            </Text>
          </Stack>
        ) : messages.length === 0 ? (
          <Stack className="chat-empty" hAlign="center" vAlign="center" gap={2}>
            <Icon icon={ChatBubbleLeftRightIcon} size="sm" color="secondary" />
            <Text type="supporting" color="secondary">
              正在写《{book.title}》第 {chapter.orderIndex + 1} 章
              <br />
              可以让 Agent 续写、查一致性，或直接提问。
            </Text>
            <Stack className="chat-quick" direction="horizontal" gap={1.5}>
              {QUICK_ACTIONS.map((item) => (
                <Button
                  key={item.action}
                  label={item.label}
                  size="sm"
                  onClick={() => void send(item.action, '')}
                />
              ))}
            </Stack>
          </Stack>
        ) : (
          messages.map((message) =>
            message.role === 'user' ? (
              <Stack key={message.id} className="msg msg-user">
                <Text type="body">{message.content}</Text>
              </Stack>
            ) : (
              <AssistantMessage
                key={message.id}
                message={message}
                onInsert={() => insert(message.id)}
                onDiscard={() => discard(message.id)}
              />
            ),
          )
        )}
      </Stack>

      <Stack className="chat-composer" direction="vertical" gap={1.5}>
        <Stack className="chat-quick" direction="horizontal" gap={1.5}>
          {QUICK_ACTIONS.map((item) => (
            <Button
              key={item.action}
              label={item.label}
              size="sm"
              variant="secondary"
              isDisabled={!chapter || isStreaming}
              onClick={() => void send(item.action, '')}
            />
          ))}
        </Stack>
        <Stack direction="horizontal" gap={2} vAlign="end">
          <textarea
            className="chat-input"
            aria-label="给 Agent 的消息"
            placeholder={chapter ? '问点什么，或直接说你想怎么写…' : '先新建一章'}
            value={input}
            disabled={!chapter}
            onChange={(event) => setInput(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey) {
                event.preventDefault();
                submit();
              }
            }}
          />
          {isStreaming ? (
            <Button label="停止" onClick={stop} />
          ) : (
            <Button
              label="发送"
              variant="primary"
              isDisabled={!canSend}
              onClick={submit}
            />
          )}
        </Stack>
        <Text type="supporting" color="secondary">
          Enter 发送 · Shift+Enter 换行 · 生成结果需手动插入
        </Text>
      </Stack>
    </Stack>
  );
}
