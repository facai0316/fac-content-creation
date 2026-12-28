import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Markdown } from '@astryxdesign/core/Markdown';
import {chatMarkdownPlugins, normalizeMarkdown} from '../lib/markdownText';
import { Stack } from '@astryxdesign/core/Layout';
import type { GenerationCard } from '../api/types';

/** 卡片类型标识；底色由 .gen-card--continue / --rewrite 用 semi 色卡着色。
    改写卡的提示与确认文案按定位方式（整章 / 行号 / 锚点）区分。 */
const CARD_META = {
  continue: { badge: '续写' },
  rewrite: { badge: '改写' },
} as const;

/** 改写卡的定位方式与配套文案。 */
function rewriteTargeting(card: GenerationCard): {
  hint: string;
  confirmLabel: string;
  insertedText: string;
} {
  const start = card.startLine ?? 0;
  if (card.wholeChapter) {
    return {
      hint: '确认后整章替换',
      confirmLabel: '整章替换',
      insertedText: '已整章替换。',
    };
  }
  if (start >= 1) {
    const end = card.endLine ?? start;
    const range = start === end ? `第 ${start} 行` : `第 ${start}～${end} 行`;
    return {
      hint: `确认后替换${range}`,
      confirmLabel: `替换${range}`,
      insertedText: `已替换${range}。`,
    };
  }
  if (card.anchor?.trim()) {
    return {
      hint: '确认后替换对应正文片段',
      confirmLabel: '替换进正文',
      insertedText: '已替换进正文。',
    };
  }
  return {
    hint: '确认后替换选中文本，未选中则追加到末尾',
    confirmLabel: '替换进正文',
    insertedText: '已替换进正文。',
  };
}

/** 续写/改写提交卡：毛玻璃气泡 + 类型徽标，作者点确认才把正文写进稿件。
    segment 合并卡走独立的 SegmentCardView，这里只处理续写/改写两种。 */
export function GenerationCardView({
  card,
  onConfirm,
  onDiscard,
}: {
  card: GenerationCard;
  onConfirm: () => void;
  onDiscard: () => void;
}) {
  const meta = card.kind === 'rewrite' ? CARD_META.rewrite : CARD_META.continue;
  const rewrite = card.kind === 'rewrite' ? rewriteTargeting(card) : null;
  const confirmLabel = rewrite ? rewrite.confirmLabel : '插入正文';
  const isStreaming = Boolean(card.streaming) && card.status === 'pending';
  const statusText = isStreaming
    ? '生成中，完成后可确认…'
    : card.status === 'discarded'
      ? '已否决，不会进入正文。'
      : card.status === 'inserted'
        ? card.kind === 'rewrite'
          ? rewrite!.insertedText
          : '已插入正文末尾。'
        : rewrite
          ? rewrite.hint
          : '确认后追加到正文末尾';

  return (
    <div
      className={`gen-card gen-card--${card.kind}${
        card.status === 'discarded' ? ' gen-card--discarded' : ''
      }${isStreaming ? ' gen-card--streaming' : ''}`}
    >
      <Stack direction="vertical" gap={1.5}>
        <Stack direction="horizontal" gap={1.5} vAlign="center">
          <span className="gen-card-badge">{meta.badge}</span>
          <Text type="supporting" color="secondary">
            {statusText}
          </Text>
        </Stack>
        {card.text ? (
          <Markdown density="compact" plugins={chatMarkdownPlugins}>
            {normalizeMarkdown(card.text)}
          </Markdown>
        ) : null}
        {card.status === 'pending' && !isStreaming ? (
          <Stack direction="horizontal" gap={2}>
            <Button label={confirmLabel} variant="primary" size="sm" onClick={onConfirm} />
            <Button label="丢弃" size="sm" onClick={onDiscard} />
          </Stack>
        ) : null}
      </Stack>
    </div>
  );
}
