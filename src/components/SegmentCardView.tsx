import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Markdown } from '@astryxdesign/core/Markdown';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Spinner } from '@astryxdesign/core/Spinner';
import {chatMarkdownPlugins, normalizeMarkdown} from '../lib/markdownText';
import { Stack } from '@astryxdesign/core/Layout';
import { CheckIcon, XMarkIcon } from '@heroicons/react/24/outline';
import type {
  GenerationCard,
  SegmentPlanItem,
  SegmentSegmentState,
} from '../api/types';

/** 段状态 → 清单行与段卡上的标记文案。 */
function segmentMark(status: SegmentSegmentState['status']): string {
  switch (status) {
    case 'inserted':
      return '已插入';
    case 'ready':
      return '已生成';
    case 'generating':
      return '生成中';
    case 'discarded':
      return '已作废';
  }
}

/** 段头右侧的状态图标：生成中转圈，完成绿勾，作废灰叉。 */
function SegmentStatusIcon({ status }: { status: SegmentSegmentState['status'] }) {
  if (status === 'generating') {
    return <Spinner size="sm" aria-label={segmentMark(status)} />;
  }
  if (status === 'discarded') {
    return (
      <Icon
        icon={XMarkIcon}
        size="sm"
        color="secondary"
        label={segmentMark(status)}
      />
    );
  }
  return (
    <Icon icon="success" size="sm" color="success" label={segmentMark(status)} />
  );
}

/** 段内小徽标：标出「计划」「正文」两行。 */
function SegTag({ children }: { children: string }) {
  return <span className="gen-card-seg-tag">{children}</span>;
}

/** 偷懒模式的分段合并卡：逐段展示（段头状态图标 + 计划 + 正文），
    每段行末「勾插入 / 叉放弃」；奇偶段斑马纹底色便于区分。
    顺序解锁：必须先插入第 N 段才能插入第 N+1 段。 */
export function SegmentCardView({
  card,
  messageStreaming,
  onInsert,
  onDiscard,
  onContinue,
}: {
  card: GenerationCard;
  /** 所属消息仍在流式生成（接力运行中）。 */
  messageStreaming: boolean;
  onInsert: (index: number | null) => void;
  onDiscard: (index: number) => void;
  onContinue: () => void;
}) {
  const plan = card.plan ?? [];
  const segments = card.segments ?? [];

  const generatingIndex = segments.find((segment) => segment.status === 'generating')?.index;
  const insertedCount = segments.filter((segment) => segment.status === 'inserted').length;
  // 顺序解锁：某段可插入 = 前序段全部已插入。
  const isInsertable = (index: number) =>
    segments.every((prior) => prior.index >= index || prior.status === 'inserted');
  const hasInsertable = segments.some(
    (segment) => segment.status === 'ready' && isInsertable(segment.index),
  );
  const nextIndex =
    plan.find(
      (item) =>
        !segments.some(
          (segment) =>
            segment.index === item.index &&
            (segment.status === 'ready' || segment.status === 'inserted'),
        ),
    )?.index ?? null;
  const generatedCount = segments.filter(
    (segment) => segment.status === 'ready' || segment.status === 'inserted',
  ).length;

  const statusText = card.streaming
    ? `Agent 正在写第 ${generatingIndex ?? '…'} 段…`
    : nextIndex == null
      ? `整章 ${plan.length} 段已生成完毕，已插入 ${insertedCount} 段`
      : messageStreaming
        ? '接力进行中…'
        : `已生成 ${generatedCount} / ${plan.length} 段，可继续写作`;

  const planOf = (index: number): SegmentPlanItem | undefined =>
    plan.find((item) => item.index === index);

  return (
    <div className={`gen-card gen-card--segment${card.streaming ? ' gen-card--streaming' : ''}`}>
      <Stack direction="vertical" gap={1.5}>
        <Stack direction="horizontal" gap={1.5} vAlign="center">
          <span className="gen-card-badge">分段写作</span>
          <Text type="supporting" color="secondary">
            {statusText}
          </Text>
        </Stack>

        {/* 排段轮：还没有任何正文时，先亮出整章计划清单。 */}
        {plan.length > 0 && segments.length === 0 ? (
          <Stack direction="vertical" gap={0.5}>
            {plan.map((item) => (
              <Text key={item.index} type="supporting" color="secondary">
                {item.isClosing ? '（收尾）' : `第 ${item.index} 段`} {item.goal}
              </Text>
            ))}
          </Stack>
        ) : null}

        <Stack direction="vertical" gap={1}>
          {segments
            .filter((segment) => segment.text.trim() || segment.status === 'generating')
            .map((segment, order) => (
              <div
                key={segment.index}
                className={`gen-card-seg${order % 2 === 1 ? ' gen-card-seg--alt' : ''}`}
              >
                <Stack direction="vertical" gap={1}>
                  <Stack
                    direction="horizontal"
                    gap={1.5}
                    vAlign="center"
                    hAlign="between"
                    className="gen-card-seg-head"
                  >
                    <Stack direction="horizontal" gap={1.5} vAlign="center">
                      <Text type="label">第 {segment.index} 段</Text>
                      {segment.isTruncated ? (
                        <Text type="supporting" color="secondary">
                          （超 500 字已截断）
                        </Text>
                      ) : null}
                    </Stack>
                    <SegmentStatusIcon status={segment.status} />
                  </Stack>

                  {planOf(segment.index) ? (
                    <Stack direction="horizontal" gap={1.5} vAlign="start">
                      <SegTag>计划</SegTag>
                      <Text weight="semibold">
                        {planOf(segment.index)!.isClosing ? '（收尾）' : ''}
                        {planOf(segment.index)!.goal}
                      </Text>
                    </Stack>
                  ) : null}

                  <Stack
                    direction="horizontal"
                    gap={1.5}
                    vAlign="start"
                    className="gen-card-seg-text-row"
                  >
                    <SegTag>正文</SegTag>
                    <Stack direction="vertical" className="gen-card-seg-body">
                      <Markdown density="compact" plugins={chatMarkdownPlugins}>
                        {normalizeMarkdown(segment.text)}
                      </Markdown>
                    </Stack>
                  </Stack>

                  {segment.status === 'ready' ? (
                    <Stack direction="horizontal" gap={1} hAlign="end">
                      <IconButton
                        label="插入正文"
                        tooltip="插入正文"
                        size="sm"
                        variant="ghost"
                        isDisabled={!isInsertable(segment.index)}
                        icon={<Icon icon={CheckIcon} size="xsm" color="inherit" />}
                        onClick={() => onInsert(segment.index)}
                      />
                      <IconButton
                        label="放弃本段"
                        tooltip="放弃本段"
                        size="sm"
                        variant="ghost"
                        icon={<Icon icon={XMarkIcon} size="xsm" color="error" />}
                        onClick={() => onDiscard(segment.index)}
                      />
                    </Stack>
                  ) : null}
                </Stack>
              </div>
            ))}
        </Stack>

        {/* 底栏：按比例铺满一行——有「继续」时三键 4/3/3，否则两键 7/3。 */}
        {(() => {
          const showContinue = !messageStreaming && nextIndex != null;
          const minReadyIndex = segments.find(
            (segment) => segment.status === 'ready',
          )?.index;
          return (
            <Stack
              direction="horizontal"
              gap={1.5}
              className={`gen-card-footer${showContinue ? '' : ' gen-card-footer--two'}`}
            >
              <Button
                label="全部插入"
                size="sm"
                variant="primary"
                className="gen-card-btn-main"
                isDisabled={!hasInsertable}
                onClick={() => onInsert(null)}
              />
              <Button
                label="全部放弃"
                size="sm"
                variant="destructive"
                className="gen-card-btn-rest"
                isDisabled={minReadyIndex == null}
                onClick={() => onDiscard(minReadyIndex!)}
              />
              {showContinue ? (
                <Button
                  label="继续"
                  size="sm"
                  className="gen-card-btn-rest"
                  onClick={onContinue}
                />
              ) : null}
            </Stack>
          );
        })()}
      </Stack>
    </div>
  );
}
