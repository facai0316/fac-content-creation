import { ToneBadge } from './ToneBadge';

/** 章节状态徽章：草稿 pink、修订 amber、定稿 cyan（Semi 色卡）。 */
export function StatusBadge({ status }: { status: string }) {
  if (status === 'final') return <ToneBadge color="cyan" label="定稿" />;
  if (status === 'revise') return <ToneBadge color="amber" label="修订" />;
  return <ToneBadge color="pink" label="草稿" />;
}
