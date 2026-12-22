import type { ReactNode } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';

/**
 * 页面白色卡片：填满内容区、内部滚动。
 * 卡片由页面自己渲染，工作台等页面才能把副栏铺在卡片外的底板上。
 */
export function PageCard({ children }: { children: ReactNode }) {
  return (
    <Stack className="page-root" direction="vertical">
      <Card className="stage-card" padding={0} elevation="low">
        <Stack className="stage-body" direction="vertical">{children}</Stack>
      </Card>
    </Stack>
  );
}
