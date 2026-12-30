# NineTerm

English | [한국어](README_ko.md)

**A Windows SSH and Telnet app where you and the AI share one terminal session.** The AI runs commands in the terminal you are looking at, not over a separate connection, and you can approve them or step in at any time.

![The AI explains the result of a command run in the shared terminal](docs/images/en/ai-result.png)

## Highlights

1. **Runs only after approval**: Not a single character of a command the AI proposes reaches the server before you approve it, and exactly the approved text is sent.
2. **Step in instantly**: Press a key in the terminal while the AI is working to take back control. Use [Interrupt (Ctrl+C)] to stop a command that is already running. Answers you type while a command is waiting for input do not stop the task.
3. **Nothing hidden**: [Activity] shows commands, screen reads, file transfer steps and analysis. Commands and transfers are also kept in the audit log.
4. **No guessing at results**: In bash and zsh the app detects when a command ends and its exit code. If it cannot tell, it does not treat the command as successful.

## Main features

| Area | Details |
|---|---|
| **Terminal** | SSH, Telnet and serial, tabs and split view, find, word highlighting, session logs, reconnect, and fonts, colors and labels per connection (e.g. Production) |
| **Connections** | Folders and search, quick connect, jump hosts, SSH agent, extra authentication (OTP), SSH tunnels, import from OpenSSH, PuTTY and MobaXterm |
| **Repeated work** | Saved commands, and typing into side-by-side terminals at once (you only, never the AI) |
| **AI** | Choose Claude, OpenAI, Gemini, LG EXAONE, Upstage Solar, or Ollama and Magnitude (local models), paste images, chat history |
| **Approval** | By default you approve everything. With auto-approve (Auto) on, commands without warnings and certain read-only sudo commands run right away; commands with warnings, such as `rm` and `sudo` changes, and file transfers by the AI still ask |
| **Interactive commands** | The AI proposes the next input for prompts such as `[Y/n]` and for `nc` and `telnet` connections |
| **SFTP** | Transfer, delete and change permissions with your PC and the server side by side, transfer whole folders, drag and drop from Explorer |
| **File compare** | Compare files and folders on your PC and the server, and save only the lines you pick to the server |
| **Log analysis** | Search, counts over time, SQL queries. Click `file:line` in a result to open the original |
| **Custom guidance** | Instructions per server and reusable procedures (skills) |

In log analysis, **the app does the computing and the AI interprets**, so whole files are not sent to the AI. On the development PC, searching a 1 GB log took about 10 seconds and counting it over time took about 140 seconds.

## Security

- Passwords and API keys are stored only in Windows Credential Manager, and your raw keystrokes are not recorded.
- The connection is blocked if the server's host key has changed.
- Text that looks like passwords, keys or tokens is masked before it is sent to the AI, and the AI is blocked from handling `.env` and private key files.
- When an upload by the AI overwrites a file, the existing file is backed up first, and the upload stops if the server file changed after it was downloaded.
- For each connection you can turn the AI off or send it only aggregated results.

## Limitations

- With an external AI, screen contents are sent to the provider. Masking of secrets is not perfect, and **the contents of images cannot be masked.** Do not paste screenshots that show passwords or keys.
- Warnings about risky commands are not perfect either. Use manual approval on important servers. With auto-approve on, most lines the AI sends over `nc`, `telnet` and similar connections do not ask either, and mail is sent right away.
- Telnet is not encrypted and does not support file transfer.
- The AI works on one server at a time. RDP/VNC, X11 forwarding, local shells and cloud sync are not supported.
- A session log can keep secrets shown on the screen in a file (off by default).
- The app is not code-signed, so Windows SmartScreen may show a warning the first time you run it.

## Requirements

- To run: Windows 10/11 (64-bit), Microsoft Edge WebView2 Runtime (included in Windows 11)
- To build: Rust 1.98 or later (MSVC), Visual Studio C++ build tools

## Getting started

### Windows: download the executable

On Windows you can download the executable and use it right away, with no build needed.

1. Download `NineTerm.exe` from [GitHub Releases](../../releases/latest).
2. Run the downloaded `NineTerm.exe`. There is nothing to install.

If a SmartScreen warning appears, check that the file came from this repository's Releases, then click [More info] → [Run anyway].

### macOS and Linux: build from source

Executables are provided for Windows only. On macOS and Linux, you need to build from source yourself. However, the current code uses Windows-only features such as Credential Manager and WebView2, so it **does not build as is**; you will have to adapt those parts to your operating system.

### Development run

Use this to check changes as you work on the code. It builds and runs in one step.

The first build takes a long time because SQLite, the cryptography libraries and others are compiled from source. After that, only what changed is rebuilt. Development and release builds are separate, so each one is slow the first time.

```powershell
cargo run -p nineterm
```

To use the developer tools, run in debug mode (press `Ctrl+Shift+I` in the window instead of right-clicking).

```powershell
$env:NINETERM_DEBUG = "1"; cargo run -p nineterm
```

### Build and run

This creates an optimized executable for everyday use or for sharing with other PCs.

```powershell
cargo build --release -p nineterm        # creates target\release\NineTerm.exe
.\target\release\NineTerm.exe           # run it
```

Once it is built, you only need to run `NineTerm.exe`; Rust is not required. To distribute it to other PCs, see [Distribution](docs/development.md#배포) (in Korean).

> The downloaded file, the development run and your own build all use the same user data (`%APPDATA%\nineTerm`). Do not run them at the same time.

## Documentation

- [User guide](docs/user-guide.md): how to use each feature, keyboard shortcuts, stored files, troubleshooting
- [Development guide](docs/development.md) (in Korean): automated tests, checks against a real server, distribution
- [Manual checklist](docs/manual-checklist.md) (in Korean): things to check by hand in the app window

## Libraries used

tauri, russh, anthropic (official Claude SDK), reqwest (OpenAI, Gemini, EXAONE, Upstage, Ollama, Magnitude), rusqlite, rfd, tokio, xterm.js, @xterm/addon-fit, CodeMirror 6 and others. Exact versions are in [Cargo.lock](Cargo.lock) and [web/vendor/VERSIONS.txt](web/vendor/VERSIONS.txt).

The list of licenses and their full texts are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt) (generated with `cargo run -p xtask`).

## License

NineTerm is released under the [MIT License](LICENSE). The libraries it uses are covered by their own licenses.
