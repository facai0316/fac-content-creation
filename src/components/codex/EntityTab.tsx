/** 人物与实体页签：实体列表 + 详情（事实 / 状态 / 关系紧凑行，可钉选、锁定）。 */
import { useMemo, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Selector } from '@astryxdesign/core/Selector';
import { Switch } from '@astryxdesign/core/Switch';
import { Token } from '@astryxdesign/core/Token';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@astryxdesign/core/SegmentedControl';
import {
  Bars3BottomLeftIcon,
  BookOpenIcon,
  PencilSquareIcon,
  PlusIcon,
  TrashIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { useToast } from '@astryxdesign/core/Toast';
import { errorMessage } from '../../api/client';
import type {
  CodexCategory,
  CodexEntity,
  CodexFact,
  CodexRelation,
  CodexState,
} from '../../api/types';
import {
  selectSelectedChapter,
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useCodexStore } from '../../stores/codexStore';
import { CATEGORY_LABEL } from '../codexLabels';
import { CodexGraph } from '../CodexGraph';
import { CodexTimeline } from '../CodexTimeline';
import { HeaderDivider } from '../HeaderDivider';
import {
  FACT_FACETS,
  FACT_FACET_LABEL,
  intervalLabel,
  RELATION_KINDS,
  RELATION_KIND_LABEL,
  STATE_KEYS,
  STATE_KEY_LABEL,
} from './shared';

const CATEGORIES = Object.entries(CATEGORY_LABEL) as [CodexCategory, string][];

/** 实体编辑弹窗载荷（实体字段 + 别名、阵营）。 */
type EntityDraft = {
  id: string | null;
  category: CodexCategory;
  name: string;
  aliases: string;
  summary: string;
  bio: string;
  factionName: string;
};

const emptyDraft = (): EntityDraft => ({
  id: null,
  category: 'character',
  name: '',
  aliases: '',
  summary: '',
  bio: '',
  factionName: '',
});

export function EntityTab() {
  const book = useWorkspaceStore(selectSelectedBook);
  const chapter = useWorkspaceStore(selectSelectedChapter);
  const chapters = useWorkspaceStore((state) => state.chapters);
  const entities = useCodexStore((state) => state.entities);
  const facts = useCodexStore((state) => state.facts);
  const states = useCodexStore((state) => state.states);
  const relations = useCodexStore((state) => state.relations);
  const events = useCodexStore((state) => state.events);
  const isLoading = useCodexStore((state) => state.isLoading);
  const saveEntity = useCodexStore((state) => state.saveEntity);
  const deleteEntity = useCodexStore((state) => state.deleteEntity);
  const saveFact = useCodexStore((state) => state.saveFact);
  const deleteFact = useCodexStore((state) => state.deleteFact);
  const saveState = useCodexStore((state) => state.saveState);
  const deleteState = useCodexStore((state) => state.deleteState);
  const saveRelation = useCodexStore((state) => state.saveRelation);
  const deleteRelation = useCodexStore((state) => state.deleteRelation);
  const showToast = useToast();

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [isListCollapsed, setIsListCollapsed] = useState(false);
  // 主视图：实体详情 / 关系图谱 / 时间轴（图谱与时间轴维持原有展示方式）。
  const [view, setView] = useState<'detail' | 'graph' | 'timeline'>('detail');
  const [aliasInput, setAliasInput] = useState('');
  const [isAddingAlias, setIsAddingAlias] = useState(false);
  const [entityDraft, setEntityDraft] = useState<EntityDraft | null>(null);
  // 事实 / 状态 / 关系的编辑弹窗：null = 关闭；editing = 修改已有，新增行内完成。
  const [factEdit, setFactEdit] = useState<CodexFact | null>(null);
  const [stateEdit, setStateEdit] = useState<CodexState | null>(null);
  const [relationEdit, setRelationEdit] = useState<CodexRelation | null>(null);
  // 行内新增的草稿。
  const [newFact, setNewFact] = useState({ facet: 'detail', text: '' });
  const [newState, setNewState] = useState({ key: 'role', value: '' });
  const [newRelation, setNewRelation] = useState({ fromId: '', toId: '', relation: '', kind: 'social' });

  // 换书时重置选中态（render 期，避免 effect 内 setState）。
  const [loadedBookId, setLoadedBookId] = useState<string | null>(book?.id ?? null);
  const currentBookId = book?.id ?? null;
  if (currentBookId !== loadedBookId) {
    setLoadedBookId(currentBookId);
    setSelectedId(null);
  }

  const selected = entities.find((entity) => entity.id === selectedId) ?? null;

  const filtered = useMemo(() => {
    const keyword = search.trim().toLowerCase();
    if (!keyword) return entities;
    return entities.filter(
      (entity) =>
        entity.name.toLowerCase().includes(keyword) ||
        entity.aliases.some((alias) => alias.toLowerCase().includes(keyword)) ||
        entity.summary.toLowerCase().includes(keyword),
    );
  }, [entities, search]);

  const grouped = useMemo(
    () =>
      CATEGORIES.map(([category]) => ({
        category,
        items: filtered.filter((entity) => entity.category === category),
      })).filter((group) => group.items.length > 0),
    [filtered],
  );

  const report = (err: unknown) =>
    showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-entity' });

  const entityFacts = (entityId: string | null) =>
    facts.filter((fact) => fact.entityId === entityId);
  const entityStates = (entityId: string) =>
    states.filter((state) => state.entityId === entityId);
  const entityRelations = (entityId: string) =>
    relations.filter(
      (relation) =>
        relation.toChapter === null &&
        (relation.fromId === entityId || relation.toId === entityId),
    );

  /** 别名整体走 saveEntity 更新（别名只影响召回，不影响剧情内容）。 */
  const updateAliases = async (entity: CodexEntity, aliases: string[], successText: string) => {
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
      report(err);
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
      return;
    }
    setAliasInput('');
    setIsAddingAlias(false);
    void updateAliases(entity, [...entity.aliases, alias], `已添加别名「${alias}」`);
  };

  /** 打开实体编辑弹窗（existing）或新建（null）。 */
  const openEntityDraft = (entity: CodexEntity | null) => {
    if (!entity) {
      setEntityDraft(emptyDraft());
      return;
    }
    setEntityDraft({
      id: entity.id,
      category: entity.category,
      name: entity.name,
      aliases: entity.aliases.join('、'),
      summary: entity.summary,
      bio: entity.bio,
      factionName:
        entities.find((item) => item.id === entity.factionId)?.name ?? '',
    });
  };

  const submitEntity = async () => {
    if (!book || !entityDraft) return;
    const faction = entityDraft.factionName.trim()
      ? entities.find((item) => item.name === entityDraft.factionName.trim() && item.category === 'faction')
      : undefined;
    try {
      const saved = await saveEntity(book.id, {
        id: entityDraft.id,
        category: entityDraft.category,
        name: entityDraft.name.trim(),
        aliases: entityDraft.aliases
          .split(/[、,，]/)
          .map((item) => item.trim())
          .filter(Boolean),
        summary: entityDraft.summary.trim() || null,
        bio: entityDraft.bio.trim() || null,
        factionId: faction?.id ?? null,
      });
      setEntityDraft(null);
      setSelectedId(saved.id);
      showToast({ body: '实体已保存', type: 'info', uniqueID: 'codex-entity' });
    } catch (err) {
      report(err);
    }
  };

  const submitFact = async (input: {
    id?: string | null;
    entityId: string | null;
    text: string;
    facet: string;
  }) => {
    if (!book) return;
    if (!input.text.trim()) return;
    try {
      await saveFact(book.id, {
        id: input.id ?? null,
        entityId: input.entityId,
        text: input.text.trim(),
        facet: input.facet,
      });
      showToast({ body: '事实已保存', type: 'info', uniqueID: 'codex-fact' });
    } catch (err) {
      report(err);
    }
  };

  const submitState = async (input: {
    id?: string | null;
    entityId: string;
    key: string;
    value: string;
  }) => {
    if (!book) return;
    if (!input.value.trim()) return;
    try {
      await saveState(book.id, {
        id: input.id ?? null,
        entityId: input.entityId,
        key: input.key,
        value: input.value.trim(),
      });
      showToast({ body: '状态已保存', type: 'info', uniqueID: 'codex-state' });
    } catch (err) {
      report(err);
    }
  };

  const submitRelation = async (input: {
    id?: string | null;
    fromId: string;
    toId: string;
    relation: string;
    kind: string;
  }) => {
    if (!book) return;
    if (!input.relation.trim() || !input.fromId || !input.toId) return;
    try {
      await saveRelation(book.id, {
        id: input.id ?? null,
        fromId: input.fromId,
        toId: input.toId,
        relation: input.relation.trim(),
        kind: input.kind,
      });
      showToast({ body: '关系已保存', type: 'info', uniqueID: 'codex-relation' });
    } catch (err) {
      report(err);
    }
  };

  const entityOptions = entities.map((entity) => ({ value: entity.id, label: entity.name }));
  const chapterOptions = chapters.map((chapter) => ({
    value: chapter.id,
    label: `第 ${chapter.orderIndex + 1} 章`,
  }));

  /** 图谱 / 时间轴的时点：全部事件与关系覆盖到的最大章号（跟随最新章）。 */
  const effectiveChapter = useMemo(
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

  const graphView = (
    <CodexGraph
      entities={entities}
      relations={relations}
      events={events}
      chapterN={effectiveChapter}
      selectedId={selectedId}
      onSelect={setSelectedId}
    />
  );
  const timelineView = (
    <CodexTimeline
      entities={entities}
      relations={relations}
      events={events}
      chapterN={effectiveChapter}
      selectedId={selectedId}
    />
  );

  const detailBody = !selected ? (
    <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
      <Icon icon={BookOpenIcon} size="sm" color="secondary" />
      <Text type="supporting" color="secondary">
        {entities.length === 0
          ? '这本书还没有设定实体。点左上角「新建实体」，或让 AI 提议后确认入库。'
          : '从左侧选一个实体查看事实、状态与关系。'}
      </Text>
    </Stack>
  ) : (
    <Stack direction="vertical" gap={2}>
      <Stack className="codex-card codex-banner" direction="vertical" gap={1}>
        <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
          <Stack direction="horizontal" gap={1.5} vAlign="center">
            <Text type="body" weight="medium">
              {selected.name}
            </Text>
            <Text type="supporting" color="secondary">
              {CATEGORY_LABEL[selected.category]}
            </Text>
            {selected.isPinned ? (
              <Text type="supporting" color="secondary">
                · 常驻
              </Text>
            ) : null}
          </Stack>
          <Stack direction="horizontal" gap={0.5}>
            <Button
              label="编辑实体"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="编辑实体"
              icon={<Icon icon={PencilSquareIcon} size="xsm" color="inherit" />}
              onClick={() => openEntityDraft(selected)}
            />
            <Button
              label="删除实体"
              isIconOnly
              size="sm"
              variant="ghost"
              tooltip="删除实体"
              icon={<Icon icon={TrashIcon} size="xsm" color="inherit" />}
              onClick={() => {
                setSelectedId(null);
                void deleteEntity(selected.id).catch(report);
              }}
            />
          </Stack>
        </Stack>
        {/* 别名标签：Token 可删；点 + 展开输入框。 */}
        <Stack className="codex-alias-row" direction="horizontal" gap={1} vAlign="center">
          {selected.aliases.map((alias) => (
            <Token
              key={alias}
              label={alias}
              size="sm"
              onRemove={() =>
                void updateAliases(
                  selected,
                  selected.aliases.filter((item) => item !== alias),
                  `已删除别名「${alias}」`,
                )
              }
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
                  暂无别名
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
        {selected.bio ? (
          <Text type="supporting" color="secondary" className="codex-card-preview">
            小传：{selected.bio}
          </Text>
        ) : null}
        {selected.imageRef ? (
          <Text type="supporting" color="secondary">
            人物图：{selected.imageRef}
          </Text>
        ) : null}
      </Stack>

      {/* 事实：紧凑行，钉住 / 锁定即时切换，点击行进编辑弹窗。 */}
      <Stack
        className="side-section-head"
        direction="horizontal"
        hAlign="between"
        vAlign="center">
        <Text type="label" color="secondary">
          事实 · {entityFacts(selected.id).length}
        </Text>
      </Stack>
      {[...entityFacts(selected.id), ...entityFacts(null).map((fact) => ({ ...fact, bookOnly: true }))]
        .map((fact) => (
          <Stack key={fact.id} className="codex-card ledger-row" direction="vertical" gap={0.5}>
            <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
              <Stack direction="horizontal" gap={1} vAlign="center">
                <Text type="supporting" color="secondary">
                  {'bookOnly' in fact ? '全书' : FACT_FACET_LABEL[fact.facet] ?? fact.facet}
                </Text>
                <Text type="supporting" color="secondary">
                  {intervalLabel(chapters, fact.fromChapterId, fact.toChapterId)}
                </Text>
              </Stack>
              <Stack direction="horizontal" gap={0.5}>
                <Button
                  label="编辑"
                  size="sm"
                  variant="ghost"
                  onClick={() => setFactEdit(fact)}
                />
                <Button
                  label="删除"
                  size="sm"
                  variant="ghost"
                  onClick={() => void deleteFact(fact.id).catch(report)}
                />
              </Stack>
            </Stack>
            <Text type="body">{fact.text}</Text>
            <Stack direction="horizontal" gap={2} vAlign="center">
              <Switch
                label="钉住"
                size="sm"
                value={fact.isPinned}
                onChange={(checked) =>
                  void saveFact(book!.id, {
                    id: fact.id,
                    entityId: fact.entityId,
                    text: fact.text,
                    facet: fact.facet,
                    isPinned: checked,
                    locked: fact.locked,
                  }).catch(report)
                }
              />
              <Switch
                label="锁定"
                size="sm"
                value={fact.locked}
                onChange={(checked) =>
                  void saveFact(book!.id, {
                    id: fact.id,
                    entityId: fact.entityId,
                    text: fact.text,
                    facet: fact.facet,
                    isPinned: fact.isPinned,
                    locked: checked,
                  }).catch(report)
                }
              />
            </Stack>
          </Stack>
        ))}
      <Stack direction="horizontal" gap={1} vAlign="end">
        <Selector
          label="事实侧面"
          isLabelHidden
          size="sm"
          variant="ghost"
          width={110}
          options={FACT_FACETS.map((facet) => ({ value: facet, label: FACT_FACET_LABEL[facet] }))}
          value={newFact.facet}
          onChange={(value) => setNewFact((draft) => ({ ...draft, facet: value ?? 'detail' }))}
        />
        <TextInput
          label="新增事实"
          isLabelHidden
          size="sm"
          value={newFact.text}
          onChange={(text) => setNewFact((draft) => ({ ...draft, text }))}
          placeholder="一条原子事实（80 字内），回车添加"
          onEnter={() => {
            void submitFact({ entityId: selected.id, text: newFact.text, facet: newFact.facet });
            setNewFact((draft) => ({ ...draft, text: '' }));
          }}
        />
        <Button
          label="添加事实"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="添加事实"
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => {
            void submitFact({ entityId: selected.id, text: newFact.text, facet: newFact.facet });
            setNewFact((draft) => ({ ...draft, text: '' }));
          }}
        />
      </Stack>

      {/* 状态：key = value 行。 */}
      <Stack className="side-section-head" direction="horizontal">
        <Text type="label" color="secondary">
          状态 · {entityStates(selected.id).length}
        </Text>
      </Stack>
      {entityStates(selected.id).map((state) => (
        <Stack key={state.id} className="codex-card ledger-row" direction="vertical" gap={0.5}>
          <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
            <Stack direction="horizontal" gap={1} vAlign="center">
              <Text type="supporting" color="secondary">
                {STATE_KEY_LABEL[state.key] ?? state.key}
              </Text>
              <Text type="supporting" color="secondary">
                {intervalLabel(chapters, state.fromChapterId, state.toChapterId)}
              </Text>
            </Stack>
            <Stack direction="horizontal" gap={0.5}>
              <Button label="编辑" size="sm" variant="ghost" onClick={() => setStateEdit(state)} />
              <Button
                label="删除"
                size="sm"
                variant="ghost"
                onClick={() => void deleteState(state.id).catch(report)}
              />
            </Stack>
          </Stack>
          <Text type="body">
            {state.key} = {state.value}
          </Text>
          <Switch
            label="锁定"
            size="sm"
            value={state.locked}
            onChange={(checked) =>
              void saveState(book!.id, {
                id: state.id,
                entityId: state.entityId,
                key: state.key,
                value: state.value,
                locked: checked,
              }).catch(report)
            }
          />
        </Stack>
      ))}
      <Stack direction="horizontal" gap={1} vAlign="end">
        <Selector
          label="状态维度"
          isLabelHidden
          size="sm"
          variant="ghost"
          width={110}
          options={STATE_KEYS.map((key) => ({ value: key, label: STATE_KEY_LABEL[key] }))}
          value={newState.key}
          onChange={(value) => setNewState((draft) => ({ ...draft, key: value ?? 'role' }))}
        />
        <TextInput
          label="新增状态"
          isLabelHidden
          size="sm"
          value={newState.value}
          onChange={(value) => setNewState((draft) => ({ ...draft, value }))}
          placeholder="当前状态值，回车添加"
          onEnter={() => {
            void submitState({ entityId: selected.id, key: newState.key, value: newState.value });
            setNewState((draft) => ({ ...draft, value: '' }));
          }}
        />
        <Button
          label="添加状态"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="添加状态"
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => {
            void submitState({ entityId: selected.id, key: newState.key, value: newState.value });
            setNewState((draft) => ({ ...draft, value: '' }));
          }}
        />
      </Stack>

      {/* 关系：当前有效的关系行。 */}
      <Stack className="side-section-head" direction="horizontal">
        <Text type="label" color="secondary">
          关系 · {entityRelations(selected.id).length}
        </Text>
      </Stack>
      {entityRelations(selected.id).map((relation) => (
        <Stack key={relation.id} className="codex-card ledger-row" direction="vertical" gap={0.5}>
          <Stack direction="horizontal" gap={1.5} vAlign="center" hAlign="between">
            <Stack direction="horizontal" gap={1} vAlign="center">
              <Text type="supporting" color="secondary">
                {RELATION_KIND_LABEL[relation.kind] ?? relation.kind}
                {relation.isSecret ? ' · 秘密' : ''}
              </Text>
              <Text type="supporting" color="secondary">
                {intervalLabel(chapters, relation.fromChapterId, relation.toChapterId)}
              </Text>
            </Stack>
            <Stack direction="horizontal" gap={0.5}>
              <Button
                label="编辑"
                size="sm"
                variant="ghost"
                onClick={() => setRelationEdit(relation)}
              />
              <Button
                label="删除"
                size="sm"
                variant="ghost"
                onClick={() => void deleteRelation(relation.id).catch(report)}
              />
            </Stack>
          </Stack>
          <Text type="body">
            {relation.fromName} ⇄ {relation.toName}：{relation.relation}
          </Text>
          <Switch
            label="锁定"
            size="sm"
            value={relation.locked}
            onChange={(checked) =>
              void saveRelation(book!.id, {
                id: relation.id,
                fromId: relation.fromId,
                toId: relation.toId,
                relation: relation.relation,
                kind: relation.kind,
                note: relation.note,
                isSecret: relation.isSecret,
                locked: checked,
              }).catch(report)
            }
          />
        </Stack>
      ))}
      <Stack direction="horizontal" gap={1} vAlign="end">
        <Selector
          label="关系一端"
          isLabelHidden
          size="sm"
          variant="ghost"
          width={130}
          options={entityOptions}
          value={newRelation.fromId || undefined}
          onChange={(value) => setNewRelation((draft) => ({ ...draft, fromId: value ?? '' }))}
        />
        <Text type="supporting" color="secondary">
          ⇄
        </Text>
        <Selector
          label="关系另一端"
          isLabelHidden
          size="sm"
          variant="ghost"
          width={130}
          options={entityOptions}
          value={newRelation.toId || undefined}
          onChange={(value) => setNewRelation((draft) => ({ ...draft, toId: value ?? '' }))}
        />
        <Selector
          label="关系类型"
          isLabelHidden
          size="sm"
          variant="ghost"
          width={110}
          options={RELATION_KINDS.map((kind) => ({ value: kind, label: RELATION_KIND_LABEL[kind] }))}
          value={newRelation.kind}
          onChange={(value) => setNewRelation((draft) => ({ ...draft, kind: value ?? 'social' }))}
        />
        <TextInput
          label="新增关系"
          isLabelHidden
          size="sm"
          value={newRelation.relation}
          onChange={(relation) => setNewRelation((draft) => ({ ...draft, relation }))}
          placeholder="关系描述，回车添加"
          onEnter={() => {
            void submitRelation({
              fromId: newRelation.fromId,
              toId: newRelation.toId,
              relation: newRelation.relation,
              kind: newRelation.kind,
            });
            setNewRelation((draft) => ({ ...draft, relation: '' }));
          }}
        />
        <Button
          label="添加关系"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip="添加关系"
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => {
            void submitRelation({
              fromId: newRelation.fromId,
              toId: newRelation.toId,
              relation: newRelation.relation,
              kind: newRelation.kind,
            });
            setNewRelation((draft) => ({ ...draft, relation: '' }));
          }}
        />
      </Stack>
    </Stack>
  );

  return (
    <Stack className="codex-shell" direction="horizontal">
      <Stack
        className={`codex-sidebar${isListCollapsed ? ' is-collapsed' : ''}`}
        direction="vertical"
        aria-hidden={isListCollapsed}>
        <Stack className="codex-list" direction="vertical" gap={1}>
          <Stack direction="horizontal" gap={1} vAlign="center">
            <TextInput
              label="搜索实体"
              isLabelHidden
              value={search}
              onChange={setSearch}
              placeholder="搜索名称、别名或简介…"
            />
            <Button
              label="新建实体"
              isIconOnly
              size="sm"
              variant="primary"
              tooltip="新建实体"
              icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
              onClick={() => openEntityDraft(null)}
            />
          </Stack>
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
                <Text type="label" color="secondary">
                  {CATEGORY_LABEL[group.category]} · {group.items.length}
                </Text>
                <List density="compact" edge="outset">
                  {group.items.map((entity) => (
                    <ListItem
                      key={entity.id}
                      itemKey={entity.id}
                      isSelected={entity.id === selectedId}
                      label={entity.isPinned ? `${entity.name} · 常驻` : entity.name}
                      onClick={() => setSelectedId(entity.id)}
                    />
                  ))}
                </List>
              </Stack>
            ))
          )}
        </Stack>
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
            {entities.length} 个实体
          </Text>
          {chapter ? (
            <Text type="supporting" color="secondary">
              · 当前第 {chapter.orderIndex + 1} 章
            </Text>
          ) : null}
          <Stack className="spacer" />
          <SegmentedControl
            size="sm"
            value={view}
            onChange={(value) => setView(value as typeof view)}
            label="实体视图">
            <SegmentedControlItem value="detail" label="实体" />
            <SegmentedControlItem value="graph" label="图谱" />
            <SegmentedControlItem value="timeline" label="时间轴" />
          </SegmentedControl>
        </Stack>
        <Stack
          className={`codex-detail${isListCollapsed ? ' is-collapsed' : ''}`}
          direction="vertical">
          {view === 'graph' ? graphView : view === 'timeline' ? timelineView : detailBody}
        </Stack>
      </Stack>

      {/* 实体编辑弹窗：新建与编辑共用。 */}
      <Dialog
        isOpen={entityDraft !== null}
        onOpenChange={(open) => !open && setEntityDraft(null)}
        width={480}
        padding={4}
        purpose="form">
        {entityDraft ? (
          <Stack direction="vertical" gap={3}>
            <DialogHeader
              title={entityDraft.id ? '编辑实体' : '新建实体'}
              onOpenChange={(open) => !open && setEntityDraft(null)}
              hasDivider
            />
            <Selector
              label="类别"
              options={CATEGORIES.map(([value, label]) => ({ value, label }))}
              value={entityDraft.category}
              onChange={(value) =>
                setEntityDraft((draft) =>
                  draft ? { ...draft, category: (value ?? 'character') as CodexCategory } : draft,
                )
              }
            />
            <TextInput
              label="名称"
              value={entityDraft.name}
              onChange={(name) => setEntityDraft((draft) => (draft ? { ...draft, name } : draft))}
            />
            <TextInput
              label="别名（、分隔）"
              value={entityDraft.aliases}
              onChange={(aliases) =>
                setEntityDraft((draft) => (draft ? { ...draft, aliases } : draft))
              }
            />
            <TextInput
              label="一句话简介（30 字内）"
              value={entityDraft.summary}
              onChange={(summary) =>
                setEntityDraft((draft) => (draft ? { ...draft, summary } : draft))
              }
            />
            <TextArea
              label="小传"
              value={entityDraft.bio}
              onChange={(bio) => setEntityDraft((draft) => (draft ? { ...draft, bio } : draft))}
              rows={4}
            />
            <TextInput
              label="阵营（势力实体名）"
              value={entityDraft.factionName}
              onChange={(factionName) =>
                setEntityDraft((draft) => (draft ? { ...draft, factionName } : draft))
              }
            />
            <Stack direction="horizontal" gap={2} hAlign="end">
              <Button label="取消" size="sm" onClick={() => setEntityDraft(null)} />
              <Button
                label="保存"
                size="sm"
                variant="primary"
                onClick={() => void submitEntity()}
              />
            </Stack>
          </Stack>
        ) : null}
      </Dialog>

      {/* 事实编辑弹窗。 */}
      <Dialog
        isOpen={factEdit !== null}
        onOpenChange={(open) => !open && setFactEdit(null)}
        width={440}
        padding={4}
        purpose="form">
        {factEdit ? <FactEditDialog fact={factEdit} chapterOptions={chapterOptions} onClose={() => setFactEdit(null)} /> : null}
      </Dialog>

      {/* 状态编辑弹窗。 */}
      <Dialog
        isOpen={stateEdit !== null}
        onOpenChange={(open) => !open && setStateEdit(null)}
        width={440}
        padding={4}
        purpose="form">
        {stateEdit ? <StateEditDialog state={stateEdit} chapterOptions={chapterOptions} onClose={() => setStateEdit(null)} /> : null}
      </Dialog>

      {/* 关系编辑弹窗。 */}
      <Dialog
        isOpen={relationEdit !== null}
        onOpenChange={(open) => !open && setRelationEdit(null)}
        width={440}
        padding={4}
        purpose="form">
        {relationEdit ? <RelationEditDialog relation={relationEdit} entityOptions={entityOptions} chapterOptions={chapterOptions} onClose={() => setRelationEdit(null)} /> : null}
      </Dialog>
    </Stack>
  );
}

/** 事实编辑弹窗内容：文本、侧面、生效区间。 */
function FactEditDialog({
  fact,
  chapterOptions,
  onClose,
}: {
  fact: CodexFact;
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveFact = useCodexStore((state) => state.saveFact);
  const showToast = useToast();
  const [text, setText] = useState(fact.text);
  const [facet, setFacet] = useState(fact.facet);
  const [fromChapterId, setFromChapterId] = useState<string | null>(fact.fromChapterId);
  const [toChapterId, setToChapterId] = useState<string | null>(fact.toChapterId);

  const submit = async () => {
    if (!book) return;
    try {
      await saveFact(book.id, {
        id: fact.id,
        entityId: fact.entityId,
        text,
        facet,
        fromChapterId,
        toChapterId,
        isPinned: fact.isPinned,
        locked: fact.locked,
      });
      onClose();
    } catch (err) {
      showToast({
        body: errorMessage(err),
        type: 'error',
        uniqueID: 'codex-fact',
      });
    }
  };

  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader title="编辑事实" onOpenChange={(open) => !open && onClose()} hasDivider />
      <Selector
        label="侧面"
        options={FACT_FACETS.map((value) => ({ value, label: FACT_FACET_LABEL[value] }))}
        value={facet}
        onChange={(value) => setFacet(value ?? 'detail')}
      />
      <TextArea label="内容" value={text} onChange={setText} rows={3} />
      <Stack direction="horizontal" gap={2}>
        <Selector
          label="起始生效章"
          hasClear
          options={chapterOptions}
          value={fromChapterId}
          onChange={setFromChapterId}
        />
        <Selector
          label="最后生效章"
          hasClear
          options={chapterOptions}
          value={toChapterId}
          onChange={setToChapterId}
        />
      </Stack>
      <Stack direction="horizontal" gap={2} hAlign="end">
        <Button label="取消" size="sm" onClick={onClose} />
        <Button label="保存" size="sm" variant="primary" onClick={() => void submit()} />
      </Stack>
    </Stack>
  );
}

/** 状态编辑弹窗内容：维度、值、生效区间。 */
function StateEditDialog({
  state,
  chapterOptions,
  onClose,
}: {
  state: CodexState;
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveState = useCodexStore((state) => state.saveState);
  const showToast = useToast();
  const [key, setKey] = useState(state.key);
  const [value, setValue] = useState(state.value);
  const [fromChapterId, setFromChapterId] = useState<string | null>(state.fromChapterId);
  const [toChapterId, setToChapterId] = useState<string | null>(state.toChapterId);

  const submit = async () => {
    if (!book) return;
    try {
      await saveState(book.id, {
        id: state.id,
        entityId: state.entityId,
        key,
        value,
        fromChapterId,
        toChapterId,
        locked: state.locked,
      });
      onClose();
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-state' });
    }
  };

  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader title="编辑状态" onOpenChange={(open) => !open && onClose()} hasDivider />
      <Selector
        label="维度"
        options={STATE_KEYS.map((value) => ({ value, label: STATE_KEY_LABEL[value] }))}
        value={key}
        onChange={(next) => setKey(next ?? 'role')}
      />
      <TextInput label="值" value={value} onChange={setValue} />
      <Stack direction="horizontal" gap={2}>
        <Selector
          label="起始生效章"
          hasClear
          options={chapterOptions}
          value={fromChapterId}
          onChange={setFromChapterId}
        />
        <Selector
          label="最后生效章"
          hasClear
          options={chapterOptions}
          value={toChapterId}
          onChange={setToChapterId}
        />
      </Stack>
      <Stack direction="horizontal" gap={2} hAlign="end">
        <Button label="取消" size="sm" onClick={onClose} />
        <Button label="保存" size="sm" variant="primary" onClick={() => void submit()} />
      </Stack>
    </Stack>
  );
}

/** 关系编辑弹窗内容：两端、描述、类型、秘密、生效区间。 */
function RelationEditDialog({
  relation,
  entityOptions,
  chapterOptions,
  onClose,
}: {
  relation: CodexRelation;
  entityOptions: { value: string; label: string }[];
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveRelation = useCodexStore((state) => state.saveRelation);
  const showToast = useToast();
  const [fromId, setFromId] = useState(relation.fromId);
  const [toId, setToId] = useState(relation.toId);
  const [relation_, setRelation] = useState(relation.relation);
  const [kind, setKind] = useState(relation.kind);
  const [note, setNote] = useState(relation.note);
  const [isSecret, setIsSecret] = useState(relation.isSecret);
  const [fromChapterId, setFromChapterId] = useState<string | null>(relation.fromChapterId);
  const [toChapterId, setToChapterId] = useState<string | null>(relation.toChapterId);

  const submit = async () => {
    if (!book) return;
    try {
      await saveRelation(book.id, {
        id: relation.id,
        fromId,
        toId,
        relation: relation_,
        kind,
        note,
        fromChapterId,
        toChapterId,
        isSecret,
      });
      onClose();
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-relation' });
    }
  };

  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader title="编辑关系" onOpenChange={(open) => !open && onClose()} hasDivider />
      <Stack direction="horizontal" gap={2}>
        <Selector
          label="一端"
          options={entityOptions}
          value={fromId}
          onChange={(value) => setFromId(value ?? '')}
        />
        <Selector
          label="另一端"
          options={entityOptions}
          value={toId}
          onChange={(value) => setToId(value ?? '')}
        />
      </Stack>
      <TextInput label="关系描述" value={relation_} onChange={setRelation} />
      <Selector
        label="类型"
        options={RELATION_KINDS.map((value) => ({ value, label: RELATION_KIND_LABEL[value] }))}
        value={kind}
        onChange={(value) => setKind(value ?? 'social')}
      />
      <TextInput label="备注" value={note} onChange={setNote} />
      <Switch
        label="秘密关系（按剧情线门控注入）"
        value={isSecret}
        onChange={setIsSecret}
      />
      <Stack direction="horizontal" gap={2}>
        <Selector
          label="起始生效章"
          hasClear
          options={chapterOptions}
          value={fromChapterId}
          onChange={setFromChapterId}
        />
        <Selector
          label="最后生效章"
          hasClear
          options={chapterOptions}
          value={toChapterId}
          onChange={setToChapterId}
        />
      </Stack>
      <Stack direction="horizontal" gap={2} hAlign="end">
        <Button label="取消" size="sm" onClick={onClose} />
        <Button label="保存" size="sm" variant="primary" onClick={() => void submit()} />
      </Stack>
    </Stack>
  );
}
