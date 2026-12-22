import { Badge } from '@astryxdesign/core/Badge';

/** 章节状态徽章：定稿/修订有专属色，其余状态一律按草稿展示。 */
export function StatusBadge({ status }: { status: string }) {
  if (status === 'final') return <Badge label="定稿" variant="success" />;
  if (status === 'revise') return <Badge label="修订" variant="warning" />;
  return <Badge label="草稿" variant="neutral" />;
}
