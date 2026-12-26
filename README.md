# Potion (Rust / Tauri v2)

Your **Potion** liquid-glass local notes app, powered by a lightweight **Tauri v2 + Rust** backend instead of Electron + Node.js.

## Zero Local Build Tools Needed
GitHub Actions compiles the Windows `.exe` and NSIS installer automatically in the cloud whenever you push to `main`.

### Download Your Build
1. Open the [Actions tab](https://github.com/Nilanjan-Singha/rust-cloud-starter/actions).
2. Click the latest **Build Potion (Tauri v2 + Rust)** run.
3. Under **Artifacts**, download **`Potion-Rust-Windows`** (`potion-rust.exe` and the NSIS setup installer).

### What's Ported to Rust (`src-tauri/src/`)
- **`lib.rs`**: Vault config & auto-fallback, folder/note CRUD, trash & archive buckets (`manifest.json`), full-text search (strips `<!-- potion-blocks: ... -->`), cloud folder detection (OneDrive / Google Drive), reveal in Explorer, GitHub update checker/downloader/installer, and frameless window controls.
- **`services.rs`**: Link metadata & article extraction, media search (AniList, OpenLibrary, Google Books, Steam, TMDB), and multi-provider AI chat with tool calling (OpenAI, Claude, Gemini, OpenRouter, Custom/Ollama).
- **`src/adapters/tauriAdapter.ts`**: Drop-in `PotionAPI` adapter for Tauri v2 (`invoke` + `listen`).

> Your original Electron project at `d:\antigravity-projects\potion` was left untouched.
