import { Stack } from '@astryxdesign/core/Layout';
import { EmptyState } from '@astryxdesign/core/EmptyState';

export function PlaceholderPage({
  title,
  description,
}: {
  title: string;
  description: string;
}) {
  return (
    <Stack className="page" direction="vertical" gap={4}>
      <Stack direction="vertical" gap={1}>
        <h2 className="page-title">{title}</h2>
        <p className="page-sub">本轮只搭骨架，功能按版本推进。</p>
      </Stack>
      <EmptyState title={`${title}还没接入`} description={description} />
    </Stack>
  );
}
