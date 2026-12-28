/**
 * 设定集图谱视图：reactflow 画布 + d3-hierarchy 预计算树布局。
 *
 * 以选中实体为根沿有效关系 BFS 建树（根在顶、向下展开），每个实体只在
 * 首次发现的边上出现（环被天然剪掉）；点击节点即重新生根。
 * 关系数为 0 的孤立实体不进图谱。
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
import { hierarchy, tree } from 'd3-hierarchy';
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

interface TreeDatum {
  id: string;
  /** 连向父节点的关系（根为 null）。 */
  relation: CodexRelation | null;
  children: TreeDatum[];
}

interface Positioned {
  id: string;
  parentId: string | null;
  relation: CodexRelation | null;
  x: number;
  y: number;
}

// 布局间距（px）：d3.tree nodeSize = [兄弟水平间距, 层间垂直间距]。
const TD_NODE_SIZE: [number, number] = [140, 96];

/** 关系种类的排序权重：亲缘在前、社交垫后，兄弟节点顺序稳定。 */
const KIND_ORDER = ['kinship', 'belonging', 'alliance', 'hostile', 'social'];

function kindRank(kind: string): number {
  const index = KIND_ORDER.indexOf(kind);
  return index === -1 ? KIND_ORDER.length : index;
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

/** 沿关系 BFS 建树：每个实体只在首次发现的边上挂载，环被剪掉。 */
function buildTree(rootId: string, adjacency: Map<string, { relation: CodexRelation; otherId: string }[]>): TreeDatum {
  const root: TreeDatum = { id: rootId, relation: null, children: [] };
  const visited = new Set([rootId]);
  const queue: TreeDatum[] = [root];
  while (queue.length > 0) {
    const current = queue.shift()!;
    const neighbors = (adjacency.get(current.id) ?? [])
      .filter((neighbor) => !visited.has(neighbor.otherId))
      .sort(
        (a, b) =>
          kindRank(a.relation.kind) - kindRank(b.relation.kind) ||
          a.relation.relation.localeCompare(b.relation.relation),
      );
    for (const neighbor of neighbors) {
      visited.add(neighbor.otherId);
      const child: TreeDatum = { id: neighbor.otherId, relation: neighbor.relation, children: [] };
      current.children.push(child);
      queue.push(child);
    }
  }
  return root;
}

function layoutTree(rootId: string, adjacency: Map<string, { relation: CodexRelation; otherId: string }[]>): Positioned[] {
  const rootDatum = buildTree(rootId, adjacency);
  const laid = tree<TreeDatum>().nodeSize(TD_NODE_SIZE)(hierarchy(rootDatum));
  return laid.descendants().map((node) => ({
    id: node.data.id,
    parentId: node.parent?.data.id ?? null,
    relation: node.data.relation,
    x: node.x,
    y: node.y,
  }));
}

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
    const entityIds = new Set(entities.map((entity) => entity.id));
    // 章节区间过滤：只画当前章时点有效的关系。
    const valid = relations.filter(
      (relation) =>
        relation.fromChapter <= chapterN &&
        (relation.toChapter === null || relation.toChapter >= chapterN) &&
        entityIds.has(relation.fromId) &&
        entityIds.has(relation.toId),
    );
    // 关系数为 0 的实体不进图谱。
    const connectedIds = new Set<string>();
    for (const relation of valid) {
      connectedIds.add(relation.fromId);
      connectedIds.add(relation.toId);
    }
    const visible = entities.filter((entity) => connectedIds.has(entity.id));
    if (visible.length === 0) return { flowNodes: [], flowEdges: [] };

    const root = visible.find((entity) => entity.id === selectedId) ?? visible[0];

    // 双向邻接表；同一对实体的重复关系由 BFS 去重，只保留首条。
    const adjacency = new Map<string, { relation: CodexRelation; otherId: string }[]>();
    for (const relation of valid) {
      if (!adjacency.has(relation.fromId)) adjacency.set(relation.fromId, []);
      adjacency.get(relation.fromId)!.push({ relation, otherId: relation.toId });
      if (!adjacency.has(relation.toId)) adjacency.set(relation.toId, []);
      adjacency.get(relation.toId)!.push({ relation, otherId: relation.fromId });
    }

    const positioned = layoutTree(root.id, adjacency);
    const entityById = new Map(visible.map((entity) => [entity.id, entity]));

    const flowNodes: CodexFlowNode[] = positioned.map((item) => {
      const entity = entityById.get(item.id)!;
      return {
        id: entity.id,
        type: 'codex' as const,
        position: { x: item.x, y: item.y },
        selected: entity.id === selectedId,
        data: {
          name: entity.name,
          category: entity.category,
          phase: entityPhase(events, entity, chapterN),
          isPinned: entity.isPinned,
        },
      };
    });

    const flowEdges: Edge[] = positioned
      .filter((item) => item.parentId !== null && item.relation !== null)
      .map((item) => ({
        id: item.relation!.id,
        source: item.parentId!,
        target: item.id,
        label: item.relation!.relation,
        labelStyle: { fill: 'var(--color-text-secondary)', fontSize: 10 },
        labelBgStyle: { fill: 'var(--color-background-card)' },
        labelBgPadding: [6, 2] as [number, number],
        labelBgBorderRadius: 6,
        style: {
          stroke: RELATION_ACCENT[item.relation!.kind] ?? RELATION_ACCENT.social,
          strokeWidth: 1.5,
        },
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

  if (flowNodes.length === 0) {
    return (
      <Stack className="codex-view-empty" direction="vertical" gap={2} hAlign="center" vAlign="center">
        <Icon icon={BookOpenIcon} size="sm" color="secondary" />
        <Text type="supporting" color="secondary">
          还没有实体关系记录
          <br />
          在「实体」视图补充关系，或让 AI 提议后确认入库。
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
