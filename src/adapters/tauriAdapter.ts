import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { PotionAPI, PotionConfig, VaultNode } from '../types';

export function createTauriAdapter(): PotionAPI {
  return {
    getConfig: () => invoke<PotionConfig>('potion_get_config'),
    updateConfig: (patch) => invoke<PotionConfig>('potion_update_config', { patch }),
    selectVault: (options) => invoke('potion_select_vault', { options }),
    useDefaultVault: () => invoke('potion_use_default_vault'),
    switchVault: (vaultPath) => invoke('potion_switch_vault', { vaultPath }),
    detectCloudFolders: () => invoke('potion_detect_cloud_folders'),
    connectCloudFolder: (opts) => invoke('potion_connect_cloud_folder', { opts }),
    checkUpdates: () => invoke('potion_check_updates'),
    downloadUpdate: (payload) =>
      invoke('potion_download_update', {
        downloadUrl: payload.downloadUrl,
        assetName: payload.assetName,
      }),
    installUpdate: (filePath) => invoke('potion_install_update', { filePath }),
    onUpdateProgress: (cb) => {
      let unlisten: (() => void) | null = null;
      let cancelled = false;
      listen<{ percent: number; receivedBytes: number; totalBytes: number }>(
        'potion:update-progress',
        (event) => cb(event.payload)
      ).then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      });
      return () => {
        cancelled = true;
        if (unlisten) unlisten();
      };
    },
    listTree: () => invoke<VaultNode[]>('potion_list_tree'),
    readNote: (filePath) => invoke('potion_read_note', { filePath }),
    writeNote: (filePath, content) => invoke('potion_write_note', { filePath, content }),
    createNote: (opts) =>
      invoke('potion_create_note', {
        folderPath: opts.folderPath ?? null,
        title: opts.title ?? null,
        initialContent: opts.initialContent ?? null,
      }),
    createFolder: (opts) =>
      invoke('potion_create_folder', {
        parentPath: opts.parentPath ?? null,
        name: opts.name ?? null,
      }),
    renameEntry: (targetPath, newName) =>
      invoke('potion_rename_entry', { targetPath, newName }),
    moveEntry: (sourcePath, targetFolderPath) =>
      invoke('potion_move_entry', { sourcePath, targetFolderPath }),
    deleteEntry: (targetPath) => invoke('potion_delete_entry', { targetPath }),
    archiveEntry: (targetPath) => invoke('potion_archive_entry', { targetPath }),
    listArchived: () => invoke('potion_list_archived'),
    restoreArchived: (archivedPath) => invoke('potion_restore_archived', { archivedPath }),
    listTrash: () => invoke('potion_list_trash'),
    restoreTrash: (trashPath) => invoke('potion_restore_trash', { trashPath }),
    deletePermanently: (targetPath) => invoke('potion_delete_permanently', { targetPath }),
    emptyTrash: () => invoke('potion_empty_trash'),
    searchVault: (query, caseSensitive) =>
      invoke('potion_search_vault', { query, caseSensitive }),
    revealInExplorer: (targetPath) => invoke('potion_reveal_in_explorer', { targetPath }),
    fetchMetadata: (url) => invoke('potion_fetch_metadata', { url }),
    fetchArticle: (url) => invoke('potion_fetch_article', { url }),
    searchMedia: (params) =>
      invoke('potion_search_media', {
        category: params.category,
        query: params.query,
        apiKeys: params.apiKeys ?? {},
      }),
    aiChat: (payload) => invoke('potion_ai_chat', { payload }),
    windowControl: (action) => invoke('potion_window_control', { action }),
    onWindowState: (callback) => {
      let unlisten: (() => void) | null = null;
      let cancelled = false;
      listen<{ maximized: boolean }>('potion:window-state', (event) => {
        callback(event.payload);
      }).then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      });
      return () => {
        cancelled = true;
        if (unlisten) unlisten();
      };
    },
  };
}
