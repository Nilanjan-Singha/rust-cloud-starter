# Rust Cloud Starter

Build and run Rust apps using **GitHub Codespaces** (coding) and **GitHub Actions** (Windows `.exe` builds)—with **0 MB of Rust or Visual Studio Build Tools** on your laptop.

## Quick Start

### 1. Push this project to GitHub
Create a new empty repository on [github.com/new](https://github.com/new), then run:

```powershell
cd d:\antigravity-projects\rust-cloud-starter
git remote add origin https://github.com/<YOUR_USERNAME>/<YOUR_REPO>.git
git branch -M main
git push -u origin main
```

### 2. Code in GitHub Codespaces (free 60 hrs/month)
1. Open your repo on GitHub.
2. Click **Code** → **Codespaces** → **Create codespace on main**.
3. Wait ~1 minute for the container to boot (Rust, `rust-analyzer`, `clippy`, and `cargo` come pre-installed).
4. In the Codespace terminal, run:
   ```bash
   cargo run
   cargo run -- YourName
   cargo test
   ```

### 3. Download your Windows `.exe` from GitHub Actions
Every time you push to `main` (or manually run the workflow):
1. Go to the **Actions** tab on GitHub.
2. Click the latest **Build Rust App** run.
3. Scroll down to **Artifacts** and download **`rust-cloud-starter-windows`**.
4. Unzip it and run `rust-cloud-starter.exe` on your Windows laptop!

## Adding Crates
Edit `Cargo.toml` or run `cargo add <crate-name>` inside your Codespace, then commit & push. GitHub Actions caches dependencies automatically so rebuilds stay fast.
