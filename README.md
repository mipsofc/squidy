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

For local use on Windows, start Ollama and choose **Settings > Connection > This computer > Connect and save**. Under **Models**, download **Kraken Local** and select it. This runs the Kraken agent with Qwen3 4B from Ollama. Selecting plain `qwen3:4b` instead gives ordinary chat without computer tools. If you already imported the custom `kraken:latest` model into local Ollama, choose **Kraken** to use those weights. Local planning and chat use 127.0.0.1:11434 without the T470 or Squidy router. Web searches and other network actions still need internet access.

Choose **Kraken** on the T470 or either local agent and describe a task in ordinary language. The agent chooses whether to chat, ask a question or use tools. It can group independent calls, examine results and revise the next step after an error. Only the current request authorizes actions. Recent conversation and the recorded folder in this chat help resolve references. The optional /do prefix skips the chat option.

On the T470 with Squidy router enabled, the T470's Squidy model selects tools. With it disabled Kraken selects tools through Ollama on the same T470. Ordinary conversation streams from Kraken. Computer control is limited to the T470 and the explicitly selected local connection. Squidy never switches servers automatically. Model decisions can be wrong. Review the targets, commands and results.

Kraken can discover installed programs, inspect open windows and work with buttons and text fields exposed by Windows UI Automation. Try `Find the window showing my itinerary and list its available buttons`. The planner selects targets from the current task's results. Refreshing a list invalidates the old IDs. Apps that draw custom controls or run with higher privileges may expose few or no controls. Window titles and labels may contain private information and go to the selected planner as task results.

**Confirm** is the default. Review each built-in action or Windows PowerShell 5.1 script before selecting **Allow once**. To run all steps automatically, click **Confirm** and select **Full access**. Squidy saves this choice locally for all Kraken chats and restores it when you reopen the app. Click **Full access** again or switch models to return to **Confirm**.

Scripts run with Squidy's Windows permissions and can change or delete files, start programs and transmit data. Only use a trusted LAN. Commands and output are saved locally with the chat and sent to the selected server. Avoid sensitive data. Expand a step in the chat to check its exit code and output.

On either supported connection, ask in ordinary language. Kraken uses the OpenCode tool loop for computer tasks without a prefix. Try `Find all *.pdf files in Downloads using glob` or `Read Documents/notes.txt and replace "Monday" with "Tuesday"`. Kraken can list folders, read numbered lines, search filenames (glob) or text (grep), create a new file and edit one unique passage after reading the file. Edits check for changes since the read. These tools handle UTF-8 text up to 1 MiB. Searches skip links, dot names and node_modules. A file operation in progress may finish after Stop.

For optional modes, start a request with `/plan` or `/build`. Plan only offers read, glob and grep. Build adds write (new files), edit (read first) and Bash via Git for Windows in its standard Program Files location. Bash starts in your home folder and can run arbitrary commands as your user. Both modes require Allow once for every tool even with Full access enabled. Decline ends the request. Stop cannot undo changes or guarantee that child processes exit. Ordinary chat and `/do` retain their existing permissions.

Squidy adapts the [OpenCode agent loop](https://github.com/anomalyco/opencode/blob/8641512341897cfd446f8cbd649154e1af99f204/packages/ai/src/loop.ts) and [tool schemas](https://github.com/anomalyco/opencode/tree/8641512341897cfd446f8cbd649154e1af99f204/packages/core/src/tool/plugin) in Rust under the [MIT license](docs/OpenCode-LICENSE.txt). Each request allows up to 24 steps. Four consecutive failures stop the loop. Commands and results are saved locally and bounded excerpts are sent to the selected planner.

Each PowerShell step starts in a new PowerShell session in your home folder. Squidy supplies the Windows paths for Downloads, Desktop, Documents, Pictures, Music and Videos. Kraken uses results to continue or report back. PowerShell times out after 180 seconds per step. Output is limited to 3,000 bytes per stream. Stop interrupts planning or the running PowerShell process. Changes already made and separate programs launched by a script may remain. Scripts do not have automatic undo.

Try “open t3code”, “open remake.txt” or “open File Explorer in Documents”. Kraken checks registered apps, including named preview builds. For a bare filename it checks the top level of common Windows folders and your home folder. If there are multiple matches, give a full path. Opening a missing document by name does not create it.

The agent can choose a checked Python program writer or a package installer. Review any generated scripts and package names before allowing them. The Python writer checks syntax without running the generated program.

The folder tool records the folder in the current chat. The recycle tool supports top-level folders under Downloads, Desktop or Documents. Use **Undo delete** to restore a recorded deletion. Shell commands have no built-in undo.

## Build

Install Node 24+, stable Rust and Tauri 2 platform prerequisites. Run npm ci then npm run tauri build. Use npm run tauri dev during development. Windows GNU builds also require MinGW-w64 tools on PATH. Keep WebView2Loader.dll beside the executable if the GNU build emits it.

## Release

Squidy checks [GitHub Releases](https://github.com/mipsofc/squidy/releases) on startup and every six hours. **Settings → Updates** also lets you check manually. On Windows x64 from 1.0.8 onward, choose **Download and install** to save your chats, download the update and verify its signature before running the installer. Squidy restarts after installation. Earlier versions and other platforms open the release page for manual installation.

Squidy reads the stable version tag from GitHub's `releases/latest` API. No separate `latest.json` is required. Bump the version in `src-tauri/tauri.conf.json` before pushing a new release to the default branch. The workflow builds Windows, macOS and Linux installers and publishes a matching tag such as `v1.0.7`. It can add missing installers to a release for the same commit.

The GitHub Actions secret `RELEASE_SIGNING_KEY` holds the private RSA key. To verify a downloaded installer and its detached signature from the repository root, run `openssl dgst -sha256 -verify docs/release-public.pem -signature INSTALLER.sig INSTALLER` with the actual filenames. This workflow does not provide OS publisher certificates or Apple notarization.
