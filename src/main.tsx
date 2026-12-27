import React from 'react';
import ReactDOM from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import 'nextgen-block-editor/styles.css';
import './styles/theme.css';
import { App } from './App';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);

if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      invoke('potion_show_window').catch(() => {});
    });
  });
}
