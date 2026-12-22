import { useLocation } from 'react-router';
import { Stack } from '@astryxdesign/core/Layout';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { PageCard } from '../layout/PageCard';

const PLACEHOLDERS: Record<string, { title: string; description: string }> = {
  '/codex': {
    title: '设定集',
    description: '人物、地点、时间线与规则条目会在下一版接入，目前先保留入口。',
  },
  '/versions': {
    title: '版本',
    description: '章节快照与版本对比会在后续版本接入。',
  },
  '/ops': {
    title: '运营 & 数据',
    description: '写作统计、发布计划与外部平台数据会在后续版本接入。',
  },
};

export function PlaceholderPage() {
  const { pathname } = useLocation();
  const placeholder = PLACEHOLDERS[pathname] ?? {
    title: '开发中',
    description: '这个页面还没有内容。',
  };

  return (
    <PageCard>
      <Stack className="page" direction="vertical" gap={4}>
        <Stack direction="vertical" gap={1}>
          <h2 className="page-title">{placeholder.title}</h2>
          <p className="page-sub">本轮只搭骨架，功能按版本推进。</p>
        </Stack>
        <EmptyState
          title={`${placeholder.title}还没接入`}
          description={placeholder.description}
        />
      </Stack>
    </PageCard>
  );
}
