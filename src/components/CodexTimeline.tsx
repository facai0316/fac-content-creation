/**
 * 设定集时间轴视图：自绘 SVG 甘特画法。
 *
 * 横轴 = 章节进度（0 = 前史），三段泳道：
 *   事件道：事件刻度点（支持重要度过滤），悬浮显示详情；
 *   实体道：生命周期横条（首个相关事件 → 终态事件或当前时点 N）；
 *   关系道：所选实体集合内两两关系的有效期横条。
 */
import { useMemo, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import type { CodexEntity, CodexEvent, CodexRelation } from '../api/types';
import { CATEGORY_ACCENT, CATEGORY_LABEL, RELATION_ACCENT } from './codexLabels';

/* 画布逻辑尺寸与泳道布局参数（viewBox 缩放，方便手动调整）。 */
const VIEW_WIDTH = 1000;
const PAD_LEFT = 110;
const PAD_RIGHT = 30;
const AXIS_Y = 22;
const EVENT_LANE_Y = 38;
const ENTITY_LANE_Y = 104;
const ROW_HEIGHT = 26;
const BAR_HEIGHT = 10;
const RELATION_ROW_HEIGHT = 22;

export function CodexTimeline({
  entities,
  relations,
  events,
  chapterN,
  selectedId,
}: {
  entities: CodexEntity[];
  relations: CodexRelation[];
  events: CodexEvent[];
  chapterN: number;
  selectedId: string | null;
}) {
  const [importance, setImportance] = useState<'all' | 'important'>('all');

  const model = useMemo(() => {
    const maxChapter = Math.max(
      1,
      chapterN,
      ...events.map((event) => event.chapterIndex ?? 0),
      ...relations.map((relation) =>
        Math.max(relation.fromChapter, relation.toChapter ?? 0),
      ),
    );
    const x = (chapter: number) =>
      PAD_LEFT +
      (Math.min(Math.max(chapter, 0), maxChapter) / maxChapter) *
        (VIEW_WIDTH - PAD_LEFT - PAD_RIGHT);

    // 实体道：选中实体优先，否则展示全部角色。
    const shown = selectedId
      ? entities.filter((entity) => entity.id === selectedId)
      : entities.filter((entity) => entity.category === 'character');
    const rows = shown.map((entity) => {
      const own = events.filter((event) => event.entityId === entity.id);
      const start = own.length
        ? Math.min(...own.map((event) => event.chapterIndex ?? 0))
        : 0;
      const terminal = own.find(
        (event) =>
          (event.kind === 'death' || event.kind === 'fall') &&
          (event.chapterIndex ?? 0) <= chapterN,
      );
      const end = terminal ? (terminal.chapterIndex ?? chapterN) : chapterN;
      const upcoming = own.length > 0 && start > chapterN;
      const gone = Boolean(terminal) ||
        (own.length === 0 &&
          (entity.status === 'dead' || entity.status === 'destroyed'));
      return { entity, start, end, upcoming, gone };
    });

    // 关系道：两端都在展示集合内的关系。
    const shownIds = new Set(rows.map((row) => row.entity.id));
    const relationRows = relations
      .filter(
        (relation) =>
          shownIds.has(relation.fromId) && shownIds.has(relation.toId),
      )
      .map((relation) => ({
        relation,
        start: relation.fromChapter,
        end: relation.toChapter ?? chapterN,
        expired: relation.toChapter !== null && relation.toChapter < chapterN,
      }));

    const shownEvents = events.filter(
      (event) => importance === 'all' || event.importance >= 2,
    );

    const entityLaneHeight = rows.length * ROW_HEIGHT;
    const relationLaneHeight = relationRows.length * RELATION_ROW_HEIGHT;
    const height =
      ENTITY_LANE_Y +
      entityLaneHeight +
      (relationRows.length > 0 ? relationLaneHeight + 12 : 0) +
      16;

    return { maxChapter, x, rows, relationRows, shownEvents, height };
  }, [entities, relations, events, chapterN, selectedId, importance]);

  if (entities.length === 0) {
    return (
      <Stack className="codex-view-empty" direction="vertical" gap={2} hAlign="center" vAlign="center">
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          还没有设定实体
          <br />
          用「搭设」或「取设定」先生成第一批设定。
        </Text>
      </Stack>
    );
  }

  const { maxChapter, x, rows, relationRows, shownEvents, height } = model;
  const axisStep = maxChapter > 16 ? 5 : 1;
  const ticks: number[] = [];
  for (let chapter = 0; chapter <= maxChapter; chapter += axisStep) {
    ticks.push(chapter);
  }

  return (
    <Stack className="codex-timeline" direction="vertical" gap={1}>
      <Stack direction="horizontal" gap={2} vAlign="center">
        <SegmentedControl
          size="sm"
          value={importance}
          onChange={(value) => setImportance(value === 'important' ? 'important' : 'all')}
          label="事件重要度">
          <SegmentedControlItem value="all" label="全部事件" />
          <SegmentedControlItem value="important" label="重要" />
        </SegmentedControl>
        <Text type="supporting" color="secondary">
          当前时点 · {chapterN === 0 ? '前史' : `第 ${chapterN} 章`}
        </Text>
      </Stack>

      <Stack className="tl-scroll" direction="vertical">
        <svg
          className="tl-svg"
          viewBox={`0 0 ${VIEW_WIDTH} ${height}`}
          role="img"
          aria-label="设定时间轴">
          {/* 横轴刻度 */}
          {ticks.map((chapter) => (
            <g key={`tick-${chapter}`}>
              <line
                className="tl-tick"
                x1={x(chapter)}
                x2={x(chapter)}
                y1={AXIS_Y}
                y2={height - 6}
              />
              <text className="tl-tick-label" x={x(chapter)} y={AXIS_Y - 6}>
                {chapter === 0 ? '前史' : `第 ${chapter} 章`}
              </text>
            </g>
          ))}

          {/* 当前时点 N 的游标线 */}
          <line
            className="tl-cursor"
            x1={x(chapterN)}
            x2={x(chapterN)}
            y1={AXIS_Y - 4}
            y2={height - 6}
          />

          {/* 事件道：刻度点，悬浮显示详情 */}
          {shownEvents.map((event, index) => {
            const chapter = event.chapterIndex ?? 0;
            return (
              <g key={`event-${event.id}`} className="tl-event">
                <title>
                  {`${event.entityName} · ${event.title}\n${
                    event.chapterIndex === null
                      ? '前史'
                      : `第 ${event.chapterIndex} 章`
                  }${event.storyTime ? ` · ${event.storyTime}` : ''}${
                    event.detail ? `\n${event.detail}` : ''
                  }`}
                </title>
                <circle
                  className={`tl-dot${event.kind === 'death' || event.kind === 'fall' ? ' is-terminal' : ''}`}
                  cx={x(chapter)}
                  cy={EVENT_LANE_Y + (index % 3) * 12}
                  r={4}
                />
              </g>
            );
          })}
          <text className="tl-lane-label" x={4} y={EVENT_LANE_Y + 18}>
            事件
          </text>

          {/* 实体道：生命周期横条 */}
          {rows.map((row, index) => {
            const y = ENTITY_LANE_Y + index * ROW_HEIGHT;
            return (
              <g key={`entity-${row.entity.id}`}>
                <text className="tl-row-label" x={4} y={y + ROW_HEIGHT / 2 + 3}>
                  {row.entity.name}
                </text>
                <rect
                  className={`tl-bar${row.upcoming ? ' is-upcoming' : ''}${row.gone ? ' is-gone' : ''}`}
                  x={x(row.start)}
                  y={y + (ROW_HEIGHT - BAR_HEIGHT) / 2}
                  width={Math.max(x(row.end) - x(row.start), 3)}
                  height={BAR_HEIGHT}
                  rx={5}
                  style={{ fill: CATEGORY_ACCENT[row.entity.category] }}
                >
                  <title>
                    {`${row.entity.name}（${CATEGORY_LABEL[row.entity.category]}）\n${
                      row.upcoming
                        ? `第 ${row.start} 章后才登场`
                        : `第 ${row.start} 章 → ${row.gone ? `第 ${row.end} 章退场` : '第 N 章仍在场'}`
                    }${row.entity.summary ? `\n${row.entity.summary}` : ''}`}
                  </title>
                </rect>
              </g>
            );
          })}
          {rows.length === 0 ? (
            <text className="tl-lane-label" x={PAD_LEFT} y={ENTITY_LANE_Y + 10}>
              {selectedId ? '所选实体不是角色，暂无生命周期条' : '还没有角色实体'}
            </text>
          ) : null}

          {/* 关系道：有效期横条 */}
          {relationRows.map((row, index) => {
            const y =
              ENTITY_LANE_Y + rows.length * ROW_HEIGHT + 12 + index * RELATION_ROW_HEIGHT;
            return (
              <g key={`relation-${row.relation.id}`}>
                <text className="tl-row-label" x={4} y={y + RELATION_ROW_HEIGHT / 2 + 3}>
                  {`${row.relation.fromName} ⇄ ${row.relation.toName}`}
                </text>
                <rect
                  className={`tl-relation-bar${row.expired ? ' is-gone' : ''}`}
                  x={x(row.start)}
                  y={y + (RELATION_ROW_HEIGHT - 8) / 2}
                  width={Math.max(x(row.end) - x(row.start), 3)}
                  height={8}
                  rx={4}
                  style={{ fill: RELATION_ACCENT[row.relation.kind] ?? RELATION_ACCENT.social }}
                >
                  <title>
                    {`${row.relation.fromName} ⇄ ${row.relation.toName} · ${row.relation.relation}\n第 ${row.relation.fromChapter} 章${
                      row.relation.toChapter === null
                        ? '起至今'
                        : ` 至 第 ${row.relation.toChapter} 章`
                    }`}
                  </title>
                </rect>
              </g>
            );
          })}
        </svg>
      </Stack>
    </Stack>
  );
}
