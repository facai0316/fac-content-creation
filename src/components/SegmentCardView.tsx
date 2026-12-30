import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Markdown } from '@astryxdesign/core/Markdown';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Spinner } from '@astryxdesign/core/Spinner';
import {chatMarkdownPlugins, normalizeMarkdown} from '../lib/markdownText';
import { Stack } from '@astryxdesign/core/Layout';
import { CheckIcon, ClockIcon, XMarkIcon } from '@heroicons/react/24/outline';
import type {
  GenerationCard,
  SegmentPlanItem,
  SegmentSegmentState,
} from '../api/types';

/** 段卡状态：segment 已有状态用原值，计划已排但正文未到的段排队等待。 */
type SegmentCardStatus = SegmentSegmentState['status'] | 'queued';

/** 段状态 → 清单行与段卡上的标记文案。 */
function segmentMark(status: SegmentCardStatus): string {
  switch (status) {
    case 'inserted':
      return '已插入';
    case 'ready':
      return '已生成';
    case 'generating':
      return '生成中';
    case 'discarded':
      return '已作废';
    case 'queued':
      return '排队等待';
  }
}

/** 段头右侧的三态图标：完成绿勾 / 生成中转圈 / 排队等待时钟（作废灰叉）。 */
function SegmentStatusIcon({ status }: { status: SegmentCardStatus }) {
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
  if (status === 'queued') {
    return (
      <Icon
        icon={ClockIcon}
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

  // 计划一到就渲染全部段卡：正文未到的段排队等待；计划外的段（兜底）排在其后。
  const plannedIndexes = new Set(plan.map((item) => item.index));
  const rows: { index: number; segment?: SegmentSegmentState }[] = [
    ...plan.map((item) => ({
      index: item.index,
      segment: segments.find((segment) => segment.index === item.index),
    })),
    ...segments
      .filter((segment) => !plannedIndexes.has(segment.index))
      .map((segment) => ({ index: segment.index, segment })),
  ];

  return (
    <div className={`gen-card gen-card--segment${card.streaming ? ' gen-card--streaming' : ''}`}>
      <Stack direction="vertical" gap={1.5}>
        <Stack direction="horizontal" gap={1.5} vAlign="center">
          <span className="gen-card-badge">分段写作</span>
          <Text type="supporting" color="secondary">
            {statusText}
          </Text>
        </Stack>

        {/* 计划里的每一项都是一张段卡：排队段只显示计划，正文到达后填充并更新状态。 */}
        <Stack direction="vertical" gap={1}>
          {rows.map((row, order) => {
            const segment = row.segment;
            const status: SegmentCardStatus = segment ? segment.status : 'queued';
            const hasText = Boolean(segment?.text.trim());
            return (
              <div
                key={row.index}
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
                      <Text type="label">第 {row.index} 段</Text>
                      {segment?.isTruncated ? (
                        <Text type="supporting" color="secondary">
                          （超 500 字已截断）
                        </Text>
                      ) : null}
                    </Stack>
                    <SegmentStatusIcon status={status} />
                  </Stack>

                  {planOf(row.index) ? (
                    <Stack direction="horizontal" gap={1.5} vAlign="start">
                      <SegTag>计划</SegTag>
                      <Text weight="semibold">
                        {planOf(row.index)!.isClosing ? '（收尾）' : ''}
                        {planOf(row.index)!.goal}
                      </Text>
                    </Stack>
                  ) : null}

                  {segment && (hasText || status === 'generating') ? (
                    <Stack
                      direction="horizontal"
                      gap={1.5}
                      vAlign="start"
                      className="gen-card-seg-text-row"
                    >
                      <SegTag>正文</SegTag>
                      <Stack direction="vertical" className="gen-card-seg-body">
                        {hasText ? (
                          <Markdown density="compact" plugins={chatMarkdownPlugins}>
                            {normalizeMarkdown(segment!.text)}
                          </Markdown>
                        ) : (
                          <Text type="supporting" color="secondary">
                            正文生成中…
                          </Text>
                        )}
                      </Stack>
                    </Stack>
                  ) : null}

                  {status === 'ready' ? (
                    <Stack direction="horizontal" gap={1} hAlign="end">
                      <IconButton
                        label="插入正文"
                        tooltip="插入正文"
                        size="sm"
                        variant="ghost"
                        isDisabled={!isInsertable(row.index)}
                        icon={<Icon icon={CheckIcon} size="xsm" color="inherit" />}
                        onClick={() => onInsert(row.index)}
                      />
                      <IconButton
                        label="放弃本段"
                        tooltip="放弃本段"
                        size="sm"
                        variant="ghost"
                        icon={<Icon icon={XMarkIcon} size="xsm" color="error" />}
                        onClick={() => onDiscard(row.index)}
                      />
                    </Stack>
                  ) : null}
                </Stack>
              </div>
            );
          })}
        </Stack>

        {/* 底栏：无可用动作（全部段落已处理完）时整行隐藏；
            按比例铺满一行——有「继续」时三键 4/3/3，否则两键 7/3。 */}
        {(() => {
          const showContinue = !messageStreaming && nextIndex != null;
          const minReadyIndex = segments.find(
            (segment) => segment.status === 'ready',
          )?.index;
          if (!hasInsertable && minReadyIndex == null && !showContinue) {
            return null;
          }
          return (
            <Stack
              direction="horizontal"
              gap={1.5}
              className={`gen-card-footer${showContinue ? '' : ' gen-card-footer--two'}`}
            >
              {hasInsertable ? (
                <Button
                  label="全部插入"
                  size="sm"
                  variant="primary"
                  className="gen-card-btn-main"
                  onClick={() => onInsert(null)}
                />
              ) : null}
              {minReadyIndex != null ? (
                <Button
                  label="全部放弃"
                  size="sm"
                  variant="destructive"
                  className="gen-card-btn-rest"
                  onClick={() => onDiscard(minReadyIndex!)}
                />
              ) : null}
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
