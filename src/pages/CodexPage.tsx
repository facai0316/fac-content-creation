import { useEffect, useMemo, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Selector } from '@astryxdesign/core/Selector';
// 时点章节滑杆暂时下线，恢复时取消注释。
// import { Slider } from '@astryxdesign/core/Slider';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import {
  Bars3BottomLeftIcon,
  BookOpenIcon,
  PlusIcon,
  TrashIcon,
} from '@heroicons/react/24/outline';
import {
  selectSelectedBook,
  useWorkspaceStore,
} from '../stores/workspaceStore';
import { useCodexStore } from '../stores/codexStore';
import { CATEGORY_LABEL } from '../components/codexLabels';
import { CodexGraph } from '../components/CodexGraph';
import { CodexTimeline } from '../components/CodexTimeline';
import type {
  CodexCategory,
  CodexEntry,
  CodexRelation,
} from '../api/types';

const CATEGORIES = Object.entries(CATEGORY_LABEL) as [CodexCategory, string][];
const CATEGORY_OPTIONS = CATEGORIES.map(([value, label]) => ({ value, label }));
const ENTRY_KIND_OPTIONS = [
  { value: 'profile', label: '描述' },
  { value: 'rule', label: '规则' },
  { value: 'style', label: '文风' },
  { value: 'note', label: '笔记' },
];
const RELATION_KIND_OPTIONS = [
  { value: 'kinship', label: '亲缘' },
  { value: 'belonging', label: '隶属' },
  { value: 'alliance', label: '同盟' },
  { value: 'hostile', label: '敌对' },
  { value: 'social', label: '其他' },
];
const EVENT_KIND_OPTIONS = [
  { value: 'found', label: '建立' },
  { value: 'fall', label: '覆灭' },
  { value: 'death', label: '死亡' },
  { value: 'join', label: '加入' },
  { value: 'leave', label: '离开' },
  { value: 'breakthrough', label: '突破' },
  { value: 'custom', label: '事件' },
];

type DetailTab = 'entries' | 'relations' | 'events';
/** 主视图：实体详情 / 关系图谱 / 时间轴。 */
type CodexView = 'entity' | 'graph' | 'timeline';

function sectionLabel(text: string) {
  return (
    <Stack className="side-section-head" direction="horizontal" vAlign="center">
      <Text type="label" color="secondary">
        {text}
      </Text>
    </Stack>
  );
}

function DeleteButton({ label, onDelete }: { label: string; onDelete: () => void }) {
  return (
    <Button
      label={label}
      isIconOnly
      size="sm"
      variant="ghost"
      tooltip={label}
      icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
      onClick={onDelete}
    />
  );
}

/** 设定集页：实体列表 + 详情（条目 / 关系 / 历程）。数据全部来自 codexStore。 */
export function CodexPage() {
  const book = useWorkspaceStore(selectSelectedBook);
  const entities = useCodexStore((state) => state.entities);
  const entries = useCodexStore((state) => state.entries);
  const relations = useCodexStore((state) => state.relations);
  const events = useCodexStore((state) => state.events);
  const isLoading = useCodexStore((state) => state.isLoading);
  const error = useCodexStore((state) => state.error);
  const loadBook = useCodexStore((state) => state.loadBook);
  const saveEntity = useCodexStore((state) => state.saveEntity);
  const deleteEntity = useCodexStore((state) => state.deleteEntity);
  const saveEntry = useCodexStore((state) => state.saveEntry);
  const deleteEntry = useCodexStore((state) => state.deleteEntry);
  const saveRelation = useCodexStore((state) => state.saveRelation);
  const deleteRelation = useCodexStore((state) => state.deleteRelation);
  const saveEvent = useCodexStore((state) => state.saveEvent);
  const deleteEvent = useCodexStore((state) => state.deleteEvent);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [search, setSearch] = useState('');
  const [detailTab, setDetailTab] = useState<DetailTab>('entries');
  // 图谱/时间轴共用的章节时点：null 表示跟随最新章。
  const [view, setView] = useState<CodexView>('entity');
  // 左侧实体列表折叠：仅由主面板右上角的按钮控制（与工作台列表同口径）。
  const [isListCollapsed, setIsListCollapsed] = useState(false);

  // 换书时在 render 期重置选中态，避免 effect 内 setState。
  const [loadedBookId, setLoadedBookId] = useState<string | null>(book?.id ?? null);
  const currentBookId = book?.id ?? null;
  if (currentBookId !== loadedBookId) {
    setLoadedBookId(currentBookId);
    setSelectedId(null);
    setIsCreating(false);
  }

  useEffect(() => {
    void loadBook(currentBookId);
  }, [currentBookId, loadBook]);

  // 新建表单状态：统一在一处，保存后重置。
  const [newName, setNewName] = useState('');
  const [newAliases, setNewAliases] = useState('');
  const [newSummary, setNewSummary] = useState('');
  const [newCategory, setNewCategory] = useState<CodexCategory>('character');
  const [newPinned, setNewPinned] = useState('no');

  // 条目 / 关系 / 历程的行内新建表单。
  const [entryKind, setEntryKind] = useState('profile');
  const [entryTitle, setEntryTitle] = useState('');
  const [entryContent, setEntryContent] = useState('');
  const [relationTo, setRelationTo] = useState<string | null>(null);
  const [relationName, setRelationName] = useState('');
  const [relationKind, setRelationKind] = useState('social');
  const [relationChapter, setRelationChapter] = useState('1');
  const [eventKind, setEventKind] = useState('custom');
  const [eventTitle, setEventTitle] = useState('');
  const [eventDetail, setEventDetail] = useState('');
  const [eventChapter, setEventChapter] = useState('');
  const [eventTime, setEventTime] = useState('');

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

  const createEntity = async () => {
    if (!book) return;
    const entity = await saveEntity(book.id, {
      id: null,
      category: newCategory,
      name: newName,
      aliases: newAliases.split(/[,，]/).map((alias) => alias.trim()).filter(Boolean),
      summary: newSummary,
      isPinned: newPinned === 'yes',
    });
    setIsCreating(false);
    setNewName('');
    setNewAliases('');
    setNewSummary('');
    setSelectedId(entity.id);
  };

  const removeEntity = async (id: string) => {
    await deleteEntity(id);
    if (selectedId === id) setSelectedId(null);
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

  const entitySelectorOptions = entities.map((entity) => ({
    value: entity.id,
    label: entity.name,
  }));

  let detailBody;
  if (isCreating) {
    detailBody = (
      <Stack className="codex-form" direction="vertical" gap={2}>
        {sectionLabel('新建实体')}
        <TextInput label="名称" value={newName} onChange={setNewName} />
        <TextInput
          label="别名"
          value={newAliases}
          onChange={setNewAliases}
          description="逗号分隔，用于正文召回匹配"
        />
        <TextInput label="一句话简介" value={newSummary} onChange={setNewSummary} />
        <Selector
          label="类别"
          options={CATEGORY_OPTIONS}
          value={newCategory}
          onChange={(value) => setNewCategory((value as CodexCategory) ?? 'character')}
        />
        <Selector
          label="常驻"
          options={[
            { value: 'yes', label: '是 · 每次生成必注入' },
            { value: 'no', label: '否' },
          ]}
          value={newPinned}
          onChange={(value) => setNewPinned(value ?? 'no')}
        />
        <Stack direction="horizontal" gap={2}>
          <Button
            label="保存"
            variant="primary"
            isDisabled={!newName.trim()}
            onClick={() => void createEntity()}
          />
          <Button label="取消" onClick={() => setIsCreating(false)} />
        </Stack>
      </Stack>
    );
  } else if (!selected) {
    detailBody = (
      <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          {entities.length === 0
            ? '这本书还没有设定实体。点右上角「新建实体」，或在工作台用「取设定」扫描本章。'
            : '从左侧选一个实体查看条目、关系与历程。'}
        </Text>
      </Stack>
    );
  } else {
    detailBody = (
      <Stack direction="vertical" gap={2}>
        <Stack direction="horizontal" gap={2} vAlign="center" hAlign="between">
          <Stack direction="horizontal" gap={2} vAlign="center">
            <Text type="body" weight="medium">
              {selected.name}
            </Text>
            <Text type="supporting" color="secondary">
              {CATEGORY_LABEL[selected.category]}
              {selected.isPinned ? ' · 常驻' : ''}
              {selected.aliases.length ? ` · 别名 ${selected.aliases.join('/')}` : ''}
            </Text>
          </Stack>
          <DeleteButton
            label="删除实体"
            onDelete={() => void removeEntity(selected.id)}
          />
        </Stack>
        {selected.summary ? (
          <Text type="supporting" color="secondary">
            {selected.summary}
          </Text>
        ) : null}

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
                <List density="compact" edge="outset">
                  {bookEntries.map((entry) => (
                    <ListItem
                      key={entry.id}
                      itemKey={entry.id}
                      label={`${entry.title}${entry.isPinned ? ' · 常驻' : ''}`}
                      endContent={
                        <DeleteButton
                          label="删除条目"
                          onDelete={() => void deleteEntry(entry.id)}
                        />
                      }
                    />
                  ))}
                </List>
              </>
            ) : null}
            {sectionLabel('本实体条目')}
            {entityEntries(selected.id).length === 0 ? (
              <Text type="supporting" color="secondary">
                还没有条目。
              </Text>
            ) : (
              <List density="compact" edge="outset">
                {entityEntries(selected.id).map((entry) => (
                  <ListItem
                    key={entry.id}
                    itemKey={entry.id}
                    label={`${entry.title}${entry.isPinned ? ' · 常驻' : ''}`}
                    endContent={
                      <DeleteButton
                        label="删除条目"
                        onDelete={() => void deleteEntry(entry.id)}
                      />
                    }
                  />
                ))}
              </List>
            )}
            {sectionLabel('新建条目')}
            <Stack className="codex-form" direction="vertical" gap={2}>
              <Selector
                label="类型"
                options={ENTRY_KIND_OPTIONS}
                value={entryKind}
                onChange={(value) => setEntryKind(value ?? 'profile')}
              />
              <TextInput label="标题" value={entryTitle} onChange={setEntryTitle} />
              <TextInput label="内容" value={entryContent} onChange={setEntryContent} />
              <Button
                label="添加条目"
                variant="primary"
                size="sm"
                isDisabled={!entryTitle.trim()}
                onClick={() => {
                  void saveEntry(book.id, {
                    id: null,
                    entityId: selected.id,
                    kind: entryKind,
                    title: entryTitle,
                    content: entryContent,
                  }).then(() => {
                    setEntryTitle('');
                    setEntryContent('');
                  });
                }}
              />
            </Stack>
          </>
        ) : null}

        {detailTab === 'relations' ? (
          <>
            {sectionLabel('当前有效')}
            {validRelations.filter(
              (relation) =>
                relation.fromId === selected.id || relation.toId === selected.id,
            ).length === 0 ? (
              <Text type="supporting" color="secondary">
                没有当前有效的关系。
              </Text>
            ) : (
              <List density="compact" edge="outset">
                {validRelations
                  .filter(
                    (relation) =>
                      relation.fromId === selected.id || relation.toId === selected.id,
                  )
                  .map((relation) => (
                    <ListItem
                      key={relation.id}
                      itemKey={relation.id}
                      label={`${relation.fromName} ⇄ ${relation.toName} · ${relation.relation}`}
                      endContent={
                        <DeleteButton
                          label="删除关系"
                          onDelete={() => void deleteRelation(relation.id)}
                        />
                      }
                    />
                  ))}
              </List>
            )}
            {historyRelations.filter(
              (relation) =>
                relation.fromId === selected.id || relation.toId === selected.id,
            ).length > 0 ? (
              <>
                {sectionLabel('历史失效')}
                <List density="compact" edge="outset">
                  {historyRelations
                    .filter(
                      (relation) =>
                        relation.fromId === selected.id || relation.toId === selected.id,
                    )
                    .map((relation) => (
                      <ListItem
                        key={relation.id}
                        itemKey={relation.id}
                        label={`${relation.fromName} ⇄ ${relation.toName} · ${relation.relation}（第 ${relation.fromChapter}-${relation.toChapter} 章）`}
                        endContent={
                          <DeleteButton
                            label="删除关系"
                            onDelete={() => void deleteRelation(relation.id)}
                          />
                        }
                      />
                    ))}
                </List>
              </>
            ) : null}
            {sectionLabel('新建关系')}
            <Stack className="codex-form" direction="vertical" gap={2}>
              <Selector
                label="一端"
                options={entitySelectorOptions}
                value={selected.id}
                isDisabled
              />
              <Selector
                label="另一端"
                options={entitySelectorOptions.filter(
                  (option) => option.value !== selected.id,
                )}
                value={relationTo ?? undefined}
                onChange={(value) => setRelationTo(value)}
              />
              <TextInput label="关系" value={relationName} onChange={setRelationName} />
              <Selector
                label="类型"
                options={RELATION_KIND_OPTIONS}
                value={relationKind}
                onChange={(value) => setRelationKind(value ?? 'social')}
              />
              <TextInput
                label="生效章节"
                value={relationChapter}
                onChange={setRelationChapter}
                description="0 表示开篇之前"
              />
              <Button
                label="添加关系"
                variant="primary"
                size="sm"
                isDisabled={!relationTo || !relationName.trim()}
                onClick={() => {
                  if (!relationTo) return;
                  void saveRelation(book.id, {
                    id: null,
                    fromId: selected.id,
                    toId: relationTo,
                    relation: relationName,
                    kind: relationKind,
                    fromChapter: Number.parseInt(relationChapter, 10) || 0,
                  }).then(() => {
                    setRelationTo(null);
                    setRelationName('');
                  });
                }}
              />
            </Stack>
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
              <List density="compact" edge="outset">
                {entityEvents.map((event) => (
                  <ListItem
                    key={event.id}
                    itemKey={event.id}
                    label={`${
                      event.chapterIndex === null
                        ? `${event.title}（前史）`
                        : `第 ${event.chapterIndex} 章 · ${event.title}`
                    }`}
                    endContent={
                      <DeleteButton
                        label="删除事件"
                        onDelete={() => void deleteEvent(event.id)}
                      />
                    }
                  />
                ))}
              </List>
            )}
            {sectionLabel('新建历程')}
            <Stack className="codex-form" direction="vertical" gap={2}>
              <Selector
                label="类型"
                options={EVENT_KIND_OPTIONS}
                value={eventKind}
                onChange={(value) => setEventKind(value ?? 'custom')}
              />
              <TextInput label="标题" value={eventTitle} onChange={setEventTitle} />
              <TextInput label="经过" value={eventDetail} onChange={setEventDetail} />
              <TextInput
                label="章节"
                value={eventChapter}
                onChange={setEventChapter}
                description="留空表示开篇前历史"
              />
              <TextInput
                label="故事内时间"
                value={eventTime}
                onChange={setEventTime}
                description="自由填写，如「历317年冬」"
              />
              <Button
                label="添加历程"
                variant="primary"
                size="sm"
                isDisabled={!eventTitle.trim()}
                onClick={() => {
                  void saveEvent(book.id, {
                    id: null,
                    entityId: selected.id,
                    kind: eventKind,
                    title: eventTitle,
                    detail: eventDetail,
                    chapterIndex: eventChapter.trim()
                      ? Number.parseInt(eventChapter, 10) || null
                      : null,
                    storyTime: eventTime,
                  }).then(() => {
                    setEventTitle('');
                    setEventDetail('');
                    setEventChapter('');
                    setEventTime('');
                  });
                }}
              />
            </Stack>
          </>
        ) : null}
      </Stack>
    );
  }

  return (
    <Stack className="page-root codex-page" direction="horizontal">
      <Card className="stage-card" padding={0} elevation="low">
        <Stack className="stage-body" direction="vertical">
          <Stack className="ws-header" direction="horizontal" gap={1.5} vAlign="center">
            <Text type="supporting" color="secondary">
              {book.title}
            </Text>
            <Text type="supporting" color="secondary">
              ·
            </Text>
            <Text type="supporting" color="secondary">
              设定集 {entities.length} 实体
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
            <Button
              label="新建实体"
              size="sm"
              variant="primary"
              icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
              onClick={() => {
                setView('entity');
                setIsCreating(true);
                setSelectedId(null);
              }}
            />
            <Button
              className={`wb-toggle${isListCollapsed ? '' : ' is-active'}`}
              label={isListCollapsed ? '展开列表' : '收起列表'}
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip={isListCollapsed ? '展开列表' : '收起列表'}
              icon={<Icon icon={Bars3BottomLeftIcon} size="xsm" color="inherit" />}
              onClick={() => setIsListCollapsed((value) => !value)}
            />
          </Stack>

          {error ? (
            <Text type="supporting" color="secondary">
              {error}
            </Text>
          ) : null}

          <Stack className="codex-body" direction="horizontal">
            <Stack
              className={`codex-list${isListCollapsed ? ' is-collapsed' : ''}`}
              direction="vertical"
              aria-hidden={isListCollapsed}>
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
                            setIsCreating(false);
                            setDetailTab('entries');
                          }}
                        />
                      ))}
                    </List>
                  </Stack>
                ))
              )}
            </Stack>
            <Stack className="codex-detail" direction="vertical">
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
    </Stack>
  );
}
