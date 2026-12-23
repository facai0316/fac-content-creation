/**
 * 设定集图谱视图：reactflow 画布 + d3-force 预计算布局（按类别分簇）。
 *
 * reactflow 的画布容器与节点内部是第三方小组件的 HTML，等同 canvas 场景，
 * 不受「无原生 div」约束限制（Astryx 组件包外壳）；节点样式全部走主题 token。
 */
import { useMemo, type CSSProperties } from 'react';
import {
  Background,
  Handle,
  Position,
  ReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import {
  forceCollide,
  forceLink,
  forceManyBody,
  forceSimulation,
  forceX,
  forceY,
  type SimulationNodeDatum,
} from 'd3-force';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { Icon } from '@astryxdesign/core/Icon';
import { BookOpenIcon } from '@heroicons/react/24/outline';
import type { CodexCategory, CodexEntity, CodexEvent, CodexRelation } from '../api/types';
import { CATEGORY_ACCENT, CATEGORY_LABEL, RELATION_ACCENT } from './codexLabels';

/** 实体在第 N 章时点的呈现阶段。 */
type EntityPhase = 'active' | 'gone' | 'upcoming';

interface CodexNodeData extends Record<string, unknown> {
  name: string;
  category: CodexCategory;
  phase: EntityPhase;
  isPinned: boolean;
}

type CodexFlowNode = Node<CodexNodeData, 'codex'>;

interface LayoutDatum extends SimulationNodeDatum {
  id: string;
  category: string;
}

/** 实体在第 N 章的状态：未登场 / 已退场 / 在场。 */
function entityPhase(events: CodexEvent[], entity: CodexEntity, n: number): EntityPhase {
  const own = events.filter((event) => event.entityId === entity.id);
  if (own.length > 0) {
    const birth = Math.min(...own.map((event) => event.chapterIndex ?? 0));
    if (birth > n) return 'upcoming';
    const gone = own.some(
      (event) =>
        (event.kind === 'death' || event.kind === 'fall') &&
        (event.chapterIndex ?? 0) <= n,
    );
    if (gone) return 'gone';
  }
  // 没有事件时退回实体状态字段。
  return entity.status === 'dead' || entity.status === 'destroyed'
    ? 'gone'
    : 'active';
}

function CodexNode({ data, selected }: NodeProps<CodexFlowNode>) {
  const { name, category, phase, isPinned } = data;
  return (
    <div
      className={`codex-node${phase !== 'active' ? ' is-dim' : ''}${selected ? ' is-selected' : ''}`}
      style={{ '--node-accent': CATEGORY_ACCENT[category] } as CSSProperties}
    >
      <Handle
        type="target"
        position={Position.Top}
        className="codex-node-handle"
        isConnectable={false}
      />
      <span className="codex-node-dot" />
      <span className="codex-node-name">{name}</span>
      {isPinned ? <span className="codex-node-pin">常驻</span> : null}
      <span className="codex-node-cat">{CATEGORY_LABEL[category]}</span>
      <Handle
        type="source"
        position={Position.Bottom}
        className="codex-node-handle"
        isConnectable={false}
      />
    </div>
  );
}

const NODE_TYPES = { codex: CodexNode };

export function CodexGraph({
  entities,
  relations,
  events,
  chapterN,
  selectedId,
  onSelect,
}: {
  entities: CodexEntity[];
  relations: CodexRelation[];
  events: CodexEvent[];
  chapterN: number;
  selectedId: string | null;
  onSelect: (entityId: string) => void;
}) {
  const { flowNodes, flowEdges } = useMemo(() => {
    // d3-force 预计算布局：类别横向分簇，关系把相连实体拉近。
    const layoutNodes: LayoutDatum[] = entities.map((entity) => ({
      id: entity.id,
      category: entity.category,
    }));
    const links = relations
      .filter(
        (relation) =>
          entities.some((entity) => entity.id === relation.fromId) &&
          entities.some((entity) => entity.id === relation.toId),
      )
      .map((relation) => ({ source: relation.fromId, target: relation.toId }));
    const categoryCount = new Set(entities.map((entity) => entity.category)).size;
    const clusterSpan = 300;
    const origin = ((categoryCount - 1) * clusterSpan) / 2;
    const categories = [...new Set(entities.map((entity) => entity.category))];
    const clusterX = (category: string) =>
      categories.indexOf(category as CodexCategory) * clusterSpan - origin;

    forceSimulation<LayoutDatum>(layoutNodes)
      .force(
        'link',
        forceLink<LayoutDatum, { source: string; target: string }>(links)
          .id((node) => node.id)
          .distance(150)
          .strength(0.4),
      )
      .force('charge', forceManyBody().strength(-280))
      .force('collide', forceCollide(64))
      .force('x', forceX<LayoutDatum>((node) => clusterX(node.category)).strength(0.16))
      .force('y', forceY<LayoutDatum>(0).strength(0.06))
      .stop()
      .tick(220);

    const positions = new Map(
      layoutNodes.map((node) => [node.id, { x: node.x ?? 0, y: node.y ?? 0 }]),
    );

    const flowNodes: CodexFlowNode[] = entities.map((entity) => ({
      id: entity.id,
      type: 'codex' as const,
      position: positions.get(entity.id) ?? { x: 0, y: 0 },
      selected: entity.id === selectedId,
      data: {
        name: entity.name,
        category: entity.category,
        phase: entityPhase(events, entity, chapterN),
        isPinned: entity.isPinned,
      },
    }));

    const valid = relations.filter(
      (relation) =>
        relation.fromChapter <= chapterN &&
        (relation.toChapter === null || relation.toChapter >= chapterN) &&
        positions.has(relation.fromId) &&
        positions.has(relation.toId),
    );
    const flowEdges: Edge[] = valid.map((relation) => ({
      id: relation.id,
      source: relation.fromId,
      target: relation.toId,
      label: relation.relation,
      labelStyle: { fill: 'var(--color-text-secondary)', fontSize: 10 },
      labelBgStyle: { fill: 'var(--color-background-card)' },
      labelBgPadding: [6, 2] as [number, number],
      labelBgBorderRadius: 6,
      style: { stroke: RELATION_ACCENT[relation.kind] ?? RELATION_ACCENT.social, strokeWidth: 1.5 },
    }));

    return { flowNodes, flowEdges };
  }, [entities, relations, events, chapterN, selectedId]);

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

  return (
    // 画布容器：第三方 reactflow 组件要求固定尺寸的 HTML 容器（canvas 例外）。
    <div className="codex-graph">
      <ReactFlow
        nodes={flowNodes}
        edges={flowEdges}
        nodeTypes={NODE_TYPES}
        onNodeClick={(_, node) => onSelect(node.id)}
        fitView
        fitViewOptions={{ padding: 0.18 }}
        minZoom={0.15}
        maxZoom={1.5}
        nodesConnectable={false}
      >
        <Background gap={24} />
      </ReactFlow>
    </div>
  );
}
