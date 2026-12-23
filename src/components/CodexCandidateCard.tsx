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
  relation: '关系变更',
  event: '新事件',
};

/** 提案类型 → 徽标色系：不同类型一眼区分，卡片底色跟随同色。 */
const TYPE_TONE: Record<CodexProposalPayload['type'], BadgeColor> = {
  entity: 'violet',
  entry: 'green',
  relation: 'amber',
  event: 'pink',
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

  const buildPatch = (): CodexProposalPayload => {
    switch (payload.type) {
      case 'entity':
        return { ...payload, name: entityName, summary };
      case 'entry':
        return { ...payload, title, content };
      case 'relation':
        return { ...payload, relation };
      case 'event':
        return { ...payload, title, detail: content };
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
      ) : payload.type === 'relation' ? (
        <>
          <Text type="supporting" color="secondary">
            {payload.fromName} ⇄ {payload.toName}
          </Text>
          <TextInput label="新关系" value={relation} onChange={setRelation} />
        </>
      ) : (
        <>
          <Text type="supporting" color="secondary">
            实体：{payload.entityName}
          </Text>
          <TextInput label="标题" value={title} onChange={setTitle} />
          <TextArea label="经过" value={content} onChange={setContent} rows={5} />
        </>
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
          label="确认入库"
          variant="primary"
          size="sm"
          onClick={() => onConfirm(buildPatch())}
        />
        <Button label="丢弃" size="sm" onClick={onDiscard} />
      </Stack>
    </Stack>
  );
}
