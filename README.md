# Squidy

Launch Squidy.exe with WebView2 installed. Click **Set up connection** or go to **Settings → Connection**. Squidy needs a running Ollama service and a chat model. It never switches computers on its own.

- **This computer** uses Ollama at `http://127.0.0.1:11434`. Start Ollama, connect, then download a model under **Settings → Models**.
- **Another computer** uses a server on your trusted network. On that computer, configure Ollama to listen on its LAN interface (for example, set `OLLAMA_HOST` to `192.168.1.50:11434` using its actual LAN IP and restart Ollama). Allow connections only from trusted clients. Enter the server hostname, IP address or full HTTP(S) origin in Squidy. Bare hosts use port 11434. Keep the server awake. Avoid exposing Ollama to the internet.
- Click **Connect and save**. Select an installed model under **Models**. Enable **Squidy router** only if the separate Squidy service runs on the same host on port 8080. Existing profiles keep the original LAN setup. Changing servers resets Kraken to Confirm.

Sending a message shares that conversation and its text attachments with the active server. HTTP is unencrypted. Squidy saves chats, drafts and settings locally in `%LOCALAPPDATA%/io.mips.squidy/history.json` on Windows.

Enter sends. Shift+Enter inserts a newline. Stop interrupts a reply. Ctrl+N opens a new chat. Ctrl+B toggles the sidebar and Ctrl+K searches titles and message text. Right-click a chat to rename or delete it. Chats, drafts, text attachments and preferences survive restarts.

Click the microphone to record English speech and click stop to transcribe. Escape discards the recording. After 30 seconds recording stops automatically. Squidy sends WebM audio to Whisper on the active host on port 8756. Only the returned text goes into the draft. See training/docs/DEPLOY.md for the voice service.

## Models

**Settings → Models** shows Kraken, Squidy and Squidy v2 first. Kraken is a custom model that must already be installed as `kraken:latest` on the server. The Squidy router can supply both Squidy models directly. Otherwise, Download requests the corresponding public GGUF variant through Ollama on the selected computer. These downloads use [Squidy’s Llama 3.2 weights](https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF) and [Squidy v2’s Qwen3.5 weights](https://huggingface.co/unsloth/Qwen3.5-35B-A3B-GGUF). Allow enough disk space and memory on that computer. The app shows progress per layer, lets you cancel and refreshes the model list when the download finishes. **Add model** accepts another Ollama library name or tag.

## Kraken on Windows

Choose **Kraken** and describe a task in English or Afrikaans. For a request that should run on this PC, click **Task** or start with `/do `. This sends the request directly to the Windows task planner on the active server. For example, try `/do Wys die vyf grootste lêers in Downloads en gee hul groottes in MB` or `/do Show my PowerShell major version`.

**Confirm** is the default. Review each built-in action or Windows PowerShell 5.1 script before selecting **Allow once**. To run all steps automatically, click **Confirm** and select **Full access**. Squidy saves this choice locally for all Kraken chats and restores it when you reopen the app. Click **Full access** again or switch models to return to **Confirm**.

Scripts run with Squidy's Windows permissions and can change or delete files, start programs and transmit data. Only use a trusted LAN. Commands and output are saved locally with the chat and sent to the selected server. Avoid sensitive data. Expand a step in the chat to check its exit code and output.

Each step starts in a new PowerShell session in your home folder. Kraken uses the results to continue or report back. Each request allows up to six steps of 90 seconds each. Output is limited to 3,000 bytes per stream. Stop interrupts planning or the running PowerShell process. Changes already made and separate programs launched by a script may remain. Scripts do not have automatic undo.

Try built-in shortcuts like “open Glyph”, “close Glyph”, “open it again”, “create a file called notes.txt in Documents containing Hello” or “search in my browser for whales”.

For the built-in folder shortcuts, try “make a folder in Downloads called Kraken” followed by “delete that folder”. The chat remembers the last folder it created through a shortcut. “Latest folder” uses that record, so unrelated downloads are never selected by date. Use “undo the delete” or **Undo delete** to restore the last recycled folder before another folder action.

## Build

Install Node 24+, stable Rust and Tauri 2 platform prerequisites. Run npm ci then npm run tauri build. Use npm run tauri dev during development. Windows GNU builds also require MinGW-w64 tools on PATH. Keep WebView2Loader.dll beside the executable if the GNU build emits it.

## Release

Squidy checks [GitHub Releases](https://github.com/mipsofc/squidy/releases) on startup and every six hours. **Settings → Updates** also lets you check manually. On Windows x64 from 1.0.8 onward, choose **Download and install** to save your chats, download the update and verify its signature before running the installer. Squidy restarts after installation. Earlier versions and other platforms open the release page for manual installation.

Squidy reads the stable version tag from GitHub's `releases/latest` API. No separate `latest.json` is required. Bump the version in `src-tauri/tauri.conf.json` before pushing a new release to the default branch. The workflow builds Windows, macOS and Linux installers and publishes a matching tag such as `v1.0.7`. It can add missing installers to a release for the same commit.

The GitHub Actions secret `RELEASE_SIGNING_KEY` holds the private RSA key. To verify a downloaded installer and its detached signature from the repository root, run `openssl dgst -sha256 -verify docs/release-public.pem -signature INSTALLER.sig INSTALLER` with the actual filenames. This workflow does not provide OS publisher certificates or Apple notarization.
