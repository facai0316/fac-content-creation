import { useEffect, useState } from 'react';
import { Stack } from '@astryxdesign/core/Layout';
import { Card } from '@astryxdesign/core/Card';
import { Button } from '@astryxdesign/core/Button';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Heading } from '@astryxdesign/core/Heading';
import { Badge } from '@astryxdesign/core/Badge';
import { Divider } from '@astryxdesign/core/Divider';
import { Switch } from '@astryxdesign/core/Switch';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import type { SyncConflict, SyncDecisionInput } from '../api/types';
import { PageCard } from '../layout/PageCard';
import { useSyncStore } from '../stores/syncStore';

const CONFLICT_TABLE_LABEL: Record<string, string> = {
  chapter: '章节',
  draft: '草稿',
};

/** 远端行的修改时间（合并时抓取的远端整行里带 updated_at）。 */
function remoteUpdatedAt(conflict: SyncConflict): string | null {
  const value = conflict.remoteRow['updated_at'];
  return typeof value === 'string' ? value : null;
}

function formatTime(iso: string | null): string {
  if (!iso) return '从未同步';
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? iso
    : date.toLocaleString('zh-CN', { hour12: false });
}

/** 一键复制：桌面端与浏览器 mock 都走 navigator.clipboard。 */
function CopyButton({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      label={copied ? '已复制' : '复制'}
      size="sm"
      isDisabled={!text}
      onClick={() => {
        void navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        });
      }}
      aria-label={`${label}：复制到剪贴板`}
    />
  );
}

/** 单条待决冲突：章/草稿名 + 远端修改时间 + 三选裁决按钮。 */
function ConflictCard({
  conflict,
  onResolve,
}: {
  conflict: SyncConflict;
  onResolve: (decision: SyncDecisionInput) => void;
}) {
  const base: Omit<SyncDecisionInput, 'action'> = {
    table: conflict.table,
    rowId: conflict.rowId,
  };
  return (
    <Card padding={3}>
      <Stack direction="vertical" gap={2}>
        <Stack direction="horizontal" gap={2} vAlign="center">
          <Badge label={CONFLICT_TABLE_LABEL[conflict.table] ?? conflict.table} variant="warning" />
          <Text type="label">{conflict.label || conflict.rowId}</Text>
        </Stack>
        <Text type="supporting" color="secondary">
          远端修改时间：{formatTime(remoteUpdatedAt(conflict))} · 本地与远端都改过这一条，请裁决保留哪边。
        </Text>
        <Stack direction="horizontal" gap={1}>
          <Button
            label="用服务上的"
            size="sm"
            onClick={() => onResolve({ ...base, action: 'use_remote' })}
          />
          <Button
            label="用本地的"
            size="sm"
            onClick={() => onResolve({ ...base, action: 'use_local' })}
          />
          <Button
            label="跳过"
            size="sm"
            variant="ghost"
            onClick={() => onResolve({ ...base, action: 'skip' })}
          />
        </Stack>
      </Stack>
    </Card>
  );
}

export function SyncPage() {
  const remoteUrl = useSyncStore((state) => state.remoteUrl);
  const token = useSyncStore((state) => state.token);
  const scriptInfo = useSyncStore((state) => state.scriptInfo);
  const status = useSyncStore((state) => state.status);
  const running = useSyncStore((state) => state.running);
  const error = useSyncStore((state) => state.error);

  const isSyncEnabled = status?.remoteUrlConfigured ?? false;
  const pendingConflicts = status?.pendingConflicts ?? [];
  const hasPending = pendingConflicts.length > 0;

  useEffect(() => {
    void useSyncStore.getState().loadConfig();
  }, []);

  const resolve = (decision: SyncDecisionInput) => {
    void useSyncStore.getState().resolveConflicts([decision]);
  };
  const resolveAll = (action: 'use_remote' | 'use_local') => {
    void useSyncStore
      .getState()
      .resolveConflicts(
        pendingConflicts.map(({ table, rowId }) => ({ table, rowId, action })),
      );
  };

  return (
    <PageCard>
      <Stack className="page" direction="vertical" gap={4}>
        <Stack direction="vertical" gap={1}>
          <h2 className="page-title">数据同步</h2>
          <p className="page-sub">
            手动把本书数据同步到自己的服务器，两台设备各配一次即可。仅手动触发，不同步 API 密钥。
          </p>
        </Stack>

        <Stack direction="vertical" gap={4} maxWidth={960}>
          {/* 配置区 */}
          <Card padding={4}>
            <Stack direction="vertical" gap={3}>
              <Stack direction="horizontal" gap={2} vAlign="center">
                <Heading level={3} accessibilityLevel={3}>
                  同步服务器
                </Heading>
                <Badge
                  label={isSyncEnabled ? '已启用' : '未配置'}
                  variant={isSyncEnabled ? 'success' : 'warning'}
                />
              </Stack>
              <TextInput
                label="远端地址"
                value={remoteUrl}
                onChange={(value) => useSyncStore.setState({ remoteUrl: value })}
                placeholder="http://<服务器>:<端口>/writers.db"
              />
              <TextInput
                label="访问令牌"
                type="password"
                value={token}
                onChange={(value) => useSyncStore.setState({ token: value })}
                placeholder="与服务端 SYNC_TOKEN 一致"
                isOptional
              />
              <Stack direction="horizontal" gap={2} vAlign="center">
                <Button
                  label="保存配置"
                  variant="primary"
                  isDisabled={!remoteUrl.trim()}
                  onClick={() => void useSyncStore.getState().saveConfig()}
                />
                <Switch
                  label="停止同步"
                  value={isSyncEnabled}
                  onChange={(enabled) => {
                    if (enabled) void useSyncStore.getState().saveConfig();
                    else void useSyncStore.getState().stopSync();
                  }}
                />
              </Stack>
              <Text type="supporting" color="secondary">
                停止同步会清掉已保存的远端地址与令牌（上方输入框内容保留），同步按钮随之禁用。
              </Text>
            </Stack>
          </Card>

          {/* 服务器脚本区 */}
          <Card padding={4}>
            <Stack direction="vertical" gap={3}>
              <Stack direction="horizontal" hAlign="between" vAlign="center">
                <Heading level={3} accessibilityLevel={3}>
                  服务器脚本
                </Heading>
                <CopyButton
                  label="启动命令"
                  text={
                    scriptInfo
                      ? `${scriptInfo.command}\n\n${scriptInfo.script}`
                      : ''
                  }
                />
              </Stack>
              <Text type="supporting" color="secondary">
                把下面的脚本放到服务器任意目录，替换命令中的令牌与库路径后启动。服务器只有一个
                Python 标准库脚本，无需安装依赖。
              </Text>
              {scriptInfo?.command ? (
                <Stack direction="vertical" gap={1}>
                  <Text type="label">启动命令</Text>
                  <Text type="supporting" color="secondary">
                    {scriptInfo.command}
                  </Text>
                </Stack>
              ) : null}
              {scriptInfo?.script ? (
                <Stack direction="vertical" gap={1}>
                  <Text type="label">脚本内容（sync_server.py）</Text>
                  <Text type="supporting" color="secondary">
                    {scriptInfo.script.length.toLocaleString()} 字符，点右上角「复制」获取完整脚本。
                  </Text>
                </Stack>
              ) : null}
            </Stack>
          </Card>

          {/* 同步区 */}
          <Card padding={4}>
            <Stack direction="vertical" gap={3}>
              <Stack direction="horizontal" hAlign="between" vAlign="center">
                <Heading level={3} accessibilityLevel={3}>
                  同步
                </Heading>
                <Button
                  label={running ? '同步中…' : '开始同步'}
                  variant="primary"
                  isDisabled={!isSyncEnabled || running || hasPending}
                  isLoading={running}
                  onClick={() => void useSyncStore.getState().runSync()}
                />
              </Stack>
              <Stack direction="horizontal" gap={2} vAlign="center">
                <Text type="label">上次同步</Text>
                <Text type="supporting" color="secondary">
                  {formatTime(status?.lastSyncedAt ?? null)}
                </Text>
                {hasPending ? (
                  <Badge
                    label={`冲突 ${pendingConflicts.length} 条待裁决`}
                    variant="warning"
                  />
                ) : null}
              </Stack>
              <Text type="supporting" color="secondary">
                {hasPending
                  ? '本地已合并远端改动，但正文冲突未裁决前不会上传。'
                  : '上传时若另一台设备刚传过，会自动重走下载合并（最多 3 轮），无需手动干预。'}
              </Text>
            </Stack>
          </Card>

          {/* 冲突区 */}
          {hasPending ? (
            <>
              <Divider />
              <Stack direction="vertical" gap={3}>
                <Stack direction="horizontal" hAlign="between" vAlign="center">
                  <Text type="label">待裁决冲突</Text>
                  <Stack direction="horizontal" gap={1}>
                    <Button label="全部用服务上的" size="sm" onClick={() => resolveAll('use_remote')} />
                    <Button label="全部用本地的" size="sm" onClick={() => resolveAll('use_local')} />
                  </Stack>
                </Stack>
                {pendingConflicts.map((conflict) => (
                  <ConflictCard
                    key={`${conflict.table}:${conflict.rowId}`}
                    conflict={conflict}
                    onResolve={resolve}
                  />
                ))}
              </Stack>
            </>
          ) : null}

          {error ? (
            <Card variant="muted" padding={3}>
              <EmptyState
                title="操作没有完成"
                description={error}
                isCompact
              />
            </Card>
          ) : null}
        </Stack>
      </Stack>
    </PageCard>
  );
}
