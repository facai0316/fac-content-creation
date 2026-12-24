import { useEffect, useState } from 'react';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Stack } from '@astryxdesign/core/Layout';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { NumberInput } from '@astryxdesign/core/NumberInput';
import { Selector } from '@astryxdesign/core/Selector';
import { Switch } from '@astryxdesign/core/Switch';
import { List, ListItem } from '@astryxdesign/core/List';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Spinner } from '@astryxdesign/core/Spinner';
import { api, errorMessage } from '../api/client';
import type { Model, Provider, RemoteModel } from '../api/types';
import { PROVIDER_PRESETS, getPreset } from '../lib/providerPresets';

/** 旧数据 kind 为 openai-compatible（带显式端点），映射到 custom 预设 */
function resolvePresetId(provider: Provider): string {
  const hasEndpoint = provider.kind === 'openai-compatible' || !!provider.baseUrl;
  const matched = PROVIDER_PRESETS.find((p) => p.namespace === provider.kind);
  if (hasEndpoint && matched?.namespace === 'openai') return 'custom';
  return matched?.id ?? 'custom';
}

export function ProviderFormDialog({
  provider,
  onClose,
  onSaved,
}: {
  provider: Provider | null;
  onClose: () => void;
  onSaved: () => Promise<void>;
}) {
  const [name, setName] = useState(provider?.name ?? '');
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? '');
  const [apiKey, setApiKey] = useState('');
  // 编辑时按 kind 回显预设；选中即预填名称（kind 由预设 namespace 决定）
  const [presetId, setPresetId] = useState(() =>
    provider ? resolvePresetId(provider) : PROVIDER_PRESETS[0].id,
  );
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const preset = getPreset(presetId);
  // 需要自定义端点的预设（custom），或已有端点时保留输入框以便查看/修改
  const showBaseUrl = preset.needsBaseUrl || !!baseUrl;

  const pickPreset = (id: string) => {
    setPresetId(id);
    const picked = getPreset(id);
    setName(picked.name);
    setBaseUrl('');
  };

  const submit = async () => {
    setIsSaving(true);
    try {
      await api.saveProvider({
        id: provider?.id ?? null,
        name,
        kind: preset.namespace,
        baseUrl,
        apiKey: apiKey.trim() ? apiKey.trim() : null,
      });
      await onSaved();
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      width={520}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title={provider ? '编辑供应商' : '添加供应商'}
          subtitle="目前适配 OpenAI 兼容协议（/chat/completions 与 /models）。"
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        <Selector
          label="供应商预设"
          value={presetId}
          onChange={(value) => value && pickPreset(value)}
          options={PROVIDER_PRESETS.map((p) => ({
            value: p.id,
            label: p.label,
            description: p.hint,
          }))}
          description="选中后自动填入名称，协议由 genai 适配；多数预设无需填端点。"
        />
        <TextInput
          label="名称"
          value={name}
          onChange={setName}
          isRequired
          placeholder="例如：DeepSeek"
        />
        {showBaseUrl ? (
          <TextInput
            label="Base URL"
            value={baseUrl}
            onChange={setBaseUrl}
            isRequired={preset.needsBaseUrl}
            placeholder="https://api.example.com/v1"
            description="会拼接 /chat/completions 与 /models，不要以斜杠结尾。"
          />
        ) : null}
        <TextInput
          label="API Key"
          type="password"
          value={apiKey}
          onChange={setApiKey}
          isOptional
          placeholder={
            provider?.hasApiKey
              ? '已保存，留空则不修改'
              : preset?.apiKeyHint
                ? `在 ${preset.apiKeyHint} 获取`
                : '本地网关可留空'
          }
          description="AES-256-GCM 加密存入本地 SQLite，其余表只保存引用。"
        />
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onClose} />
          <Button
            label={provider ? '保存' : '添加'}
            variant="primary"
            isLoading={isSaving}
            onClick={() => void submit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}

export function ModelFormDialog({
  providerId,
  model,
  onClose,
  onSaved,
}: {
  providerId: string;
  model: Model | null;
  onClose: () => void;
  onSaved: () => Promise<void>;
}) {
  const [name, setName] = useState(model?.name ?? '');
  const [displayName, setDisplayName] = useState(model?.displayName ?? '');
  const [contextWindow, setContextWindow] = useState<number | null>(
    model?.contextWindow ?? 32000,
  );
  const [temperature, setTemperature] = useState<number | null>(
    model?.temperature ?? 0.7,
  );
  const [isDefault, setIsDefault] = useState(model?.isDefault ?? false);
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    if (!name.trim()) {
      setError('模型标识不能为空');
      return;
    }
    setIsSaving(true);
    try {
      await api.saveModel({
        id: model?.id ?? null,
        providerId,
        name,
        displayName,
        contextWindow: contextWindow ?? 32000,
        temperature: temperature ?? 0.7,
        isDefault,
      });
      await onSaved();
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      width={500}
      padding={4}
      purpose="form">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title={model ? '编辑模型' : '添加模型'}
          subtitle="上下文窗口与温度会用于该模型的生成请求。"
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        <TextInput
          label="模型标识"
          value={name}
          onChange={setName}
          isRequired
          hasAutoFocus
          placeholder="例如：deepseek-chat"
        />
        <TextInput
          label="显示名称"
          value={displayName}
          onChange={setDisplayName}
          isOptional
          placeholder="留空则用模型标识"
        />
        <NumberInput
          label="上下文窗口"
          value={contextWindow}
          onChange={setContextWindow}
          min={1000}
          step={1000}
          units="tokens"
          hasNumberSteppers
        />
        <NumberInput
          label="温度"
          value={temperature}
          onChange={setTemperature}
          min={0}
          max={2}
          step={0.1}
        />
        <Switch
          label="设为该供应商的默认模型"
          value={isDefault}
          onChange={setIsDefault}
        />
        {error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : null}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onClose} />
          <Button
            label={model ? '保存' : '添加'}
            variant="primary"
            isLoading={isSaving}
            onClick={() => void submit()}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}

export function RemoteModelsDialog({
  provider,
  existingNames,
  onClose,
  onImported,
}: {
  provider: Provider;
  existingNames: string[];
  onClose: () => void;
  onImported: () => Promise<void>;
}) {
  const [models, setModels] = useState<RemoteModel[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [imported, setImported] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .fetchRemoteModels(provider.id)
      .then((rows) => {
        if (!cancelled) setModels(rows);
      })
      .catch((err) => {
        if (!cancelled) setError(errorMessage(err));
      })
      .finally(() => {
        if (!cancelled) setIsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [provider.id]);

  const add = async (remoteModel: RemoteModel) => {
    setBusy(remoteModel.id);
    try {
      await api.saveModel({
        providerId: provider.id,
        name: remoteModel.id,
        displayName: remoteModel.id,
        contextWindow: 32000,
        temperature: 0.7,
        isDefault: existingNames.length + imported.length === 0,
      });
      setImported((prev) => [...prev, remoteModel.id]);
      await onImported();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onClose()}
      width={720}
      padding={4}
      purpose="info">
      <Stack direction="vertical" gap={3}>
        <DialogHeader
          title="拉取模型列表"
          subtitle={`来自 ${provider.name} 的 /models 接口`}
          onOpenChange={(open) => !open && onClose()}
          hasDivider
        />
        {isLoading ? (
          <Stack direction="vertical" gap={2} hAlign="center" padding={6}>
            <Spinner size="lg" aria-label="正在拉取模型列表" />
            <Text type="supporting" color="secondary">
              正在请求供应商…
            </Text>
          </Stack>
        ) : error ? (
          <Text type="supporting" color="primary">
            {error}
          </Text>
        ) : models.length === 0 ? (
          <EmptyState title="供应商没有返回模型" isCompact />
        ) : (
          <Stack direction="vertical" gap={0} className="dialog-scroll-body">
            <List density="compact" hasDividers>
              {models.map((remoteModel) => {
                const isExisting = existingNames.includes(remoteModel.id);
                const isImported = imported.includes(remoteModel.id);
                return (
                  <ListItem
                    key={remoteModel.id}
                    label={remoteModel.id}
                    description={remoteModel.ownedBy ?? undefined}
                    endContent={
                      isExisting || isImported ? (
                        <Text type="supporting" color="secondary">
                          已添加
                        </Text>
                      ) : (
                        <Button
                          label="添加"
                          size="sm"
                          isLoading={busy === remoteModel.id}
                          onClick={() => void add(remoteModel)}
                        />
                      )
                    }
                  />
                );
              })}
            </List>
          </Stack>
        )}
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="关闭" variant="ghost" onClick={onClose} />
        </Stack>
      </Stack>
    </Dialog>
  );
}

export function ConfirmDialog({
  title,
  description,
  confirmLabel,
  isBusy,
  onCancel,
  onConfirm,
}: {
  title: string;
  description: string;
  confirmLabel: string;
  isBusy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <Dialog
      isOpen
      onOpenChange={(open) => !open && onCancel()}
      width={420}
      padding={4}
      purpose="required">
      <Stack direction="vertical" gap={3}>
        <DialogHeader title={title} onOpenChange={(open) => !open && onCancel()} />
        <Text type="body">{description}</Text>
        <Stack direction="horizontal" gap={2} hAlign="end">
          <Button label="取消" variant="ghost" onClick={onCancel} />
          <Button
            label={confirmLabel}
            variant="destructive"
            isLoading={isBusy}
            onClick={onConfirm}
          />
        </Stack>
      </Stack>
    </Dialog>
  );
}
