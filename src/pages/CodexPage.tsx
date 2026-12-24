import { useEffect, useMemo, useState, type CSSProperties } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { TextInput } from '@astryxdesign/core/TextInput';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import {
  Bars3BottomLeftIcon,
  BookOpenIcon,
  PlusIcon,
  TrashIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { Token } from '@astryxdesign/core/Token';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../api/client';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useCodexStore } from '../stores/codexStore';
import { CATEGORY_LABEL } from '../components/codexLabels';
import { ToneBadge, type BadgeColor } from '../components/ToneBadge';
import { HeaderDivider } from '../components/HeaderDivider';
import { CodexGraph } from '../components/CodexGraph';
import { CodexTimeline } from '../components/CodexTimeline';
import type {
  CodexCategory,
  CodexEntry,
  CodexEntity,
  CodexEvent,
  CodexRelation,
} from '../api/types';

const CATEGORIES = Object.entries(CATEGORY_LABEL) as [CodexCategory, string][];

/** 条目生效区间 → 展示行：无区间约束时不显示。 */
function entryIntervalLine(entry: CodexEntry): string {
  const { fromChapter, toChapter } = entry;
  if (fromChapter > 0 && toChapter != null) return `第 ${fromChapter}–${toChapter} 章生效`;
  if (fromChapter > 0) return `第 ${fromChapter} 章起生效`;
  if (toChapter != null) return `生效至第 ${toChapter} 章（含）`;
  return '';
}

const ENTRY_KIND_LABEL: Record<string, string> = {
  profile: '描述',
  rule: '规则',
  style: '文风',
  note: '笔记',
};
const RELATION_KIND_LABEL: Record<string, string> = {
  kinship: '亲缘',
  belonging: '隶属',
  alliance: '同盟',
  hostile: '敌对',
  social: '其他',
};
const EVENT_KIND_LABEL: Record<string, string> = {
  found: '建立',
  fall: '覆灭',
  death: '死亡',
  join: '加入',
  leave: '离开',
  breakthrough: '突破',
  custom: '事件',
};

/** 类别 / 条目 / 关系 / 历程 → Semi 色卡色系：卡片底色跟随同色（同提案卡方案）。 */
const CATEGORY_TONE: Record<CodexCategory, BadgeColor> = {
  character: 'violet',
  faction: 'blue',
  location: 'teal',
  item: 'orange',
  creature: 'green',
  concept: 'cyan',
};
const ENTRY_KIND_TONE: Record<string, BadgeColor> = {
  profile: 'green',
  rule: 'blue',
  style: 'violet',
  note: 'amber',
};
const RELATION_KIND_TONE: Record<string, BadgeColor> = {
  kinship: 'pink',
  belonging: 'blue',
  alliance: 'green',
  hostile: 'red',
  social: 'amber',
};
const EVENT_KIND_TONE: Record<string, BadgeColor> = {
  found: 'green',
  fall: 'red',
  death: 'pink',
  join: 'teal',
  leave: 'orange',
  breakthrough: 'violet',
  custom: 'cyan',
};

/** Semi 色系 → Token 内置色（别名标签用，Token 的色板命名略有不同）。 */
const TONE_TOKEN_COLOR: Record<
  BadgeColor,
  'red' | 'orange' | 'yellow' | 'green' | 'teal' | 'cyan' | 'blue' | 'purple' | 'pink' | 'gray'
> = {
  violet: 'purple',
  blue: 'blue',
  green: 'green',
  amber: 'yellow',
  pink: 'pink',
  cyan: 'cyan',
  teal: 'teal',
  orange: 'orange',
  red: 'red',
};

type DetailTab = 'entries' | 'relations' | 'events';
/** 主视图：实体详情 / 关系图谱 / 时间轴。 */
type CodexView = 'entity' | 'graph' | 'timeline';

/** 卡片详情弹窗的数据：只读展示 + 删除入口，不允许手动编辑。 */
type CardDetail =
  | { type: 'entry'; item: CodexEntry }
  | { type: 'relation'; item: CodexRelation }
  | { type: 'event'; item: CodexEvent };

function sectionLabel(text: string) {
  return (
    <Stack className="side-section-head" direction="horizontal" vAlign="center">
      <Text type="label" color="secondary">
        {text}
      </Text>
    </Stack>
  );
}

/** 详情卡：底色走 Semi 色卡（--card-tone/-deep 由组件传入），无边框，同提案卡方案。
    布局：标题在左、徽标在右，下面两行描述，删除按钮固定右下角。 */
function DetailCard({
  tone,
  badge,
  title,
  lines,
  onOpen,
  onDelete,
}: {
  tone: BadgeColor;
  badge: string;
  title: string;
  /** 描述行：最多两行，空串跳过；长文本三行截断，完整内容在详情弹窗里看。 */
  lines: string[];
  onOpen: () => void;
  onDelete: () => void;
}) {
  return (
    <Stack
      className="codex-card codex-grid-card"
      direction="vertical"
      gap={1}
      onClick={onOpen}
      style={
        {
          '--card-tone': `rgba(var(--semi-${tone}-0), 1)`,
          '--card-tone-deep': `rgba(var(--semi-${tone}-8), 1)`,
        } as CSSProperties
      }>
      <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
        <Text type="body" weight="medium" className="codex-card-title">
          {title}
        </Text>
        <ToneBadge color={tone} label={badge} />
      </Stack>
      {lines.filter(Boolean).map((line) => (
        <Text key={line} type="supporting" color="secondary" className="codex-card-preview">
          {line}
        </Text>
      ))}
      <Stack className="codex-card-foot" direction="horizontal" hAlign="end">
        <Button
          label="删除"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="删除"
          icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
          onClick={(event) => {
            // 不让删除冒泡成「打开详情」。
            event.stopPropagation();
            onDelete();
          }}
        />
      </Stack>
    </Stack>
  );
}

/** 设定集页：实体列表 + 详情（条目 / 关系 / 历程）。数据全部来自 codexStore。
    手动创建/编辑不开放入口：设定改动统一走 AI 提案确认，避免剧情前后不一致。 */
export function CodexPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const entities = useCodexStore((state) => state.entities);
  const entries = useCodexStore((state) => state.entries);
  const relations = useCodexStore((state) => state.relations);
  const events = useCodexStore((state) => state.events);
  const isLoading = useCodexStore((state) => state.isLoading);
  const error = useCodexStore((state) => state.error);
  const loadBook = useCodexStore((state) => state.loadBook);
  // 别名管理走 saveEntity 整体更新（别名只影响召回，不影响剧情内容，允许手动改）。
  const saveEntity = useCodexStore((state) => state.saveEntity);
  const deleteEntity = useCodexStore((state) => state.deleteEntity);
  const deleteEntry = useCodexStore((state) => state.deleteEntry);
  const deleteRelation = useCodexStore((state) => state.deleteRelation);
  const deleteEvent = useCodexStore((state) => state.deleteEvent);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [detailTab, setDetailTab] = useState<DetailTab>('entries');
  // 图谱/时间轴共用的章节时点：null 表示跟随最新章。
  const [view, setView] = useState<CodexView>('entity');
  // 左侧实体列表折叠：仅由主面板右上角的按钮控制（与工作台列表同口径）。
  const [isListCollapsed, setIsListCollapsed] = useState(false);
  // 卡片详情弹窗：只读展示 + 删除，不给编辑。
  const [cardDetail, setCardDetail] = useState<CardDetail | null>(null);
  // 别名标签管理：新增输入框的内容 + 输入框是否展开（点 + 展开，同时按钮变 ✓）。
  const [aliasInput, setAliasInput] = useState('');
  const [isAddingAlias, setIsAddingAlias] = useState(false);
  const showToast = useToast();

  // 换书时在 render 期重置选中态，避免 effect 内 setState。
  const [loadedBookId, setLoadedBookId] = useState<string | null>(book?.id ?? null);
  const currentBookId = book?.id ?? null;
  if (currentBookId !== loadedBookId) {
    setLoadedBookId(currentBookId);
    setSelectedId(null);
  }

  useEffect(() => {
    void loadBook(currentBookId);
  }, [currentBookId, loadBook]);

  const selected = entities.find((entity) => entity.id === selectedId) ?? null;

  const filtered = useMemo(() => {
    const keyword = search.trim().toLowerCase();
    return entities.filter((entity) => {
      if (!keyword) return true;
      return (
        entity.name.toLowerCase().includes(keyword) ||
        entity.aliases.some((alias) => alias.toLowerCase().includes(keyword)) ||
        entity.summary.toLowerCase().includes(keyword)
      );
    });
  }, [entities, search]);

  const grouped = useMemo(() => {
    return CATEGORIES.map(([category]) => ({
      category,
      items: filtered.filter((entity) => entity.category === category),
    })).filter((group) => group.items.length > 0);
  }, [filtered]);

  const entityEntries = (entityId: string) =>
    entries.filter((entry) => entry.entityId === entityId);
  const bookEntries = entries.filter(
    (entry: CodexEntry) => entry.entityId === null,
  );
  const validRelations = relations.filter(
    (relation: CodexRelation) => relation.toChapter === null,
  );
  const historyRelations = relations.filter(
    (relation: CodexRelation) => relation.toChapter !== null,
  );
  const entityEvents = selected
    ? events.filter((event) => event.entityId === selected.id)
    : [];

  // 图谱/时间轴的滑动条范围：全部事件与关系覆盖到的最大章号。
  const maxChapter = useMemo(
    () =>
      Math.max(
        0,
        ...events.map((event) => event.chapterIndex ?? 0),
        ...relations.map((relation) =>
          Math.max(relation.fromChapter, relation.toChapter ?? 0),
        ),
      ),
    [events, relations],
  );
  // 章节时点滑杆暂未启用，时点固定跟随最新章。
  const effectiveN = maxChapter;

  const removeEntity = async (id: string) => {
    await deleteEntity(id);
    if (selectedId === id) setSelectedId(null);
  };

  /** 别名只影响正文召回匹配，不进剧情内容，允许手动增删（其余字段仍只走提案）。 */
  const updateAliases = async (
    entity: CodexEntity,
    aliases: string[],
    successText: string,
  ) => {
    if (!book) return;
    try {
      await saveEntity(book.id, {
        id: entity.id,
        category: entity.category,
        name: entity.name,
        aliases,
        summary: entity.summary,
        isPinned: entity.isPinned,
      });
      showToast({ body: successText, type: 'info', uniqueID: 'codex-alias' });
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-alias' });
    }
  };

  const submitAlias = (entity: CodexEntity) => {
    const alias = aliasInput.trim();
    if (!alias) return;
    if (alias === entity.name || entity.aliases.includes(alias)) {
      showToast({
        body: `「${alias}」已是名称或别名，不用重复添加。`,
        type: 'info',
        uniqueID: 'codex-alias',
      });
      // 重复时输入框留在原地，方便改词重试。
      return;
    }
    setAliasInput('');
    setIsAddingAlias(false);
    void updateAliases(entity, [...entity.aliases, alias], `已添加别名「${alias}」`);
  };

  const removeAlias = (entity: CodexEntity, alias: string) => {
    void updateAliases(
      entity,
      entity.aliases.filter((item) => item !== alias),
      `已删除别名「${alias}」`,
    );
  };

  /** 弹窗里的删除：删完关弹窗。 */
  const removeCardDetail = async () => {
    if (!cardDetail) return;
    const { type, item } = cardDetail;
    setCardDetail(null);
    if (type === 'entry') await deleteEntry(item.id);
    else if (type === 'relation') await deleteRelation(item.id);
    else await deleteEvent(item.id);
  };

  if (!book) {
    return (
      <Stack className="page-root codex-page" direction="horizontal">
        <Card className="stage-card" padding={0} elevation="low">
          <Stack className="stage-body" hAlign="center" vAlign="center">
            <Stack className="empty-card" direction="vertical" gap={2} hAlign="center">
              <Icon icon={BookOpenIcon} size="md" color="secondary" />
              <h3>还没有选中的书</h3>
              <Text type="supporting" color="secondary">
                从顶栏「选书」里挑一本，设定集会跟着书走。
              </Text>
            </Stack>
          </Stack>
        </Card>
      </Stack>
    );
  }

  let detailBody;
  if (!selected) {
    detailBody = (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          {entities.length === 0
            ? '这本书还没有设定实体。在工作台用「取设定」扫描本章，或在对话里让 AI 提议新设定。'
            : '从左侧选一个实体查看条目、关系与历程。'}
        </Text>
      </Stack>
    );
  } else {
    const selectedEntries = entityEntries(selected.id);
    const selectedValidRelations = validRelations.filter(
      (relation) =>
        relation.fromId === selected.id || relation.toId === selected.id,
    );
    const selectedHistoryRelations = historyRelations.filter(
      (relation) =>
        relation.fromId === selected.id || relation.toId === selected.id,
    );
    const tone = CATEGORY_TONE[selected.category];

    detailBody = (
      <Stack direction="vertical" gap={2}>
        {/* 实体 Banner：底色跟类别同色系（同提案卡方案），删除入口收在右上角。 */}
        <Stack
          className="codex-card codex-banner"
          direction="vertical"
          gap={1}
          style={
            {
              '--card-tone': `rgba(var(--semi-${tone}-0), 1)`,
              '--card-tone-deep': `rgba(var(--semi-${tone}-8), 1)`,
            } as CSSProperties
          }>
          <Stack direction="horizontal" gap={2} vAlign="center" hAlign="between">
            <Stack direction="horizontal" gap={1.5} vAlign="center">
              <Text type="body" weight="medium">
                {selected.name}
              </Text>
              <ToneBadge color={tone} label={CATEGORY_LABEL[selected.category]} />
              {selected.isPinned ? (
                <ToneBadge color="amber" label="常驻" />
              ) : null}
            </Stack>
            <Button
              label="删除实体"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="删除实体"
              icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
              onClick={() => void removeEntity(selected.id)}
            />
          </Stack>
          {/* 别名标签管理：Token 可删；点 + 才出输入框，+ 同时变 ✓，回车或 ✓ 提交。 */}
          <Stack
            className="codex-alias-row"
            direction="horizontal"
            gap={1}
            vAlign="center">
            {selected.aliases.map((alias) => (
              <Token
                key={alias}
                label={alias}
                size="sm"
                color={TONE_TOKEN_COLOR[tone]}
                onRemove={() => void removeAlias(selected, alias)}
              />
            ))}
            {isAddingAlias ? (
              <>
                <TextInput
                  label="新增别名"
                  isLabelHidden
                  size="sm"
                  value={aliasInput}
                  onChange={setAliasInput}
                  onEnter={() => submitAlias(selected)}
                  hasAutoFocus
                  placeholder="回车确认"
                  width={100}
                />
                <Button
                  label="取消添加别名"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="取消添加"
                  icon={<Icon icon={XMarkIcon} size="xsm" color="inherit" />}
                  onClick={() => {
                    setAliasInput('');
                    setIsAddingAlias(false);
                  }}
                />
              </>
            ) : (
              <>
                {selected.aliases.length === 0 ? (
                  <Text type="supporting" color="secondary">
                    暂无别名，点击右侧加号以添加
                  </Text>
                ) : null}
                <Button
                  label="添加别名"
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  tooltip="添加别名"
                  icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
                  onClick={() => setIsAddingAlias(true)}
                />
              </>
            )}
          </Stack>
          {selected.summary ? (
            <Text type="supporting" color="secondary">
              {selected.summary}
            </Text>
          ) : null}
        </Stack>

        <SegmentedControl
          size="sm"
          value={detailTab}
          onChange={(value) => setDetailTab(value as DetailTab)}
          label="详情视图">
          <SegmentedControlItem value="entries" label="条目" />
          <SegmentedControlItem value="relations" label="关系" />
          <SegmentedControlItem value="events" label="历程" />
        </SegmentedControl>

        {detailTab === 'entries' ? (
          <>
            {bookEntries.length > 0 ? (
              <>
                {sectionLabel('全书条目')}
                <Stack className="codex-grid" direction="horizontal" gap={2}>
                  {bookEntries.map((entry) => (
                    <DetailCard
                      key={entry.id}
                      tone={ENTRY_KIND_TONE[entry.kind] ?? 'amber'}
                      badge={ENTRY_KIND_LABEL[entry.kind] ?? entry.kind}
                      title={entry.title}
                      lines={[
                        entry.content,
                        entry.isPinned ? '常驻 · 每次生成必注入' : '',
                        entryIntervalLine(entry),
                      ]}
                      onOpen={() =>
                        setCardDetail({ type: 'entry', item: entry })
                      }
                      onDelete={() => void deleteEntry(entry.id)}
                    />
                  ))}
                </Stack>
              </>
            ) : null}
            {sectionLabel(
              `本实体条目 · ${selectedEntries.length}`,
            )}
            {selectedEntries.length === 0 ? (
              <Text type="supporting" color="secondary">
                还没有条目。可在工作台「取设定」或对话提案里补充。
              </Text>
            ) : (
              <Stack className="codex-grid" direction="horizontal" gap={2}>
                {selectedEntries.map((entry) => (
                  <DetailCard
                    key={entry.id}
                    tone={ENTRY_KIND_TONE[entry.kind] ?? 'amber'}
                    badge={ENTRY_KIND_LABEL[entry.kind] ?? entry.kind}
                    title={entry.title}
                    lines={[
                      entry.content,
                      entry.isPinned ? '常驻 · 每次生成必注入' : '',
                      entryIntervalLine(entry),
                    ]}
                    onOpen={() => setCardDetail({ type: 'entry', item: entry })}
                    onDelete={() => void deleteEntry(entry.id)}
                  />
                ))}
              </Stack>
            )}
          </>
        ) : null}

        {detailTab === 'relations' ? (
          <>
            {sectionLabel('当前有效')}
            {selectedValidRelations.length === 0 ? (
              <Text type="supporting" color="secondary">
                没有当前有效的关系。
              </Text>
            ) : (
              <Stack className="codex-grid" direction="horizontal" gap={2}>
                {selectedValidRelations.map((relation) => (
                  <DetailCard
                    key={relation.id}
                    tone={RELATION_KIND_TONE[relation.kind] ?? 'amber'}
                    badge={
                      RELATION_KIND_LABEL[relation.kind] ?? relation.kind
                    }
                    title={`${relation.fromName} ⇄ ${relation.toName}`}
                    lines={[
                      `${relation.relation} · 自第 ${relation.fromChapter} 章起`,
                      relation.note,
                    ]}
                    onOpen={() =>
                      setCardDetail({ type: 'relation', item: relation })
                    }
                    onDelete={() => void deleteRelation(relation.id)}
                  />
                ))}
              </Stack>
            )}
            {selectedHistoryRelations.length > 0 ? (
              <>
                {sectionLabel('历史失效')}
                <Stack className="codex-grid" direction="horizontal" gap={2}>
                  {selectedHistoryRelations.map((relation) => (
                    <DetailCard
                      key={relation.id}
                      tone={RELATION_KIND_TONE[relation.kind] ?? 'amber'}
                      badge={
                        RELATION_KIND_LABEL[relation.kind] ?? relation.kind
                      }
                      title={`${relation.fromName} ⇄ ${relation.toName}`}
                      lines={[
                        `${relation.relation} · 第 ${relation.fromChapter}-${relation.toChapter} 章（已失效）`,
                        relation.note,
                      ]}
                      onOpen={() =>
                        setCardDetail({ type: 'relation', item: relation })
                      }
                      onDelete={() => void deleteRelation(relation.id)}
                    />
                  ))}
                </Stack>
              </>
            ) : null}
          </>
        ) : null}

        {detailTab === 'events' ? (
          <>
            {sectionLabel('历程')}
            {entityEvents.length === 0 ? (
              <Text type="supporting" color="secondary">
                还没有历程事件。
              </Text>
            ) : (
              <Stack className="codex-grid" direction="horizontal" gap={2}>
                {entityEvents.map((event) => (
                  <DetailCard
                    key={event.id}
                    tone={EVENT_KIND_TONE[event.kind] ?? 'cyan'}
                    badge={EVENT_KIND_LABEL[event.kind] ?? event.kind}
                    title={event.title}
                    lines={[
                      event.detail,
                      `${
                        event.chapterIndex === null
                          ? '前史'
                          : `第 ${event.chapterIndex} 章`
                      }${event.storyTime ? ` · ${event.storyTime}` : ''}`,
                    ]}
                    onOpen={() => setCardDetail({ type: 'event', item: event })}
                    onDelete={() => void deleteEvent(event.id)}
                  />
                ))}
              </Stack>
            )}
          </>
        ) : null}
      </Stack>
    );
  }

  return (
    <Stack className="page-root codex-page" direction="horizontal">
      <Card className="stage-card" padding={0} elevation="low">
        {/* 侧栏拉通卡片全高：左列是设定列表，右列（顶栏 + 内容区）随折叠动画换位。 */}
        <Stack className="stage-body codex-shell" direction="horizontal">
          <Stack
            className={`codex-sidebar${isListCollapsed ? ' is-collapsed' : ''}`}
            direction="vertical"
            aria-hidden={isListCollapsed}>
            <Stack className="codex-list" direction="vertical" gap={1}>
              <TextInput
                label="搜索实体"
                isLabelHidden
                value={search}
                onChange={setSearch}
                placeholder="搜索名称、别名或简介…"
              />
              {isLoading ? (
                <Text type="supporting" color="secondary">
                  加载中…
                </Text>
              ) : grouped.length === 0 ? (
                <Text type="supporting" color="secondary">
                  还没有实体。
                </Text>
              ) : (
                grouped.map((group) => (
                  <Stack key={group.category} direction="vertical" gap={0}>
                    {sectionLabel(`${CATEGORY_LABEL[group.category]} · ${group.items.length}`)}
                    <List density="compact" edge="outset">
                      {group.items.map((entity) => (
                        <ListItem
                          key={entity.id}
                          itemKey={entity.id}
                          isSelected={entity.id === selectedId}
                          label={entity.isPinned ? `${entity.name} · 常驻` : entity.name}
                          onClick={() => {
                            setSelectedId(entity.id);
                            setDetailTab('entries');
                            setAliasInput('');
                            setIsAddingAlias(false);
                          }}
                        />
                      ))}
                    </List>
                  </Stack>
                ))
              )}
            </Stack>
            {/* 折叠按钮固定在侧栏底部；折叠后整个侧栏彻底消失，入口换到顶栏。 */}
            <Stack className="codex-side-foot" vAlign="center">
              <Button
                label="收起列表"
                isIconOnly
                size="sm"
                variant="ghost"
                tooltip="收起列表"
                icon={<Icon icon={Bars3BottomLeftIcon} size="xsm" color="inherit" />}
                onClick={() => setIsListCollapsed(true)}
              />
            </Stack>
          </Stack>

          <Stack className="codex-main" direction="vertical">
            <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
              {isListCollapsed ? (
                <>
                  <Button
                    label="展开列表"
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    tooltip="展开列表"
                    icon={<Icon icon={Bars3BottomLeftIcon} size="xsm" color="inherit" />}
                    onClick={() => setIsListCollapsed(false)}
                  />
                  <HeaderDivider className="codex-head-sep" />
                </>
              ) : null}
              <Text type="supporting" color="secondary">
                《{book.title}》
              </Text>
              <Text type="supporting" color="secondary">
                丨
              </Text>
              <Text type="supporting" color="secondary">
                {entities.length} 个实体
              </Text>
              <Stack className="spacer" />
              <SegmentedControl
                size="sm"
                value={view}
                onChange={(value) => setView(value as CodexView)}
                label="设定视图">
                <SegmentedControlItem value="entity" label="实体" />
                <SegmentedControlItem value="graph" label="图谱" />
                <SegmentedControlItem value="timeline" label="时间轴" />
              </SegmentedControl>
              {/* 时点章节滑杆暂时下线：图谱/时间轴跟随最新章。
              {view !== 'entity' ? (
                <Stack className="codex-chapter-slider" direction="horizontal">
                  <Slider
                    label="时点章节"
                    isLabelHidden
                    value={effectiveN}
                    min={0}
                    max={Math.max(maxChapter, 1)}
                    onChange={setChapterN}
                    valueDisplay="none"
                    formatValue={(value) => (value === 0 ? '前史' : `第 ${value} 章`)}
                  />
                  <Text type="supporting" color="secondary">
                    {effectiveN === 0 ? '前史' : `第 ${effectiveN} 章`}
                  </Text>
                </Stack>
              ) : null}
              */}
            </Stack>

            {error ? (
              <Text type="supporting" color="secondary">
                {error}
              </Text>
            ) : null}

            <Stack
              className={`codex-detail${isListCollapsed ? ' is-collapsed' : ''}`}
              direction="vertical">
              {view === 'graph' ? (
                <CodexGraph
                  entities={entities}
                  relations={relations}
                  events={events}
                  chapterN={effectiveN}
                  selectedId={selectedId}
                  onSelect={setSelectedId}
                />
              ) : view === 'timeline' ? (
                <CodexTimeline
                  entities={entities}
                  relations={relations}
                  events={events}
                  chapterN={effectiveN}
                  selectedId={selectedId}
                />
              ) : (
                detailBody
              )}
            </Stack>
          </Stack>
        </Stack>
      </Card>

      {/* 卡片详情弹窗：只读 + 删除，不给编辑入口。 */}
      <Dialog
        isOpen={cardDetail !== null}
        onOpenChange={(open) => !open && setCardDetail(null)}
        width={520}
        padding={4}
        purpose="form">
        {cardDetail ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={
                cardDetail.type === 'relation'
                  ? `${cardDetail.item.fromName} ⇄ ${cardDetail.item.toName}`
                  : cardDetail.item.title
              }
              subtitle={
                cardDetail.type === 'entry'
                  ? `条目 · ${ENTRY_KIND_LABEL[cardDetail.item.kind] ?? cardDetail.item.kind}`
                  : cardDetail.type === 'relation'
                    ? `关系 · ${RELATION_KIND_LABEL[cardDetail.item.kind] ?? cardDetail.item.kind}`
                    : `历程 · ${EVENT_KIND_LABEL[cardDetail.item.kind] ?? cardDetail.item.kind}`
              }
              onOpenChange={(open) => !open && setCardDetail(null)}
              hasDivider
            />
            {cardDetail.type === 'entry' ? (
              <>
                <Text type="body">{cardDetail.item.content || '（无内容）'}</Text>
                {cardDetail.item.isPinned ? (
                  <Text type="supporting" color="secondary">
                    常驻 · 每次生成必注入
                  </Text>
                ) : null}
              </>
            ) : cardDetail.type === 'relation' ? (
              <>
                <Text type="body">{cardDetail.item.relation}</Text>
                <Text type="supporting" color="secondary">
                  {cardDetail.item.toChapter === null
                    ? `当前有效 · 自第 ${cardDetail.item.fromChapter} 章起`
                    : `已失效 · 第 ${cardDetail.item.fromChapter}-${cardDetail.item.toChapter} 章`}
                </Text>
                {cardDetail.item.note ? (
                  <Text type="supporting" color="secondary">
                    备注：{cardDetail.item.note}
                  </Text>
                ) : null}
              </>
            ) : (
              <>
                <Text type="body">{cardDetail.item.detail || '（无详情）'}</Text>
                <Text type="supporting" color="secondary">
                  {cardDetail.item.chapterIndex === null
                    ? '前史 · 开篇之前'
                    : `第 ${cardDetail.item.chapterIndex} 章`}
                  {cardDetail.item.storyTime ? ` · ${cardDetail.item.storyTime}` : ''}
                </Text>
              </>
            )}
            <Stack direction="horizontal" gap={2} hAlign="end">
              <Button label="关闭" size="sm" onClick={() => setCardDetail(null)} />
              <Button
                label={
                  cardDetail.type === 'entry'
                    ? '删除条目'
                    : cardDetail.type === 'relation'
                      ? '删除关系'
                      : '删除事件'
                }
                size="sm"
                variant="destructive"
                onClick={() => void removeCardDetail()}
              />
            </Stack>
          </Stack>
        ) : null}
      </Dialog>
    </Stack>
  );
}
