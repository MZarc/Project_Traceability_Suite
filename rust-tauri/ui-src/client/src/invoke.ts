/** Thin wrapper over the Tauri invoke bridge (see desktop.ts for the install step). */

export function invoke<T = unknown>(command: string, args?: Record<string, unknown>): Promise<T> {
  const fn = (window as any).__TAURI_INVOKE__;
  if (typeof fn !== 'function') {
    return Promise.reject(new Error('Tauri bridge unavailable'));
  }
  return fn(command, args || {}) as Promise<T>;
}