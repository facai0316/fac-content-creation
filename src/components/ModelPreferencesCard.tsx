import { useCallback, useEffect, useState } from 'react';
import { Card } from '@astryxdesign/core/Card';
import { Selector } from '@astryxdesign/core/Selector';
import { Stack } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { api, errorMessage } from '../api/client';
import type {
  ModelPreferences,
  ModelSlot,
  ProviderWithModels,
} from '../api/types';

/** 四条管线各自职能不同，默认模型分开配置。 */
const SLOTS: { slot: ModelSlot; label: string; description: string }[] = [
  { slot: 'discuss', label: '讨论', description: '自由对话、搭设与一致性审核' },
  { slot: 'write', label: '码字', description: '续写与改写正文' },
  { slot: 'omni', label: '全能', description: '所有工具的对话模式' },
  { slot: 'extract', label: '自动提取', description: '回复后扫描正文提取设定提案' },
];

/** 按供应商分组的模型选项，供三个 Selector 复用。 */
function modelOptions(groups: ProviderWithModels[]) {
  return groups
    .filter((group) => group.models.length > 0)
    .map((group) => ({
      type: 'section' as const,
      title: group.provider.name,
      options: group.models.map((model) => ({
        value: model.id,
        label: model.displayName,
        description: model.name,
      })),
    }));
}

export function ModelPreferencesCard({
  groups,
}: {
  groups: ProviderWithModels[];
}) {
  const [prefs, setPrefs] = useState<ModelPreferences | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    void api
      .getModelPreferences()
      .then((next) => {
        if (alive) setPrefs(next);
      })
      .catch(() => {
        if (alive)
          setPrefs({ discuss: null, write: null, extract: null, omni: null });
      });
    return () => {
      alive = false;
    };
  }, [groups]);

  const change = useCallback(async (slot: ModelSlot, modelId: string | null) => {
    // 先落 UI 再保存，失败时提示但不回滚——下次进入页面会以库内为准。
    setPrefs((prev) => (prev ? { ...prev, [slot]: modelId } : prev));
    try {
      await api.setModelPreference(slot, modelId);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const options = modelOptions(groups);

  return (
    <Card padding={4}>
      <Stack direction="vertical" gap={3}>
        <Stack direction="vertical" gap={1}>
          <Text type="label">默认模型</Text>
          <Text type="supporting" color="secondary">
            三条管线职能不同，可以各配一个更合适的模型。聊天面板手动选择的模型始终优先；
            未配置的管线使用供应商默认模型。
          </Text>
        </Stack>
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        {SLOTS.map(({ slot, label, description }) => (
          <Stack
            key={slot}
            direction="horizontal"
            hAlign="between"
            vAlign="center"
            gap={3}
          >
            <Stack direction="vertical" gap={1}>
              <Text type="supporting">{label}</Text>
              <Text type="supporting" color="secondary">
                {description}
              </Text>
            </Stack>
            <Selector
              label={label}
              isLabelHidden
              size="sm"
              width={280}
              hasClear
              placeholder="跟随全局默认"
              value={prefs?.[slot] ?? null}
              options={options}
              emptyText="还没有可用模型"
              onChange={(value) => void change(slot, value)}
            />
          </Stack>
        ))}
      </Stack>
    </Card>
  );
}
