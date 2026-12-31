import { create } from 'zustand';
import { api, errorMessage } from '../api/client';
import type {
  SyncDecisionInput,
  SyncServerScript,
  SyncStatus,
  SyncStatusInfo,
} from '../api/types';

/** 数据同步页：配置表单、同步执行与冲突裁决的唯一状态源。 */
type SyncStore = {
  /** 配置表单值；保存前仅存在于本地输入框。 */
  remoteUrl: string;
  token: string;
  /** 服务器启动脚本与命令（一键复制用）。 */
  scriptInfo: SyncServerScript | null;
  /** sync_status 的静态状态：是否已配置、上次同步时间、待决冲突。 */
  status: SyncStatusInfo | null;
  running: boolean;
  error: string | null;
  loadConfig: () => Promise<void>;
  saveConfig: () => Promise<void>;
  runSync: () => Promise<void>;
  resolveConflicts: (decisions: SyncDecisionInput[]) => Promise<void>;
  /** 停止同步：清掉远端地址与 token（输入框保留），同步按钮随之禁用。 */
  stopSync: () => Promise<void>;
};

/** 契约冲突（conflict 态）返回转页面状态：待决清单与上次同步时间同步进 status。 */
function statusFromRun(result: SyncStatus, previous: SyncStatusInfo | null): SyncStatusInfo {
  return {
    remoteUrlConfigured: previous?.remoteUrlConfigured ?? true,
    lastSyncedAt: result.lastSyncedAt,
    pendingConflicts: result.conflicts,
  };
}

export const useSyncStore = create<SyncStore>()((set, get) => ({
  remoteUrl: '',
  token: '',
  scriptInfo: null,
  status: null,
  running: false,
  error: null,

  loadConfig: async () => {
    try {
      const [status, url, token, scriptInfo] = await Promise.all([
        api.syncStatus(),
        api.getSetting('sync_remote_url'),
        api.getSetting('sync_token'),
        api.getSyncServerScript(),
      ]);
      set({
        status,
        remoteUrl: url ?? '',
        token: token ?? '',
        scriptInfo,
        error: null,
      });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  },

  saveConfig: async () => {
    const url = get().remoteUrl.trim();
    const token = get().token.trim();
    if (!url) {
      set({ error: '请填写同步服务器地址' });
      return;
    }
    try {
      await api.setSetting('sync_remote_url', url);
      await api.setSetting('sync_token', token || null);
      set({ status: await api.syncStatus(), error: null });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  },

  runSync: async () => {
    set({ running: true, error: null });
    try {
      const result = await api.syncRun();
      set({ status: statusFromRun(result, get().status) });
    } catch (err) {
      set({ error: errorMessage(err) });
    } finally {
      set({ running: false });
    }
  },

  resolveConflicts: async (decisions) => {
    set({ error: null });
    try {
      // 全部裁决后后端自动重走合并并上传，返回值已含最终状态。
      const result = await api.syncResolve(decisions);
      set({ status: statusFromRun(result, get().status) });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  },

  stopSync: async () => {
    try {
      await api.setSetting('sync_remote_url', null);
      await api.setSetting('sync_token', null);
      set({ status: await api.syncStatus(), error: null });
    } catch (err) {
      set({ error: errorMessage(err) });
    }
  },
}));
