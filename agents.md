# Squidy
Tauri 2 hosts a single Svelte screen. Keep Ollama calls in Rust, fixed to the T470. Never embed credentials or fall back to local inference. Save chats, drafts, attachments, usage and preferences locally. Keep history.json backwards compatible. Share controls through Button.svelte and tokens through style.css. See design.md and docs/ICONS.md.

Run npm ci, npm run build, cargo fmt --manifest-path src-tauri/Cargo.toml --check and cargo test --manifest-path src-tauri/Cargo.toml. On the trusted LAN run the ignored remote_chat test too. Launch and check a real streamed reply, stop, copy, new chat, switching, search, sidebar and window controls.

