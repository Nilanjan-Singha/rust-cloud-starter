import type { PotionAPI } from '../types';
import { createTauriAdapter } from './tauriAdapter';
import { createWebAdapter } from './webAdapter';

let cachedAdapter: PotionAPI | null = null;

export function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    '__TAURI_INTERNALS__' in window
  );
}

export function isElectronRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    (typeof window.potion !== 'undefined' || isTauriRuntime())
  );
}

/**
 * Returns the active storage/window adapter:
 * - Tauri v2 desktop app (Rust backend) -> `tauriAdapter`
 * - Electron desktop app -> native IPC (`window.potion`)
 * - Browser webapp preview -> pluggable `webAdapter` (localStorage)
 */
export function getPotionAdapter(): PotionAPI {
  if (isTauriRuntime()) {
    if (!cachedAdapter) {
      cachedAdapter = createTauriAdapter();
    }
    return cachedAdapter;
  }
  if (typeof window !== 'undefined' && typeof window.potion !== 'undefined') {
    return window.potion!;
  }
  if (!cachedAdapter) {
    cachedAdapter = createWebAdapter();
  }
  return cachedAdapter;
}
