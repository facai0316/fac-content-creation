import { useState, type CSSProperties } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { TextArea } from '@astryxdesign/core/TextArea';
import { ToneBadge, type BadgeColor } from './ToneBadge';
import type { CodexProposal, CodexProposalPayload } from '../api/types';

const TYPE_LABEL: Record<CodexProposalPayload['type'], string> = {
  entity: '新实体',
  entry: '新条目',
  entry_close: '条目过期',
  relation: '关系变更',
  event: '新事件',
  entity_edit: '改实体',
  entity_delete: '删实体',
  entry_edit: '改条目',
  entry_delete: '删条目',
  relation_edit: '改关系',
  relation_delete: '删关系',
  event_edit: '改事件',
  event_delete: '删事件',
};

/** 提案类型 → 徽标色系：改沿用新增的同色，删统一红，一眼区分。 */
const TYPE_TONE: Record<CodexProposalPayload['type'], BadgeColor> = {
  entity: 'violet',
  entry: 'green',
  entry_close: 'blue',
  relation: 'amber',
  event: 'pink',
  entity_edit: 'violet',
  entity_delete: 'red',
  entry_edit: 'green',
  entry_delete: 'red',
  relation_edit: 'amber',
  relation_delete: 'red',
  event_edit: 'pink',
  event_delete: 'red',
};

const SOURCE_LABEL: Record<string, string> = {
  extract: '扫描提取',
  chat: '对话提议',
  manual: '手动',
};

/** 候选卡：AI 提案的确认入口。确认前可改核心字段，AI 的草稿不是终稿。 */
export function CodexCandidateCard({
  proposal,
  duplicateName,
  onConfirm,
  onDiscard,
}: {
  proposal: CodexProposal;
  /** duplicateOf 命中的已有实体名，用于「疑似已有实体」提示。 */
  duplicateName: string | null;
  onConfirm: (patch: CodexProposalPayload) => void;
  onDiscard: () => void;
}) {
  const payload = proposal.payload;

  // 可编辑字段：确认前允许修改最关键的信息。
  const [entityName, setEntityName] = useState(
    payload.type === 'entity' ? payload.name : '',
  );
  const [summary, setSummary] = useState(
    payload.type === 'entity' ? payload.summary : '',
  );
  const [title, setTitle] = useState(
    payload.type === 'entry' || payload.type === 'event' ? payload.title : '',
  );
  const [content, setContent] = useState(
    payload.type === 'entry' ? payload.content : payload.type === 'event' ? payload.detail : '',
  );
  const [relation, setRelation] = useState(
    payload.type === 'relation' ? payload.relation : '',
  );
  // edit 类型的可编辑草稿：只预填 payload 里给出的字段，其余保持不变。
  const [draft, setDraft] = useState<Record<string, string>>(() => {
    if (payload.type === 'entity_edit') {
      return {
        newName: payload.newName ?? '',
        summary: payload.summary ?? '',
        aliases: (payload.aliases ?? []).join('、'),
      };
    }
    if (payload.type === 'entry_edit') {
      return { newTitle: payload.newTitle ?? '', content: payload.content ?? '' };
    }
    if (payload.type === 'relation_edit') {
      return { newRelation: payload.newRelation ?? '', note: payload.note ?? '' };
    }
    if (payload.type === 'event_edit') {
      return { newTitle: payload.newTitle ?? '', detail: payload.detail ?? '' };
    }
    return {};
  });
  const setDraftField = (field: string, value: string) =>
    setDraft((previous) => ({ ...previous, [field]: value }));

  const buildPatch = (): CodexProposalPayload => {
    switch (payload.type) {
      case 'entity':
        return { ...payload, name: entityName, summary };
      case 'entry':
        return { ...payload, title, content };
      case 'entry_close':
        return payload;
      case 'relation':
        return { ...payload, relation };
      case 'event':
        return { ...payload, title, detail: content };
      case 'entity_edit': {
        // 只回填 payload 里给出的字段：null 字段语义是「保持不变」。
        return {
          ...payload,
          newName: payload.newName != null ? draft.newName : null,
          summary: payload.summary != null ? draft.summary : null,
          aliases:
            payload.aliases != null
              ? draft.aliases.split(/[、,，]/).map((item) => item.trim()).filter(Boolean)
              : null,
        };
      }
      case 'entry_edit':
        return {
          ...payload,
          newTitle: payload.newTitle != null ? draft.newTitle : null,
          content: payload.content != null ? draft.content : null,
        };
      case 'relation_edit':
        return {
          ...payload,
          newRelation: payload.newRelation != null ? draft.newRelation : null,
          note: payload.note != null ? draft.note : null,
        };
      case 'event_edit':
        return {
          ...payload,
          newTitle: payload.newTitle != null ? draft.newTitle : null,
          detail: payload.detail != null ? draft.detail : null,
        };
      default:
        // 删除类提案没有可编辑字段。
        return payload;
    }
  };

  const tone = TYPE_TONE[payload.type];

  return (
    <Stack
      className="codex-card"
      direction="vertical"
      gap={2}
      style={{
        '--card-tone': `rgba(var(--semi-${tone}-0), 1)`,
        '--card-tone-deep': `rgba(var(--semi-${tone}-8), 1)`,
      } as CSSProperties}>
      <Stack direction="horizontal" gap={1.5} vAlign="center">
        <ToneBadge color={tone} label={TYPE_LABEL[payload.type]} />
        <Text type="supporting" color="secondary">
          {SOURCE_LABEL[proposal.source] ?? proposal.source}
        </Text>
      </Stack>

      {payload.type === 'entity' ? (
        <>
          <TextInput label="名称" value={entityName} onChange={setEntityName} />
          <TextArea label="简介" value={summary} onChange={setSummary} rows={3} />
        </>
      ) : payload.type === 'entry' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName}
          </Text>
          <TextInput label="标题" value={title} onChange={setTitle} />
          <TextArea label="内容" value={content} onChange={setContent} rows={5} />
        </>
      ) : payload.type === 'entry_close' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName}
          </Text>
          <Text type="supporting" color="secondary">
            「{payload.title}」将过期于第 {payload.toChapter} 章（该章起不再注入）
          </Text>
        </>
      ) : payload.type === 'relation' ? (
        <>
          <Text type="supporting" color="secondary">
            {payload.fromName} ⇄ {payload.toName}
          </Text>
          <TextInput label="新关系" value={relation} onChange={setRelation} />
        </>
      ) : payload.type === 'event' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName}
          </Text>
          <TextInput label="标题" value={title} onChange={setTitle} />
          <TextArea label="经过" value={content} onChange={setContent} rows={5} />
        </>
      ) : payload.type === 'entity_edit' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.name}
          </Text>
          {payload.newName != null ? (
            <TextInput
              label="新名称"
              value={draft.newName ?? ''}
              onChange={(value) => setDraftField('newName', value)}
            />
          ) : null}
          {payload.category != null ? (
            <Text type="supporting" color="secondary">
              类别改为：{payload.category}
            </Text>
          ) : null}
          {payload.aliases != null ? (
            <TextInput
              label="别名（、分隔）"
              value={draft.aliases ?? ''}
              onChange={(value) => setDraftField('aliases', value)}
            />
          ) : null}
          {payload.summary != null ? (
            <TextArea
              label="新简介"
              value={draft.summary ?? ''}
              onChange={(value) => setDraftField('summary', value)}
              rows={3}
            />
          ) : null}
        </>
      ) : payload.type === 'entity_delete' ? (
        <Text type="supporting" color="secondary">
          实体「{payload.name}」将被删除，其条目、关系与事件一并删除。
        </Text>
      ) : payload.type === 'entry_edit' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName} · 条目「{payload.title}」
          </Text>
          {payload.newTitle != null ? (
            <TextInput
              label="新标题"
              value={draft.newTitle ?? ''}
              onChange={(value) => setDraftField('newTitle', value)}
            />
          ) : null}
          {payload.kind != null ? (
            <Text type="supporting" color="secondary">
              类型改为：{payload.kind}
            </Text>
          ) : null}
          {payload.content != null ? (
            <TextArea
              label="新内容"
              value={draft.content ?? ''}
              onChange={(value) => setDraftField('content', value)}
              rows={5}
            />
          ) : null}
        </>
      ) : payload.type === 'entry_delete' ? (
        <Text type="supporting" color="secondary">
          实体「{payload.entityName}」的「{payload.title}」条目将被删除。
        </Text>
      ) : payload.type === 'relation_edit' ? (
        <>
          <Text type="supporting" color="secondary">
            {payload.fromName} ⇄ {payload.toName} ·「{payload.relation}」
          </Text>
          {payload.newRelation != null ? (
            <TextInput
              label="新关系"
              value={draft.newRelation ?? ''}
              onChange={(value) => setDraftField('newRelation', value)}
            />
          ) : null}
          {payload.kind != null ? (
            <Text type="supporting" color="secondary">
              类型改为：{payload.kind}
            </Text>
          ) : null}
          {payload.note != null ? (
            <TextInput
              label="备注"
              value={draft.note ?? ''}
              onChange={(value) => setDraftField('note', value)}
            />
          ) : null}
        </>
      ) : payload.type === 'relation_delete' ? (
        <Text type="supporting" color="secondary">
          {payload.fromName} ⇄ {payload.toName} 的「{payload.relation}」关系将被删除。
        </Text>
      ) : payload.type === 'event_edit' ? (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName} · 事件「{payload.title}」
          </Text>
          {payload.newTitle != null ? (
            <TextInput
              label="新标题"
              value={draft.newTitle ?? ''}
              onChange={(value) => setDraftField('newTitle', value)}
            />
          ) : null}
          {payload.kind != null ? (
            <Text type="supporting" color="secondary">
              类型改为：{payload.kind}
            </Text>
          ) : null}
          {payload.detail != null ? (
            <TextArea
              label="新经过"
              value={draft.detail ?? ''}
              onChange={(value) => setDraftField('detail', value)}
              rows={5}
            />
          ) : null}
          {payload.chapterIndex != null ? (
            <Text type="supporting" color="secondary">
              章号改为：第 {payload.chapterIndex} 章
            </Text>
          ) : null}
        </>
      ) : (
        // event_delete
        <Text type="supporting" color="secondary">
          实体「{payload.entityName}」的「{payload.title}」事件将被删除。
        </Text>
      )}

      {duplicateName ? (
        <Text type="supporting" color="secondary">
          疑似已有实体「{duplicateName}」，确认会按上面的字段新建，同名会报错。
        </Text>
      ) : null}

      {proposal.evidence ? (
        <Text type="supporting" color="secondary">
          依据：{proposal.evidence}
        </Text>
      ) : null}

      <Stack direction="horizontal" gap={2}>
        <Button
          label={payload.type.endsWith('_delete') ? '确认删除' : '确认入库'}
          variant="primary"
          size="sm"
          onClick={() => onConfirm(buildPatch())}
        />
        <Button label="丢弃" size="sm" onClick={onDiscard} />
      </Stack>
    </Stack>
  );
}
