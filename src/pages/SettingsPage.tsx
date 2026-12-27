import { useCallback, useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { Heading } from '@astryxdesign/core/Heading';
import { Badge } from '@astryxdesign/core/Badge';
import { Divider } from '@astryxdesign/core/Divider';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { List, ListItem } from '@astryxdesign/core/List';
import { PencilSquareIcon, TrashIcon } from '@heroicons/react/24/outline';
import { api, errorMessage } from '../api/client';
import type {
  AppInfo,
  Model,
  Provider,
  ProviderWithModels,
} from '../api/types';
import {
  ConfirmDialog,
  ModelFormDialog,
  ProviderFormDialog,
  RemoteModelsDialog,
} from '../components/SettingsDialogs';
import { ModelPreferencesCard } from '../components/ModelPreferencesCard';
import { PageCard } from '../layout/PageCard';

export function SettingsPage() {
  const [groups, setGroups] = useState<ProviderWithModels[]>([]);
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyProvider, setBusyProvider] = useState<string | null>(null);

  const [providerForm, setProviderForm] = useState<{
    editing: Provider | null;
  } | null>(null);
  const [modelForm, setModelForm] = useState<{
    providerId: string;
    editing: Model | null;
  } | null>(null);
  const [remoteFor, setRemoteFor] = useState<Provider | null>(null);
  const [pendingDelete, setPendingDelete] = useState<Provider | null>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await api.listProviders();
      setGroups(next);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    // eslint-disable-next-line react/set-state-in-effect -- 初始加载刷新列表
    void refresh();
    api
      .appInfo()
      .then(setAppInfo)
      .catch(() => setAppInfo(null));
  }, [refresh]);

  const deleteProvider = async (provider: Provider) => {
    setBusyProvider(provider.id);
    try {
      await api.deleteProvider(provider.id);
      await refresh();
      setPendingDelete(null);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyProvider(null);
    }
  };

  const deleteModel = async (id: string) => {
    try {
      await api.deleteModel(id);
      await refresh();
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  return (
    <>
      <PageCard>
        <Stack className="page" direction="vertical" gap={4}>
        <Stack direction="vertical" gap={1}>
          <h2 className="page-title">设置</h2>
          <p className="page-sub">
            供应商与模型配置。API Key 经 AES-GCM 加密存入本地 SQLite，其余表只保存引用。
          </p>
        </Stack>
        <Stack direction="vertical" gap={4} maxWidth={960}>
              <ModelPreferencesCard groups={groups} />

              <Stack direction="horizontal" hAlign="between" vAlign="center">
                <Text type="label">供应商</Text>
                <Button
                  label="添加供应商"
                  variant="primary"
                  onClick={() => setProviderForm({ editing: null })}
                />
              </Stack>

              {error ? (
                <Text type="supporting" color="primary">
                  {error}
                </Text>
              ) : null}

              {isLoading ? (
                <Text type="supporting" color="secondary">
                  正在读取配置…
                </Text>
              ) : groups.length === 0 ? (
                <Card variant="muted" padding={4}>
                  <EmptyState
                    title="还没有供应商"
                    description="先添加一个 OpenAI 兼容供应商，再导入或手动添加模型。"
                    isCompact
                    actions={
                      <Button
                        label="添加供应商"
                        variant="primary"
                        onClick={() => setProviderForm({ editing: null })}
                      />
                    }
                  />
                </Card>
              ) : (
                groups.map((group) => (
                  <Card key={group.provider.id} padding={4}>
                    <Stack direction="vertical" gap={3}>
                      <Stack
                        direction="horizontal"
                        hAlign="between"
                        vAlign="center">
                        <Stack direction="horizontal" gap={2} vAlign="center">
                          <Heading level={3} accessibilityLevel={3}>
                            {group.provider.name}
                          </Heading>
                          <Badge
                            label={
                              group.provider.hasApiKey
                                ? 'Key 已保存'
                                : '未配置 Key'
                            }
                            variant={
                              group.provider.hasApiKey ? 'success' : 'warning'
                            }
                          />
                        </Stack>
                        <Stack direction="horizontal" gap={1}>
                          <Button
                            label="编辑"
                            size="sm"
                            onClick={() =>
                              setProviderForm({ editing: group.provider })
                            }
                          />
                          <Button
                            label="删除"
                            size="sm"
                            variant="destructive"
                            onClick={() => setPendingDelete(group.provider)}
                          />
                        </Stack>
                      </Stack>

                      <Text type="supporting" color="secondary">
                        {group.provider.baseUrl || '默认端点'} ·{' '}
                        {group.provider.kind}
                      </Text>

                      <Divider />

                      <Stack direction="horizontal" hAlign="between" vAlign="center">
                        <Text type="label">模型</Text>
                        <Stack direction="horizontal" gap={1}>
                          <Button
                            label="添加模型"
                            size="sm"
                            onClick={() =>
                              setModelForm({
                                providerId: group.provider.id,
                                editing: null,
                              })
                            }
                          />
                          <Button
                            label="拉取模型列表"
                            size="sm"
                            onClick={() => setRemoteFor(group.provider)}
                          />
                        </Stack>
                      </Stack>

                      {group.models.length === 0 ? (
                        <Text type="supporting" color="secondary">
                          还没有模型，可以手动添加或从供应商拉取。
                        </Text>
                      ) : (
                        <List density="compact" hasDividers>
                          {group.models.map((model) => (
                            <ListItem
                              key={model.id}
                              label={model.displayName}
                              description={`${model.name} · ${model.contextWindow.toLocaleString()} tokens · 温度 ${model.temperature}`}
                              endContent={
                                <Stack
                                  direction="horizontal"
                                  gap={1}
                                  vAlign="center">
                                  {model.isDefault ? (
                                    <Badge label="默认" variant="blue" />
                                  ) : null}
                                  <IconButton
                                    label="编辑模型"
                                    variant="ghost"
                                    size="sm"
                                    icon={
                                      <Icon icon={PencilSquareIcon} size="sm" />
                                    }
                                    onClick={() =>
                                      setModelForm({
                                        providerId: group.provider.id,
                                        editing: model,
                                      })
                                    }
                                  />
                                  <IconButton
                                    label="删除模型"
                                    variant="ghost"
                                    size="sm"
                                    icon={<Icon icon={TrashIcon} size="sm" color="error" />}
                                    onClick={() => void deleteModel(model.id)}
                                  />
                                </Stack>
                              }
                            />
                          ))}
                        </List>
                      )}
                    </Stack>
                  </Card>
                ))
              )}

              <Divider />
              <Stack direction="vertical" gap={1}>
                <Text type="label">数据位置</Text>
                <Text type="supporting" color="secondary">
                  {appInfo ? `${appInfo.dbPath}（${appInfo.platform}）` : '读取中…'}
                </Text>
              </Stack>
        </Stack>
      </Stack>
      </PageCard>

      {providerForm ? (
        <ProviderFormDialog
          provider={providerForm.editing}
          onClose={() => setProviderForm(null)}
          onSaved={refresh}
        />
      ) : null}

      {modelForm ? (
        <ModelFormDialog
          providerId={modelForm.providerId}
          model={modelForm.editing}
          onClose={() => setModelForm(null)}
          onSaved={refresh}
        />
      ) : null}

      {remoteFor ? (
        <RemoteModelsDialog
          provider={remoteFor}
          existingNames={
            groups.find((group) => group.provider.id === remoteFor.id)?.models.map(
              (model) => model.name,
            ) ?? []
          }
          onClose={() => setRemoteFor(null)}
          onImported={refresh}
        />
      ) : null}

      {pendingDelete ? (
        <ConfirmDialog
          title="删除供应商？"
          description={`将删除「${pendingDelete.name}」及其全部模型配置，钥匙串中的 API Key 也会一并清理。`}
          confirmLabel="删除"
          isBusy={busyProvider === pendingDelete.id}
          onCancel={() => setPendingDelete(null)}
          onConfirm={() => void deleteProvider(pendingDelete)}
        />
      ) : null}
    </>
  );
}
