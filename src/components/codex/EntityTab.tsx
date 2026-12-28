/** 人物与实体页签：实体列表 + 详情（事实 / 状态 / 关系紧凑行，可钉选、锁定）。 */
import { useEffect, useMemo, useState } from 'react';
import type { CSSProperties, ReactNode } from 'react';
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
  LockClosedIcon,
  MapPinIcon,
  PencilSquareIcon,
  PlusIcon,
  TrashIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { useToast } from '@astryxdesign/core/Toast';
import { useUiStore } from '../../stores/uiStore';
import { errorMessage } from '../../api/client';
import type {
  CodexCategory,
  CodexEntity,
} from '../../api/types';
import {
  selectSelectedChapter,
  selectSelectedBook,
  useWorkspaceStore,
} from '../../stores/workspaceStore';
import { useCodexStore } from '../../stores/codexStore';
import { CATEGORY_LABEL } from '../codexLabels';
import { ToneBadge, type BadgeColor } from '../ToneBadge';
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

/** 子类型 → Semi 色卡 tone：卡片底色与徽标同色系（沿用改版前 DetailCard 方案）。 */
const FACT_FACET_TONE: Record<string, BadgeColor> = {
  identity: 'violet',
  appearance: 'pink',
  habit: 'amber',
  ability: 'blue',
  travel: 'teal',
  daily: 'cyan',
  detail: 'orange',
  rule: 'green',
};
const STATE_KEY_TONE: Record<string, BadgeColor> = {
  location: 'teal',
  possession: 'amber',
  role: 'blue',
  goal: 'violet',
  mood: 'pink',
  health: 'green',
};
const RELATION_KIND_TONE: Record<string, BadgeColor> = {
  kinship: 'pink',
  belonging: 'blue',
  alliance: 'green',
  hostile: 'red',
  social: 'amber',
};

/** 弹窗草稿：id 为 null 表示新增，其余字段与对应 Input 对齐；具体记录可直接赋值。 */
type FactDraft = {
  id: string | null;
  entityId: string | null;
  text: string;
  facet: string;
  fromChapterId: string | null;
  toChapterId: string | null;
  isPinned: boolean;
  locked: boolean;
};
type StateDraft = {
  id: string | null;
  entityId: string;
  key: string;
  value: string;
  fromChapterId: string | null;
  toChapterId: string | null;
  locked: boolean;
};
type RelationDraft = {
  id: string | null;
  fromId: string;
  toId: string;
  relation: string;
  kind: string;
  note: string;
  isSecret: boolean;
  fromChapterId: string | null;
  toChapterId: string | null;
  locked: boolean;
};

const emptyFactDraft = (entityId: string): FactDraft => ({
  id: null,
  entityId,
  text: '',
  facet: 'detail',
  fromChapterId: null,
  toChapterId: null,
  isPinned: false,
  locked: false,
});
const emptyStateDraft = (entityId: string): StateDraft => ({
  id: null,
  entityId,
  key: 'role',
  value: '',
  fromChapterId: null,
  toChapterId: null,
  locked: false,
});
const emptyRelationDraft = (fromId: string): RelationDraft => ({
  id: null,
  fromId,
  toId: '',
  relation: '',
  kind: 'social',
  note: '',
  isSecret: false,
  fromChapterId: null,
  toChapterId: null,
  locked: false,
});

/** 钉住 / 锁定的轻量开关按钮：统一幽灵态，true 时加图标 + 「已钉 / 已锁」标识（即时保存）。 */
function LedgerToggle({
  isOn,
  onLabel,
  offLabel,
  icon,
  onToggle,
}: {
  isOn: boolean;
  onLabel: string;
  offLabel: string;
  icon: ReactNode;
  onToggle: () => void;
}) {
  return (
    <Button
      label={isOn ? onLabel : offLabel}
      size="sm"
      variant="ghost"
      tooltip={isOn ? `取消${offLabel}` : offLabel}
      icon={isOn ? icon : undefined}
      onClick={onToggle}
    />
  );
}

/** 详情 grid 卡片：底色随子类型 tone（--card-tone/-deep 同提案卡的 Semi 方案）。
    结构：徽标 + 生效区间一行，正文最多三行截断，底部开关与编辑/删除；点卡片进编辑弹窗。 */
function LedgerCard({
  tone,
  badge,
  meta,
  body,
  onOpen,
  onDelete,
  children,
}: {
  tone: BadgeColor;
  badge: ReactNode;
  meta: string;
  body: ReactNode;
  onOpen: () => void;
  onDelete: () => void;
  children?: ReactNode;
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
      <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
        <ToneBadge color={tone} label={badge} />
        <Text type="supporting" color="secondary">
          {meta}
        </Text>
      </Stack>
      <Text type="body" className="codex-card-preview">
        {body}
      </Text>
      {/* 底栏拦截点击冒泡：开关与按钮不触发卡片的编辑弹窗。 */}
      <Stack
        className="codex-card-foot"
        direction="horizontal"
        gap={1}
        vAlign="center"
        hAlign="between"
        onClick={(event) => event.stopPropagation()}>
        <Stack direction="horizontal" gap={1.5} vAlign="center">
          {children}
        </Stack>
        <Stack direction="horizontal" gap={0.5}>
          <Button
            label="编辑"
            isIconOnly
            size="sm"
            variant="ghost"
            tooltip="编辑"
            icon={<Icon icon={PencilSquareIcon} size="xsm" color="inherit" />}
            onClick={onOpen}
          />
          <Button
            label="删除"
            isIconOnly
            size="sm"
            variant="ghost"
            tooltip="删除"
            icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
            onClick={onDelete}
          />
        </Stack>
      </Stack>
    </Stack>
  );
}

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
  // 详情分页 chips：事实 / 状态 / 关系，点击切换显示对应分页。
  const [section, setSection] = useState<'facts' | 'states' | 'relations'>('facts');
  const [aliasInput, setAliasInput] = useState('');
  const [isAddingAlias, setIsAddingAlias] = useState(false);
  const [entityDraft, setEntityDraft] = useState<EntityDraft | null>(null);
  // 事实 / 状态 / 关系的编辑弹窗：null = 关闭；id 为 null 的草稿 = 新增，其余为修改。
  const [factDraft, setFactDraft] = useState<FactDraft | null>(null);
  const [stateDraft, setStateDraft] = useState<StateDraft | null>(null);
  const [relationDraft, setRelationDraft] = useState<RelationDraft | null>(null);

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

  // 页头「新建实体」信号：新建按钮收拢到 CodexPage header，这里消费信号打开弹窗。
  const codexAddSignal = useUiStore((state) => state.codexAddSignal);
  const consumeCodexAdd = useUiStore((state) => state.consumeCodexAdd);
  useEffect(() => {
    if (codexAddSignal?.target === 'entity') {
      consumeCodexAdd();
      // eslint-disable-next-line react/set-state-in-effect -- 消费页头新建信号打开弹窗
      openEntityDraft(null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- openEntityDraft 是组件内即时函数，信号消费只需触发一次
  }, [codexAddSignal, consumeCodexAdd]);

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

  /** 选中实体的三路账目行（事实含全书事实，chips 计数与其一致）。 */
  const factRows = selected
    ? [
        ...entityFacts(selected.id),
        ...entityFacts(null).map((fact) => ({ ...fact, bookOnly: true })),
      ]
    : [];
  const stateRows = selected ? entityStates(selected.id) : [];
  const relationRows = selected ? entityRelations(selected.id) : [];

  const detailBody = !selected ? (
    <Stack className="side-empty" hAlign="center" vAlign="center" gap={2}>
      <Icon icon={BookOpenIcon} size="sm" color="secondary" />
      <Text type="supporting" color="secondary">
        {entities.length === 0
          ? '这本书还没有设定实体。点右上角「新建实体」，或让 AI 提议后确认入库。'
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
              icon={<Icon icon={TrashIcon} size="xsm" color="error" />}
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

      {/* 详情分页 chips：事实 / 状态 / 关系，点击 chip 切换分页；右侧 + 弹出当前分页的新增表单。 */}
      <Stack direction="horizontal" gap={1} vAlign="center" hAlign="between">
        <SegmentedControl
          size="sm"
          value={section}
          onChange={(value) => setSection(value as typeof section)}
          label="详情分页">
          <SegmentedControlItem value="facts" label={`事实 · ${factRows.length}`} />
          <SegmentedControlItem value="states" label={`状态 · ${stateRows.length}`} />
          <SegmentedControlItem value="relations" label={`关系 · ${relationRows.length}`} />
        </SegmentedControl>
        <Button
          label="新增"
          isIconOnly
          size="sm"
          variant="ghost"
          tooltip={
            section === 'facts' ? '新增事实' : section === 'states' ? '新增状态' : '新增关系'
          }
          icon={<Icon icon={PlusIcon} size="xsm" color="inherit" />}
          onClick={() => {
            if (section === 'facts') setFactDraft(emptyFactDraft(selected.id));
            else if (section === 'states') setStateDraft(emptyStateDraft(selected.id));
            else setRelationDraft(emptyRelationDraft(selected.id));
          }}
        />
      </Stack>

      {/* 事实分页：grid 卡片，底色随侧面 tone；全书事实仍随实体一起展示。 */}
      {section === 'facts' ? (
        factRows.length === 0 ? (
          <Text type="supporting" color="secondary">
            还没有事实。点右上角「+」新增，或让 AI 提议后确认入库。
          </Text>
        ) : (
          <Stack className="codex-grid" direction="horizontal" gap={2}>
            {factRows.map((fact) => (
              <LedgerCard
                key={fact.id}
                tone={FACT_FACET_TONE[fact.facet] ?? 'amber'}
                badge={
                  'bookOnly' in fact ? '全书' : (FACT_FACET_LABEL[fact.facet] ?? fact.facet)
                }
                meta={intervalLabel(chapters, fact.fromChapterId, fact.toChapterId)}
                body={fact.text}
                onOpen={() => setFactDraft(fact)}
                onDelete={() => void deleteFact(fact.id).catch(report)}>
                <LedgerToggle
                  isOn={fact.isPinned}
                  onLabel="已钉"
                  offLabel="钉住"
                  icon={<Icon icon={MapPinIcon} size="xsm" color="inherit" />}
                  onToggle={() =>
                    void saveFact(book!.id, {
                      id: fact.id,
                      entityId: fact.entityId,
                      text: fact.text,
                      facet: fact.facet,
                      isPinned: !fact.isPinned,
                      locked: fact.locked,
                    }).catch(report)
                  }
                />
                <LedgerToggle
                  isOn={fact.locked}
                  onLabel="已锁"
                  offLabel="锁定"
                  icon={<Icon icon={LockClosedIcon} size="xsm" color="inherit" />}
                  onToggle={() =>
                    void saveFact(book!.id, {
                      id: fact.id,
                      entityId: fact.entityId,
                      text: fact.text,
                      facet: fact.facet,
                      isPinned: fact.isPinned,
                      locked: !fact.locked,
                    }).catch(report)
                  }
                />
              </LedgerCard>
            ))}
          </Stack>
        )
      ) : null}

      {/* 状态分页：grid 卡片，底色随状态维度 tone。 */}
      {section === 'states' ? (
        stateRows.length === 0 ? (
          <Text type="supporting" color="secondary">
            还没有状态。点右上角「+」新增，或让 AI 提议后确认入库。
          </Text>
        ) : (
          <Stack className="codex-grid" direction="horizontal" gap={2}>
            {stateRows.map((state) => (
              <LedgerCard
                key={state.id}
                tone={STATE_KEY_TONE[state.key] ?? 'cyan'}
                badge={STATE_KEY_LABEL[state.key] ?? state.key}
                meta={intervalLabel(chapters, state.fromChapterId, state.toChapterId)}
                body={`${state.key} = ${state.value}`}
                onOpen={() => setStateDraft(state)}
                onDelete={() => void deleteState(state.id).catch(report)}>
                <LedgerToggle
                  isOn={state.locked}
                  onLabel="已锁"
                  offLabel="锁定"
                  icon={<Icon icon={LockClosedIcon} size="xsm" color="inherit" />}
                  onToggle={() =>
                    void saveState(book!.id, {
                      id: state.id,
                      entityId: state.entityId,
                      key: state.key,
                      value: state.value,
                      locked: !state.locked,
                    }).catch(report)
                  }
                />
              </LedgerCard>
            ))}
          </Stack>
        )
      ) : null}

      {/* 关系分页：grid 卡片，底色随关系类型 tone。 */}
      {section === 'relations' ? (
        relationRows.length === 0 ? (
          <Text type="supporting" color="secondary">
            还没有当前有效的关系。点右上角「+」新增，或让 AI 提议后确认入库。
          </Text>
        ) : (
          <Stack className="codex-grid" direction="horizontal" gap={2}>
            {relationRows.map((relation) => (
              <LedgerCard
                key={relation.id}
                tone={RELATION_KIND_TONE[relation.kind] ?? 'amber'}
                badge={`${RELATION_KIND_LABEL[relation.kind] ?? relation.kind}${
                  relation.isSecret ? ' · 秘密' : ''
                }`}
                meta={intervalLabel(chapters, relation.fromChapterId, relation.toChapterId)}
                body={`${relation.fromName} ⇄ ${relation.toName}：${relation.relation}`}
                onOpen={() => setRelationDraft(relation)}
                onDelete={() => void deleteRelation(relation.id).catch(report)}>
                <LedgerToggle
                  isOn={relation.locked}
                  onLabel="已锁"
                  offLabel="锁定"
                  icon={<Icon icon={LockClosedIcon} size="xsm" color="inherit" />}
                  onToggle={() =>
                    void saveRelation(book!.id, {
                      id: relation.id,
                      fromId: relation.fromId,
                      toId: relation.toId,
                      relation: relation.relation,
                      kind: relation.kind,
                      note: relation.note,
                      isSecret: relation.isSecret,
                      locked: !relation.locked,
                    }).catch(report)
                  }
                />
              </LedgerCard>
            ))}
          </Stack>
        )
      ) : null}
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
              size="sm"
              value={search}
              onChange={setSearch}
              placeholder="搜索名称、别名或简介…"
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

      {/* 事实弹窗：新增与编辑共用。 */}
      <Dialog
        isOpen={factDraft !== null}
        onOpenChange={(open) => !open && setFactDraft(null)}
        width={440}
        padding={4}
        purpose="form">
        {factDraft ? <FactEditDialog draft={factDraft} chapterOptions={chapterOptions} onClose={() => setFactDraft(null)} /> : null}
      </Dialog>

      {/* 状态弹窗：新增与编辑共用。 */}
      <Dialog
        isOpen={stateDraft !== null}
        onOpenChange={(open) => !open && setStateDraft(null)}
        width={440}
        padding={4}
        purpose="form">
        {stateDraft ? <StateEditDialog draft={stateDraft} chapterOptions={chapterOptions} onClose={() => setStateDraft(null)} /> : null}
      </Dialog>

      {/* 关系弹窗：新增与编辑共用。 */}
      <Dialog
        isOpen={relationDraft !== null}
        onOpenChange={(open) => !open && setRelationDraft(null)}
        width={440}
        padding={4}
        purpose="form">
        {relationDraft ? <RelationEditDialog draft={relationDraft} entityOptions={entityOptions} chapterOptions={chapterOptions} onClose={() => setRelationDraft(null)} /> : null}
      </Dialog>
    </Stack>
  );
}

/** 事实弹窗内容：文本、侧面、生效区间（id 为 null 时为新增）。 */
function FactEditDialog({
  draft,
  chapterOptions,
  onClose,
}: {
  draft: FactDraft;
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveFact = useCodexStore((state) => state.saveFact);
  const showToast = useToast();
  const [text, setText] = useState(draft.text);
  const [facet, setFacet] = useState(draft.facet);
  const [fromChapterId, setFromChapterId] = useState(draft.fromChapterId);
  const [toChapterId, setToChapterId] = useState(draft.toChapterId);

  const submit = async () => {
    if (!book) return;
    try {
      await saveFact(book.id, {
        id: draft.id,
        entityId: draft.entityId,
        text: text.trim(),
        facet,
        fromChapterId,
        toChapterId,
        isPinned: draft.isPinned,
        locked: draft.locked,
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
      <DialogHeader
        title={draft.id ? '编辑事实' : '新增事实'}
        onOpenChange={(open) => !open && onClose()}
        hasDivider
      />
      <Selector
        label="侧面"
        options={FACT_FACETS.map((value) => ({ value, label: FACT_FACET_LABEL[value] }))}
        value={facet}
        onChange={(value) => setFacet(value ?? 'detail')}
      />
      <TextArea label="内容" value={text} onChange={setText} rows={3} />
      <Stack className="chapter-range-row" direction="horizontal" gap={2}>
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

/** 状态弹窗内容：维度、值、生效区间（id 为 null 时为新增）。 */
function StateEditDialog({
  draft,
  chapterOptions,
  onClose,
}: {
  draft: StateDraft;
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveState = useCodexStore((state) => state.saveState);
  const showToast = useToast();
  const [key, setKey] = useState(draft.key);
  const [value, setValue] = useState(draft.value);
  const [fromChapterId, setFromChapterId] = useState(draft.fromChapterId);
  const [toChapterId, setToChapterId] = useState(draft.toChapterId);

  const submit = async () => {
    if (!book) return;
    try {
      await saveState(book.id, {
        id: draft.id,
        entityId: draft.entityId,
        key,
        value: value.trim(),
        fromChapterId,
        toChapterId,
        locked: draft.locked,
      });
      onClose();
    } catch (err) {
      showToast({ body: errorMessage(err), type: 'error', uniqueID: 'codex-state' });
    }
  };

  return (
    <Stack direction="vertical" gap={3}>
      <DialogHeader
        title={draft.id ? '编辑状态' : '新增状态'}
        onOpenChange={(open) => !open && onClose()}
        hasDivider
      />
      <Selector
        label="维度"
        options={STATE_KEYS.map((value) => ({ value, label: STATE_KEY_LABEL[value] }))}
        value={key}
        onChange={(next) => setKey(next ?? 'role')}
      />
      <TextInput label="值" value={value} onChange={setValue} />
      <Stack className="chapter-range-row" direction="horizontal" gap={2}>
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

/** 关系弹窗内容：两端、描述、类型、秘密、生效区间（id 为 null 时为新增）。 */
function RelationEditDialog({
  draft,
  entityOptions,
  chapterOptions,
  onClose,
}: {
  draft: RelationDraft;
  entityOptions: { value: string; label: string }[];
  chapterOptions: { value: string; label: string }[];
  onClose: () => void;
}) {
  const book = useWorkspaceStore(selectSelectedBook);
  const saveRelation = useCodexStore((state) => state.saveRelation);
  const showToast = useToast();
  const [fromId, setFromId] = useState(draft.fromId);
  const [toId, setToId] = useState(draft.toId);
  const [relation_, setRelation] = useState(draft.relation);
  const [kind, setKind] = useState(draft.kind);
  const [note, setNote] = useState(draft.note);
  const [isSecret, setIsSecret] = useState(draft.isSecret);
  const [fromChapterId, setFromChapterId] = useState(draft.fromChapterId);
  const [toChapterId, setToChapterId] = useState(draft.toChapterId);

  const submit = async () => {
    if (!book) return;
    if (!fromId || !toId || !relation_.trim()) {
      showToast({
        body: '请选择两端实体并填写关系描述。',
        type: 'info',
        uniqueID: 'codex-relation',
      });
      return;
    }
    try {
      await saveRelation(book.id, {
        id: draft.id,
        fromId,
        toId,
        relation: relation_.trim(),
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
      <DialogHeader
        title={draft.id ? '编辑关系' : '新增关系'}
        onOpenChange={(open) => !open && onClose()}
        hasDivider
      />
      <Stack className="chapter-range-row" direction="horizontal" gap={2}>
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
      <Stack className="chapter-range-row" direction="horizontal" gap={2}>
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
