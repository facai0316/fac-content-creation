import { useEffect, useRef } from 'react';
import { api } from '../api/client';
import type { CodexMaintenanceSurface } from '../api/types';
import { useWorkspaceStore } from '../stores/workspaceStore';

/** 单次写入的累计秒数下限：每 30 秒落一条，减少记录数。 */
const FLUSH_INTERVAL = 30;

/**
 * 维护耗时埋点（08 阶段主指标 1）：组件挂载期间且页面可见时逐秒累计，
 * 满 30 秒、页面隐藏或卸载时写入 codex_maintenance_log，归属当前书/章。
 * 覆盖面板上的点击、输入与等待，不区分具体动作。
 */
export function useMaintenanceTimer(surface: CodexMaintenanceSurface) {
  const pendingRef = useRef(0);

  useEffect(() => {
    const flush = () => {
      const seconds = pendingRef.current;
      pendingRef.current = 0;
      if (seconds <= 0) return;
      const { selectedBookId, selectedChapterId } = useWorkspaceStore.getState();
      if (!selectedBookId) return;
      void api
        .logCodexMaintenance(selectedBookId, selectedChapterId, surface, seconds)
        .catch(() => {
          // 埋点失败不干扰创作流程。
        });
    };
    const tick = window.setInterval(() => {
      if (document.visibilityState !== 'visible') return;
      pendingRef.current += 1;
      if (pendingRef.current >= FLUSH_INTERVAL) flush();
    }, 1000);
    const onVisibility = () => {
      if (document.visibilityState === 'hidden') flush();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      flush();
      window.clearInterval(tick);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [surface]);
}
