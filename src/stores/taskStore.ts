import { create } from 'zustand';
import { listen } from '@tauri-apps/api/event';
import { api, isTauri } from '../api/client';
import type { BackgroundTask } from '../api/types';

/** 后台任务登记表（后端 task://update 每次状态变化广播整条任务）的前端镜像。 */
type TaskStore = {
  /** 全部任务，新的在前。 */
  tasks: BackgroundTask[];
  /** 拉取登记表：挂载时调一次，补齐订阅建立前发生的变化。 */
  load: () => Promise<void>;
  /** 合并一条任务（按 id 覆盖或前插）。 */
  upsert: (task: BackgroundTask) => void;
  /** 清空已结束的任务；运行中的保留。 */
  clearFinished: () => void;
  /** 订阅 task://update，返回取消函数；幂等，由壳层挂载时调用一次。 */
  subscribe: () => () => void;
};

/** 运行中：还没有结果的任务，图标上显示提醒点。 */
export const isTaskActive = (task: BackgroundTask) => task.status === 'queued' || task.status === 'running';

export const useTaskStore = create<TaskStore>()((set) => {
  let unlisten: (() => void) | null = null;

  return {
    tasks: [],

    load: async () => {
      try {
        set({ tasks: await api.listBackgroundTasks() });
      } catch {
        // 拉取失败不打断界面；之后的状态变化仍会经事件补上。
      }
    },

    upsert: (task) =>
      set((state) => {
        const exists = state.tasks.some((item) => item.id === task.id);
        return {
          tasks: exists
            ? state.tasks.map((item) => (item.id === task.id ? task : item))
            : [task, ...state.tasks],
        };
      }),

    clearFinished: () => set((state) => ({ tasks: state.tasks.filter(isTaskActive) })),

    subscribe: () => {
      if (!isTauri || unlisten) return () => {};
      let disposed = false;
      void listen<BackgroundTask>('task://update', (event) => {
        set((state) => ({
          tasks: state.tasks.some((item) => item.id === event.payload.id)
            ? state.tasks.map((item) => (item.id === event.payload.id ? event.payload : item))
            : [event.payload, ...state.tasks],
        }));
      })
        .then((fn) => {
          // 壳层已在等待期内卸载：立即退订，避免泄漏。
          if (disposed) {
            fn();
            return;
          }
          unlisten = fn;
        })
        .catch(() => {
          // 非 Tauri 环境或订阅失败：静默，预览页没有后台任务事件。
        });
      return () => {
        disposed = true;
        unlisten?.();
        unlisten = null;
      };
    },
  };
});
