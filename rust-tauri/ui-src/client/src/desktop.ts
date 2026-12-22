/**
 * Tauri bridge for the desktop shell features the original Electron preload
 * exposed (`window.electronAPI`) plus a save dialog that works inside a webview.
 *
 * This module is the only place in the UI that knows the app runs under Tauri.
 */

type WindowAction = 'minimize' | 'maximize' | 'close' | 'quit';

interface ElectronApi {
  notify: (title: string, body: string) => void;
  updateStats: (stats: { pending: number; completed: number; overdue: number }) => void;
  windowControl: (action: WindowAction) => void;
  bringToFront: () => void;
  openExternal: (url: string) => void;
  onMaximizedStateChange: (cb: (maximized: boolean) => void) => void;
}

const tauri = () => (window as any).__TAURI__;
const invoke = (cmd: string, args?: Record<string, unknown>) => {
  const fn = (window as any).__TAURI_INVOKE__;
  if (typeof fn !== 'function') return Promise.reject(new Error('Tauri bridge unavailable'));
  return fn(cmd, args || {});
};

export function saveAs(data: Blob | Uint8Array, fileName: string): Promise<void> {
  const filters = [{ name: 'Excel Workbook', extensions: ['xlsx'] }];
  return (async () => {
    const path = await tauri().dialog.save({ defaultPath: fileName, filters });
    if (!path) return; // user cancelled
    const bytes =
      data instanceof Blob ? new Uint8Array(await data.arrayBuffer()) : data;
    await tauri().fs.writeBinaryFile(path, Array.from(bytes));
  })();
}

export function installDesktopBridge(): void {
  const api: ElectronApi = {
    notify: (title, body) => void invoke('notify', { title, body }),
    updateStats: (stats) =>
      void invoke('update_tray_stats', {
        pending: Number(stats?.pending) || 0,
        completed: Number(stats?.completed) || 0,
        overdue: Number(stats?.overdue) || 0,
      }),
    windowControl: (action) => {
      if (action === 'minimize') void invoke('win_minimize');
      else if (action === 'maximize') void invoke('win_toggle_maximize');
      else if (action === 'close') void invoke('win_close');
      else if (action === 'quit') void invoke('win_quit');
    },
    bringToFront: () => void invoke('bring_to_front'),
    openExternal: (url) =>
      void invoke('open_external', { url }).catch((err: unknown) =>
        console.error('[LINK] Could not open external link:', err),
      ),
    onMaximizedStateChange: (cb) => {
      invoke('win_is_maximized').then(cb).catch(() => cb(false));
      const listen = tauri().event.listen;
      if (listen) {
        void listen('maximized-change', (event: { payload: boolean }) => cb(Boolean(event.payload)));
      }
    },
  };
  (window as any).electronAPI = api;
}