import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Markdown } from '@astryxdesign/core/Markdown';
import { normalizeMarkdown } from '../lib/markdownText';
import { Stack } from '@astryxdesign/core/Layout';
import type { GenerationCard } from '../api/types';

/** 卡片类型标识与说明文案；底色由 .gen-card--continue / --rewrite 用 semi 色卡着色。 */
const CARD_META = {
  continue: { badge: '续写', hint: '确认后追加到正文末尾' },
  rewrite: { badge: '改写', hint: '确认后替换对应正文片段' },
} as const;

/** 续写/改写提交卡：毛玻璃气泡 + 类型徽标，作者点确认才把正文写进稿件。 */
export function GenerationCardView({
  card,
  onConfirm,
  onDiscard,
}: {
  card: GenerationCard;
  onConfirm: () => void;
  onDiscard: () => void;
}) {
  const meta = CARD_META[card.kind];
  const confirmLabel =
    card.kind === 'rewrite' && card.anchor?.trim() ? '替换进正文' : '插入正文';
  const statusText =
    card.status === 'discarded'
      ? '已否决，不会进入正文。'
      : card.status === 'inserted'
        ? card.kind === 'rewrite'
          ? '已替换进正文。'
          : '已插入正文末尾。'
        : meta.hint;

  return (
    <div
      className={`gen-card gen-card--${card.kind}${
        card.status === 'discarded' ? ' gen-card--discarded' : ''
      }`}
    >
      <Stack direction="vertical" gap={1.5}>
        <Stack direction="horizontal" gap={1.5} vAlign="center">
          <span className="gen-card-badge">{meta.badge}</span>
          <Text type="supporting" color="secondary">
            {statusText}
          </Text>
        </Stack>
        {card.text ? <Markdown density="compact">{normalizeMarkdown(card.text)}</Markdown> : null}
        {card.status === 'pending' ? (
          <Stack direction="horizontal" gap={2}>
            <Button label={confirmLabel} variant="primary" size="sm" onClick={onConfirm} />
            <Button label="丢弃" size="sm" onClick={onDiscard} />
          </Stack>
        ) : null}
      </Stack>
    </div>
  );
}
