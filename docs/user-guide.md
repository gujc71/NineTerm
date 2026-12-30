# NineTerm User Guide

English | [한국어](user-guide_ko.md)

NineTerm is an SSH, Telnet and serial app for Windows in which you and the AI share one terminal. For an introduction and how to install and run it, see the [README](../README.md).

> The screenshots were taken with a test server and sample data. The AI's answers are also examples; actual answers vary by model.

## Contents

1. [Quick start](#1-quick-start)
2. [Screen layout](#2-screen-layout)
3. [Managing connections](#3-managing-connections)
4. [Tabs and terminal](#4-tabs-and-terminal)
5. [Terminal tools](#5-terminal-tools)
6. [Working with the AI](#6-working-with-the-ai)
7. [Giving the AI rules and procedures](#7-giving-the-ai-rules-and-procedures)
8. [File transfer (SFTP)](#8-file-transfer-sftp)
9. [Viewing, editing and comparing files](#9-viewing-editing-and-comparing-files)
10. [Analyzing files and logs](#10-analyzing-files-and-logs)
11. [Reviewing records](#11-reviewing-records)
12. [Settings](#12-settings)
13. [Command tracking](#13-command-tracking)
14. [Security and storage locations](#14-security-and-storage-locations)
15. [Keyboard shortcuts](#15-keyboard-shortcuts)
16. [Troubleshooting](#16-troubleshooting)

## 1. Quick start

1. In the connection list on the left, click **+ Add**, enter the host, user and authentication method, then click **Save and connect**.
2. If this is your first connection to the server, check the fingerprint and click **Trust and connect**.
3. Click the **AI** icon on the right to open the AI panel. Click the gear at the top (**AI settings**) and save a provider, model and API key.
4. Type what you want done in the request box and press Enter. Example: `Find out why disk usage is high`
5. Check the command the AI proposes and click **1 Yes, run**. Nothing is sent to the server before you approve.

You can also use NineTerm without the AI, as an ordinary terminal and SFTP program.

## 2. Screen layout

![Start screen: connection list on the left, introduction in the middle, icon bars on both edges](images/en/welcome.png)

| Location | Contents |
|---|---|
| Left bar | Opens and closes the connection list (**Host**). The gear at the bottom opens the app **Settings**. |
| Top center | Connection tabs and the view buttons (**Terminal · SFTP · Analysis**). Analysis appears only when there are results. |
| Right bar | Opens and closes the **AI** panel. A dot (●) appears if the AI responds or proposes something while the panel is closed. |
| Status bar at the bottom | Who is in control, connection status, command tracking, **Tools**, **Activity**, **Disconnect** |

- The connection list collapses automatically when you connect (you can turn this off in Settings).
- The AI panel floats over the other views. Drag its left edge to change the width, or double-click the edge to restore the default width.
- You can also drag the borders of the connection list, the SFTP panes and the transfer list to resize them.

## 3. Managing connections

### Creating a connection

<img src="images/en/new-connection.png" width="520" alt="New connection dialog: type, name, folder, host, user, authentication, jump host, advanced settings">

| Item | Description |
|---|---|
| Type | SSH, Telnet, Serial |
| Name · Folder | If you leave the name empty, it becomes `user@host`. Connections with a folder are grouped in the list. |
| Password | Unless you turn on **Save password**, you are asked each time you connect. |
| Key file | Click **Browse** to choose a private key (e.g. `id_ed25519`). The app stores only the path. |
| SSH agent | Uses keys loaded in the Windows OpenSSH Authentication Agent or Pageant. The app does not read the keys; it only requests signatures. |
| Jump host | Choose a server to go through from your saved connections. |

**Advanced settings** has the following:

- **Text encoding:** The default is UTF-8. For older Korean servers, choose EUC-KR (CP949). Japanese, Chinese and European encodings are also available.
- **AI:** Whether to use the AI on this connection, the guide file, and **Send only aggregated results to the AI** ([section 10](#sending-only-aggregated-results-to-the-ai))
- **Display:** A font, color scheme and label just for this connection. A red `Production` label on a production server appears in the connection list, tabs, status bar and approval box, which helps prevent mix-ups.
- **Command tracking:** On by default. Turn it off for things that are not shells, such as network devices ([section 13](#13-command-tracking)).

### Connecting

Double-click a connection in the list or press Enter to connect in a new tab. You can open the same server in several tabs.

The first time you connect to a server, its fingerprint is shown. Click **Trust and connect** only if it matches the fingerprint you received from the server administrator.

<img src="images/en/host-key.png" width="520" alt="Dialog for checking the SHA256 fingerprint of a server on first connection">

**If the server's key differs from the saved key**, the connection is blocked and a warning is shown. Delete the saved key and connect again only after confirming that the change is legitimate, such as a server reinstall. You will then be asked to check the new fingerprint.

When you are asked for a password, turning on **Save after successful authentication** saves it only if authentication succeeds. If the server requires an extra answer such as a one-time code (OTP), a dialog asks for it, and the answer is not saved.

### Organizing the list

- **Find:** Type a name, address, folder or label in the box above the list.
- **Quick connect:** Type something like `user@host:22`, `ssh -p 2222 user@host` or `telnet host 23` in the same box and press Enter to connect without saving. You can keep it later with **Save to connections…** in the tab menu.
- **Right-click menu:** Connect, edit (F2), duplicate, move to a folder, edit the guide, delete (Del). Duplicating does not copy the saved password. Deleting also removes the saved password.
- **Folders:** Click to collapse or expand. Right-click to rename a folder or create a connection in it.
- **Import and export:** In the **⋯** menu above the list. Import only the connections you choose from OpenSSH config, PuTTY, MobaXterm (`.mxtsessions`) or NineTerm files. Passwords and key contents are never imported or exported.

### Notes on connection types

- **Jump hosts:** You can go through up to 5 hops. The host key is checked and authentication is done for every server along the way, and password prompts show which server they are for.
- **Telnet:** **Not encrypted.** Passwords you type and screen contents are visible on the network as is. You log in directly in the terminal, and the app does not save Telnet passwords.
- **Serial:** Set the port (e.g. `COM3`), speed, data bits, parity, stop bits and flow control.
- File transfer and SSH tunnels are not available over Telnet and serial. On devices that are not shells, the end of a command is estimated and the exit code is unknown.

## 4. Tabs and terminal

![Terminal view: a tab with a Production label, and the exit code in the status bar](images/en/terminal.png)

### Tabs

- **Reorder:** Drag a tab.
- **Right-click menu:** Reconnect, open a new tab with the same connection, rename, show side by side, and close all other tabs, tabs to the right or disconnected tabs
- **Rename** applies only to the tab. The approval box always shows the original connection name.
- **×**, the middle mouse button and **Disconnect** all disconnect and close the tab.

### Reconnecting a disconnected tab

The name of a disconnected tab is struck through. Press Enter or `Ctrl+Shift+R`, or click **Reconnect**, to connect again in the same tab. Enter is ignored for about 1 second right after the disconnection.

The previous screen stays, but on the server it is a **new shell**. Commands that were running and AI tasks do not continue, but the AI approval mode is kept (unsaved connections return to Manual).

### Copy, paste and text size

- **Copy:** Drag to select, then press `Ctrl+C` or `Ctrl+Shift+C`. If nothing is selected, `Ctrl+C` goes to the server.
- **Paste:** `Ctrl+V` or `Ctrl+Shift+V`. If the shell might run multiple lines right away, you are asked first.
- **Text size:** `Ctrl+wheel`, `Ctrl+=`, `Ctrl+-`, `Ctrl+0` (default size)
- **Right-click menu:** Copy, paste, select all, text size, clear scrollback (this window only), terminal tools. Over an `http(s)` address, **Copy address** appears; the app does not open addresses.

## 5. Terminal tools

Open these from **Tools** in the status bar or the terminal's right-click menu. They are all for you only; the AI cannot use them.

![Two terminals side by side with broadcast input on, and the Tools menu](images/en/split-sync.png)

| Tool | How to use it |
|---|---|
| **Find** `Ctrl+Shift+F` | Searches the screen and scrollback. Enter goes down, Shift+Enter goes up, Esc closes. |
| **Saved commands** `Ctrl+Shift+S` | Save commands and pick one to insert. Commands with **Also send Enter after inserting** turned on run right away. |
| **Show side by side** `Ctrl+Shift+E` | Puts up to 4 tabs on one screen. Use `Ctrl+Shift+P` to move between panes. Two panes can also be placed one above the other. |
| **Broadcast** | Sends the same text to every pane shown side by side. You confirm the target servers before turning it on, and a red **Broadcast** mark is shown while it is on. It turns off if the pane layout changes. |
| **Session log** | Saves what appears in the terminal to a file. You turn it on per tab, and it ends when the tab is closed or disconnected. |
| **SSH tunnels** | Forwards ports while you are connected. |

> - Saved commands are stored as is in the app data, so **do not write passwords in them.**
> - A session log does not include answers to password prompts, the screen while **Hide from AI** is on, or full-screen programs such as `vim`. However, **other secrets shown on the screen may be kept.**

### SSH tunnels

<img src="images/en/tunnels.png" width="620" alt="SSH tunnels dialog: local port 13306 connected to port 3306 on the server">

| Type | What it does | Example |
|---|---|---|
| Local | A `127.0.0.1` port on your PC → an address the server can reach | Connect a tool on your PC to a DB that only the server can see |
| Remote | A `localhost` port on the server → an address your PC can reach | Call a development server on your PC from the server |
| Dynamic | Opens a SOCKS5 proxy on your PC | Browse through the server |

Turn on **Save to this connection** to open the tunnel every time you connect. Other PCs cannot use a tunnel, but other programs on the same PC (for remote tunnels, on the same server) can.

## 6. Working with the AI

The AI does not use a separate connection. Commands you approve are typed and run in the terminal you are looking at.

### AI settings

<img src="images/en/ai-settings.png" width="680" alt="AI settings dialog: provider, model, server address, limits, files and analysis">

Click the gear at the top of the AI panel.

- **AI provider:** Anthropic Claude, OpenAI, Google Gemini, LG EXAONE, Upstage Solar, Ollama and Magnitude (local models on your PC or a company server)
- **Model:** Choose from the ▾ list or type a name. For Ollama, download the model first with `ollama pull <model>`.
- **API key:** Enter it only in this dialog. It is stored in Windows Credential Manager, and keys in environment variables are not read. Ollama does not need a key, and Magnitude needs one only to connect to a server on another PC.
- **Server address:** The default for Ollama is `http://localhost:11434/v1`. Change this for OpenAI-compatible servers too.
- **LG EXAONE:** Uses the model `k-exaone` with an API key issued on the EXAONE platform. You can choose the reasoning effort (low, high, max); higher is slower. It cannot read images. As of December 2026, LG's terms allow non-commercial use only and keys expire after 30 days. Check your training consent on the platform before use.
- **Upstage Solar:** Uses `solar-pro-4` (default) or `solar-mini-4-5` with an API key issued in the Upstage console. You can choose the reasoning effort (off, low, medium, high); higher is slower. It cannot read images. Do not use models whose names end in `-contributor`: Upstage stores what you send for one year and uses it for training.
- **Magnitude:** An inference server that runs models on your PC. Start the Magnitude app, download a model, and enter its exact model ID (for example `gemma-4-e4b-it-qat:gguf:q4`; display names are not accepted). To see the IDs, open `http://127.0.0.1:10100/inference/v1/models` in a web browser. The default server address is `http://127.0.0.1:10100/inference/v1`. To use Magnitude on another PC, turn on Network access there, then enter its server address and API key. The first request can take longer because the model has to load; if it times out, increase the request timeout. Whether images can be read depends on the model.
- **Limits:** Maximum commands per task (default 20), output length sent to the AI, request timeout, conversation length, download size (default 100 MB), analysis time (default 600 seconds)

The first time you use a provider, you are told that **screen contents, command results and your requests are sent to the AI provider**. The AI starts only after you agree.

### Requesting and approving

Type what you want done in the request box and press Enter (Shift+Enter for a new line). The task does not start if there is unfinished text at the prompt or a program such as `vim` is running.

![The AI has proposed a command and is waiting for approval](images/en/ai-approval.png)

The approval box shows the connection name, the full command, the reason and the risk level claimed by the AI.

| Choice | How | Result |
|---|---|---|
| **Yes, run** | Press Enter in the terminal, or click it in the approval box | Runs the command exactly as shown. |
| **Yes, and from now on don't ask for commands without warnings on this connection** | Click it in the approval box | Runs the command and turns on [auto-approve](#auto-approve-auto). |
| **No, tell the AI what to do differently** | Press Esc, or click it in the approval box and type a reason | Sends nothing and returns control to you. |

- To prevent accidents, a proposal cannot be approved for about 0.5 seconds after it appears. Line breaks in pasted text do not count as approval either.
- Number keys and ↑↓ work after you click the approval box once.

When a command finishes, the AI reads the result and either proposes the next command or sums up its answer.

![The AI has summed up the cause after running two commands](images/en/ai-result.png)

The app adds its own **App warning** to commands that may be dangerous, such as `rm` and `sudo`. This check is not perfect, so check the command yourself.

<img src="images/en/ai-warning.png" width="380" alt="Approval box with an app warning on an rm command">

### Answering the AI's questions

When the AI needs something only you know, it shows a question box and waits. Once you answer, it continues its task.

<img src="images/en/ai-question.png" width="400" alt="The AI asking for a backup method with numbered choices">

- Pick a choice by clicking it, or with the number keys or ↑↓ and Enter. If none fits, choose **Type my own answer**.
- Your answer goes only to the AI, not to the server. **Do not enter passwords or keys.**
- If you do not want to answer, click **Stop without answering** or press Esc.

### Stepping in and stopping

| What you want | How |
|---|---|
| Take back control | Press any key in the terminal. That key also goes to the server. |
| Stop only the AI, sending nothing to the server | The stop button in the AI panel, or Esc outside the terminal |
| Also stop the running command | **Interrupt (Ctrl+C)** in the status bar |

- Stepping in prevents the AI's **next action**. A command that is already running continues.
- An approved file transfer also continues. Stop it with **Stop transfer** in the SFTP view. The AI does not resume by itself when the transfer finishes.

The left end of the status bar always shows who is in control: `Control: you`, `AI thinking`, `awaiting approval`, `awaiting answer`, `AI running a command`, `AI transferring files`.

### When a command waits for input

If a running command waits for an answer, as with `[Y/n]`, `(R)etry/(C)ancel:` or `password:`, **Waiting for input** is shown.

- **Answer yourself:** Type in the terminal. This does not cancel the AI task. You type passwords yourself, and they are not sent to the AI.
- **Let the AI propose an answer:** The input to be sent is shown in the approval box. If the program stops waiting before you approve, the proposal is withdrawn.
- **Take back control:** Press Esc or `Ctrl+C`, or click the stop button in the AI panel.

For commands that exchange one line at a time, such as `nc`, `telnet`, `ftp` and `openssl s_client`, the AI proposes the next lines one by one. While the connection is open, the task does not end even if the AI only gives instructions and stops talking. To end it, click the stop button in the AI panel.

For a line that contains a password, you choose how to send it in the approval box: enter the password and send, send exactly what the AI wrote (only if the AI wrote the value too), or type it in the terminal yourself. A password entered in the approval box is not saved or sent to the AI.

> Waiting for input is estimated from what the screen looks like, so it can be missed. If you press a key when **Waiting for input** is not shown, the AI task stops.

### Auto-approve (Auto)

Choose **Manual** or **Auto-approve** next to the send button. The default is Manual.

| Command | Manual | Auto-approve |
|---|---|---|
| Commands without warnings (`ls`, `df -h`, `mkdir`, etc.) | Asks | Runs right away |
| Certain read-only `sudo` commands (`sudo docker ps`, `sudo ss`, `sudo systemctl status`, `sudo journalctl`, etc.) | Asks | Runs right away |
| Lines sent while connected with `nc`, `telnet`, etc. (**including sending mail**) | Asks | Sends right away |
| Commands with warnings (`rm`, other `sudo` commands, restarting services, overwriting files, etc.) | Asks | Asks |
| Commands the AI marks as high risk, lines with a password, deleting mail or files | Asks | Asks |
| Answers to questions such as `(y/N)` | Asks | Asks |
| File transfers by the AI | Asks | Asks |

- A risk notice appears when you turn it on. If you chose **Don't show again**, you can bring it back in AI settings.
- Your choice is remembered for each connection and stays in new chats, after reconnecting and after restarting the app. **AI auto-approve** is shown in the status bar while it is on.
- Changing the connection's address, port, username, protocol or jump host returns it to Manual. Unsaved connections are not remembered.
- An AI deceived by server output could run a command that has no warning. **Use Manual on important servers.**

### Hiding the screen from the AI

When you handle secrets, turn on **Hide from AI**. The AI then cannot read the screen, and output during that time is passed on only as `[masked]`. Reading also stops automatically at prompts such as `password:`, but turn it on yourself to be sure.

The app masks text that looks like passwords, keys or tokens before sending it to the AI, but this is **not perfect.** If you edit a connection and turn off **Use AI on this connection**, the AI cannot be used on that server.

### Pasting images

Paste an image, such as a screenshot of an error, into the request box with `Ctrl+V` to send it with your request.

- Up to 5 images per request, in PNG, JPEG, GIF or WebP format. Large images are scaled down before sending.
- Click a preview to enlarge it. Remove it with `✕` or Del.
- **Secrets in images are not masked.** Do not attach screenshots that show passwords or keys.
- Only a small preview is kept in the chat history. The original is not sent again when you continue an earlier chat.

### Chat history

<img src="images/en/chat-history.png" width="360" alt="Chat history list and title search">

- **+** (New chat): Keeps the current conversation in the history and starts a new one.
- **Clock icon** (Chat history): Shows the 20 most recent chats on this connection. Title search covers all saved chats.
- Choose a chat to continue it. Earlier commands and transfers are not run again.
- Press Del to delete chats one at a time. Deleting a chat does not delete the audit log.
- The latest 100 chats are kept per connection. Change the number in **Settings > General**.

When a conversation gets long, the oldest command output is shortened first and you are told about it. The task goal, your answers and rejected commands are kept.

## 7. Giving the AI rules and procedures

| | Guide | Skills |
|---|---|---|
| Purpose | What the server is for, cautions, forbidden operations | Procedures for repeated tasks |
| Applies to | One connection | All connections |
| Number | One per connection | Up to 100 |
| When used | Always | When the AI decides it is needed, or when you call it with `/name` |

Edit both in the tabs of **AI settings**. They only help the AI's judgment and **cannot change the approval process**. Their contents are sent to the AI provider, so do not write passwords in them.

### Guide

Open a connection tab, then write the guide in Markdown under **AI settings > Guide**. You can also open it from the right-click menu of the connection list, or link a different file by editing the connection.

If there is a guide, the app checks each of the AI's proposals against it, and has the AI fix any that conflict before they reach the approval box. This adds one AI request per proposal, and it can miss things.

### Skills

<img src="images/en/skills.png" width="680" alt="Skills tab: skill list on the left; name, description and body on the right">

1. Click **New skill**, or load a Markdown file with **Import from file**. Imported content is registered only after you click **Save**.
2. Enter a name of up to 40 characters using letters, digits and `-`.
3. In the description, write when to use the skill. The AI chooses skills by this description.
4. Write the procedure in the body and click **Save**.

Type `/` in the request box to list the enabled skills. Example: `/disk-usage find the cause`. Commands written in a skill are also approved one by one. Clear a skill's checkbox in the list to stop using it.

## 8. File transfer (SFTP)

On an SSH connection, click **SFTP** at the top right. Your PC is on the left, the server is on the right, and the transfer list is at the bottom.

![SFTP view: folders on My PC and the server, and the list of successful transfers](images/en/sftp.png)

### Uploading and downloading yourself

- **Transfer:** Double-click a file, drag it to the other side, or select it and click **→** (upload) or **←** (download). Drop it on a folder row to send it to that folder.
- You can also upload by dragging from **Windows Explorer** to the server pane.
- **Select several:** Ctrl or Shift+click, Shift+arrow keys, `Ctrl+A`
- **Send whole folders:** The files inside are sent one by one (up to 10,000; links are skipped).

Transfers you make yourself do not ask for approval and run one at a time. You are asked **only when a file with the same name exists**.

<img src="images/en/overwrite.png" width="520" alt="Dialog for choosing Overwrite or Skip when a file with the same name exists">

> When you overwrite a file yourself, **no backup file is made.** The file is sent in full under a temporary name and then swapped in, so the existing file stays intact even if the transfer is interrupted.

- Transfers continue while you type in the terminal or the AI is working. Click **Stop transfer** to stop, and **Resume queue** to continue.
- Send failed or canceled items again with **Retry**.
- If the server file changed after you downloaded it, or the target file changes during the transfer, the transfer stops without overwriting.
- Files that look secret, such as `.env` or private keys, are transferred, but a warning is left in Activity.

### Moving between folders

- Double-click a folder or press Enter to open it. Use **↑** or Backspace to go to the parent folder.
- Click a folder name in the path to go to that folder, or click `›` to list the folders inside it.
- Click an empty area of the path or press `Ctrl+L` to type a path.
- **▾** next to the path has the 10 most recently opened folders. The server pane keeps a separate list for each connection; for unsaved connections the list is gone when you close the tab.
- **Terminal folder** goes to the terminal's current folder (bash and zsh with command tracking on). You can have it follow automatically in Settings.
- Click a column heading to sort, and drag a column border to change its width.

### Right-click menu

![Right-click menu for a server file](images/en/file-menu.png)

| Menu | Description |
|---|---|
| Download / Upload | Transfers right away. |
| Add to queue | Collects items and sends them when you click **Start queue**. |
| View content · Edit content · Compare | See [section 9](#9-viewing-editing-and-comparing-files) |
| New folder · New file | Existing names are not overwritten. |
| Delete (Del) | On My PC, items go to the Recycle Bin. **On the server, this cannot be undone.** The number and size of items are shown for confirmation before deleting. |
| Rename (F2) | Available when only one item is selected. |
| Copy URL to clipboard | On My PC, copies the path. Passwords are not included in the URL. |
| Permissions | Server only. Applies only to the selected items, not to files inside folders. |

The AI cannot use the features in this menu.

### Leaving transfers to the AI

If you make a request such as "Increase the nginx timeout to 60 seconds", the AI proposes downloading the file, editing it and uploading it. **Transfers by the AI always ask, even with auto-approve on.**

<img src="images/en/upload-approval.png" width="380" alt="Approval box showing the target path and changes of an upload proposed by the AI">

- In the approval box, check the source and target paths, size, whether a file is overwritten, and the changes (diff), then click **Yes, transfer**. Enter in the terminal does not approve a transfer.
- When the AI overwrites a file, the existing file is first backed up as `filename.nineterm-bak-date-time`. If the backup fails, the upload stops.
- If permissions are insufficient, the file is uploaded to a temporary location, and a `sudo` command is proposed separately for your approval.
- The AI can upload only files attached to, downloaded in or created in this chat. It cannot handle secret files.

## 9. Viewing, editing and comparing files

### Viewing content

Right-click a file and choose **View content**. The beginning of a text file (up to 512 KB and 5,000 lines) is shown read-only. Config files and code are shown with syntax colors, and you can search with `Ctrl+F`.

For server files, choose one of two ways:

- **Download and view:** Opens in a window inside the app.
- **View on server (less):** Inserts `less 'path'` in the terminal. Press Enter to open it and `q` to close it.

### Editing content

![nginx.conf from the server open in the app's editor](images/en/editor.png)

Choose **Edit content** to edit inside the app and save with `Ctrl+S`. For server files, choose between **Download and edit** (shown above) and **Edit on server (vi)**, which inserts `vi 'path'` in the terminal.

- You can open text files of up to 1 MB. Links cannot be opened.
- The original encoding, line endings and permissions are kept. **No backup file is made.**
- A file that was changed elsewhere after you opened it is not overwritten. Copy your changes somewhere, then click **Read again**.
- If saving fails, your changes stay in the window. If the connection was lost, click **Reconnect** in the window and then save.

### Comparing your PC and the server

Select the files or folders to compare on both My PC and the server, then click **Compare**. A new window opens.

![Compare window: file list on the left, My PC in the middle, differing lines on the server on the right](images/en/compare.png)

1. Choose a file in the list on the left. By default, only files that differ are shown.
2. Use the arrows at the top to move between differing lines or blocks.
3. Click **→** on a line you want to apply to the server. **⇒** marks a run of differing lines, or the lines you selected by dragging, all at once.
4. Click **Save to server**. The server is not changed until you do.

- My PC on the left is the reference, and **only the server file** is changed. Clicking **→** on a line that exists only on the server deletes that line.
- If the server file changed after the comparison, it is not saved. No backup file is made.
- For files that exist on only one side, hover over them in the list to upload, download or delete them.
- Line comparison and saving work only for text files (UTF-8, EUC-KR) of up to 1 MB.

**Compare options**

- **Differences to ignore:** Whitespace, case, blank lines, and text matching a regular expression (e.g. `#.*$` for comments). Ignored differences are shown with `≈`, and saving leaves the server's content as it is.
- **Folder comparison:** Set names to exclude (e.g. `.git, node_modules, *.log`) and **Quick compare**. Quick compare looks only at size and modified time, so it may treat files with different content as the same.
- **View:** Group by folder, word wrap, colors, visible whitespace, number of lines shown around differences

If lines are paired wrongly, right-click a line on one side and choose **Choose as the line to align**, then right-click a line on the other side and choose **Align with …**. `⇅` marks lines that only moved.

## 10. Analyzing files and logs

The app does the computing on your PC, and the AI interprets the results. Whole files are not sent to the AI.

### Starting an analysis

1. Select files or folders in the SFTP view (up to 20).
2. Click **Analysis**, which appears above the pane you selected in. The file names are attached in the AI panel and a request is filled in.
3. Check the request, then press Enter or click the send button. Nothing starts until you do.

![app.log on the server attached to an AI request](images/en/analyze-attach.png)

- Server files are downloaded to a temporary folder without a separate approval and then analyzed. Pressing a key in the terminal during the download stops both the download and the analysis.
- If you select folders, up to 200 files in total are attached, including subfolders. Links and secret files are skipped, and you are told about them.
- Files on your PC are only read, not copied. If the AI edits one, it makes a copy, so the original does not change.

If you send a request with files selected in the SFTP view, without clicking **Analysis**, the AI also works on those files. In this case only the paths of server files are passed on, so the AI needs your approval as usual to read them.

For a file on your PC, you can also write its full path in the request or in your answer to an AI question, without selecting it. Example: `Deploy "D:\build\app.war" to Tomcat`. You are asked to approve before it is uploaded to the server. Folders, secret files and network paths (`\\server\...`) cannot be attached this way. Put the path in quotes if it contains spaces.

### Viewing results

When there are results, an **Analysis** button appears at the top right. The search conditions and SQL that were run, the result tables and the AI's interpretation are shown in order.

![Analysis view: total and error counts over time, and top error messages](images/en/analysis.png)

- Click a blue line number or `file:line` to open the original. Check the evidence to see whether the AI's interpretation is right.
- **Clear** removes the results and returns to the terminal.

| Available analysis | Example request |
|---|---|
| File information (size, format, line count, encoding) | Tell me what kind of file this is |
| Keyword and regular expression search | Find the lines with timeout and the 3 lines before and after |
| Log summary (counts over time, errors, repeated messages) | Find when errors spiked yesterday and why |
| Query CSV, TSV and JSON with SQL | Get the count and average response time per status code |
| Compare two files | Tell me the differences between the two config files |

### Sending only aggregated results to the AI

If you turn this on in the advanced settings when editing a connection, the AI cannot use file reading, search, comparison or SQL queries, which return original text. Only aggregates such as counts and time periods go to the AI.

### Temporary files

Downloaded files and files created by the AI are kept in a temporary folder and **deleted automatically when the app starts and closes.** If the AI edited files that have not been uploaded to the server, you are asked before the app closes. To continue an earlier chat after restarting the app, you need to download the server files again.

## 11. Reviewing records

### Activity

Click **Activity** in the status bar to see what the app has done in time order: commands sent, screen reads, file reads and writes, analysis, and each step of a transfer.

![Activity window: backup, temporary upload, size check and rename steps](images/en/activity.png)

- If there are new entries while it is closed, the button changes color.
- It closes by itself 10 seconds after the last activity. Click **Pin** to keep it open.
- The latest 1,000 entries are kept per tab. You can also expand **Progress** in the AI panel to see the steps of an AI task.

### Audit log

Click the clipboard icon at the top of the AI panel to see command and file transfer records, 300 at a time, latest first.

![Audit log: approved and rejected commands with exit codes](images/en/audit.png)

- Click a row to expand the command actually sent, the reason and the risk level. File transfers show the full paths, SHA-256 and backup location.
- The number in parentheses in the result is the exit code.
- You can filter by connection, decision and search text.
- Records are kept forever by default. You can shorten the period in **Settings > General**. Deleted records cannot be recovered.

## 12. Settings

Open Settings with the gear at the bottom of the left bar or `Ctrl+,`. Changes are previewed right away, but are kept only when you click **Save**.

<img src="images/en/settings.png" width="680" alt="Colors tab of Settings: terminal preview, app theme, color scheme">

| Tab | Main settings |
|---|---|
| General | App language (한국어, English), AI response language, date format, startup and closing, notifications, record keeping, defaults for new connections |
| Host | Keep-alive interval (default 60 seconds), adding the time to session log lines, viewing and deleting saved host keys |
| Terminal | Font and Korean font, size, spacing, cursor, scrollback, bell, word highlighting, right-click, copy on select, confirmation for multi-line paste |
| Colors | App theme (dark, light, Windows setting), terminal color scheme, minimum contrast, my color schemes |
| Display | App zoom (90–150%), app font, text size of the AI chat and approval box, keeping progress expanded |
| SFTP tab | Hidden files, columns, size display, compact rows and following the terminal folder in the SFTP view |
| Keyboard shortcuts | Changing and turning off app shortcuts |

- **App language** changes after you restart the app. Existing chats and records are not translated.
- **Notifications:** When the app window is in the background and the AI is waiting for approval or an answer, or finishes a task, you are notified by a flashing taskbar button or a Windows notification. Only the connection name is shown, never the command.
- **Word highlighting:** Enter something like `error=red, {ip}=cyan` to show those words in color in the terminal.
- **My color schemes:** You can import and export JSON in Windows Terminal format.
- Changing the **App zoom** does not affect the terminal text, which stays at the size you set.

## 13. Command tracking

This feature finds out when a command has finished and what its exit code is. The AI also uses it to judge the results of commands.

When a bash (4.4 or later) or zsh prompt appears right after connecting, one setup line is typed **only in the shell opened now**. Server files such as `.bashrc` are not changed, and the setup disappears when you disconnect. Depending on the shell's settings, this line may be kept in the command history.

| Status bar | Meaning |
|---|---|
| Command tracking: on | The end and exit code of commands are confirmed. |
| Command tracking: estimating | The end is estimated from the shape of the prompt and idle output. The exit code is unknown. |
| Command tracking: not applied | Skipped because something was typed right after connecting. |
| Command tracking: not in inner shell | This looks like an inner shell opened with `sudo su`, `bash`, `ssh`, etc., and tracking has not been applied to it yet. |
| Command tracking: off | Turned off in the connection settings. |

If it says estimating or not applied, try clicking **Enable command tracking** at an empty prompt.

It is not applied automatically to inner shells opened with `sudo su`, `sudo -i`, or by using `ssh` to reach another server. When you make an AI request at an empty prompt, the app asks whether to apply it, and **Apply and start** applies it and then starts your request. You can also apply it beforehand with **Enable command tracking** in the status bar. It has to be applied again each time you open a new inner shell. If the inner shell is not bash 4.4 or later or zsh, leave it with `exit` before making a request. Do not apply it at the prompt of a program that is not a shell. SFTP always uses the server and account you first connected with, regardless of the inner shell.

The app does not treat a result it cannot determine as a success. A pager such as `--More--` does not end the AI task. Approve the `q` (quit) or Space (next page) the AI proposes, or press the key yourself in the terminal, and the AI continues.

## 14. Security and storage locations

| Location | Contents |
|---|---|
| Windows Credential Manager (`nineTerm`) | Passwords and key passphrases you chose to save, AI API keys |
| `%APPDATA%\nineTerm\nineterm.db` | Connection list, settings, saved commands, skills, audit log, chat history (stored after masking secrets) |
| `%APPDATA%\nineTerm\known_hosts` | Host keys of trusted servers. Your own `~\.ssh\known_hosts` is not touched. |
| `%APPDATA%\nineTerm\guides\` | Guides created in the app |
| `%APPDATA%\nineTerm\temp\` | Downloaded files and files created by the AI. Emptied when the app starts and closes. |
| Locations you choose | Session logs, exported connection files. The app does not delete them. |

- Passwords and API keys are stored only in Credential Manager. Key files are not copied; only their paths are stored.
- Raw keystrokes are not recorded. If you turn on a session log, what appears on the screen is kept.
- If you set the environment variable `NINETERM_HOME`, that folder is used instead of `%APPDATA%\nineTerm`.
- The work folder of earlier versions (`%APPDATA%\nineTerm\workspaces`) is no longer used. The app does not delete it, so delete it yourself if you do not need it.

## 15. Keyboard shortcuts

Shortcuts marked `*` can be changed in **Settings > Keyboard shortcuts**.

### App and tabs

| Action | Keys |
|---|---|
| Open Settings | `Ctrl+,` |
| Find connections / quick connect * | `Ctrl+Shift+K` |
| New connection * | `Ctrl+Shift+N` |
| New tab with the same connection * | `Ctrl+Shift+D` |
| Close tab * | `Ctrl+Shift+W` |
| Reconnect * | `Ctrl+Shift+R` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Go to tab 1–9 | `Ctrl+Alt+1`–`9` |

### Terminal

| Action | Keys |
|---|---|
| Copy / paste | `Ctrl+Shift+C` / `Ctrl+V` |
| Find * | `Ctrl+Shift+F` |
| Saved commands * | `Ctrl+Shift+S` |
| Show side by side / next pane * | `Ctrl+Shift+E` / `Ctrl+Shift+P` |
| Larger / smaller / default text | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` |
| Approve / reject an AI command (while awaiting approval) | `Enter` / `Esc` |

### SFTP lists

| Action | Keys |
|---|---|
| Open / parent folder | `Enter` / `Backspace` |
| Refresh / rename / delete | `F5` / `F2` / `Del` |
| Type a path | `Ctrl+L`, `F4`, `Alt+D` |
| Select all | `Ctrl+A` |
| Move | `↑` `↓` `Home` `End` `PageUp` `PageDown`, first letter of the name |

### Editor and compare window

| Action | Keys |
|---|---|
| Save (in the compare window, save to server) | `Ctrl+S` |
| Find | `Ctrl+F` |
| Editor: undo / redo | `Ctrl+Z` / `Ctrl+Y` |
| Editor: indent / outdent | `Tab` / `Shift+Tab` |
| Compare: previous / next line | `F7` / `F8` |
| Compare: previous / next block | `Alt+↑` / `Alt+↓` |
| Compare: mark or unmark a block to apply | `Alt+→` |
| Compare: find previous / next | `Shift+F3` / `F3` |
| Compare: go to line | `Ctrl+G` |
| Compare: read again / compare all again | `F5` / `Shift+F5` |

### Dialogs and menus

| Action | Keys |
|---|---|
| Move between buttons | `←` `→` |
| Press a button directly | `Alt`+the underlined letter (e.g. `Alt+S` for `Save`) |
| Cancel or close | `Esc` |

## 16. Troubleshooting

### Running and connecting

| Symptom | Solution |
|---|---|
| The window is blank white or closes right away | Install or update the WebView2 Runtime. |
| SmartScreen warning when starting | This can appear because the app is not code-signed. Check where the file came from before running it. |
| "The key file cannot be read" | Check the key passphrase. Convert PuTTY `.ppk` keys to OpenSSH format before using them. |
| "The host key has changed" | Check with the server administrator. If the change is legitimate, delete the saved key in the warning dialog or **Settings > Host** and connect again. |
| "SSH agent…" errors | Check that the OpenSSH Authentication Agent service or Pageant is running and that you added the key with `ssh-add`. |
| The password could not be saved | The connection itself was saved. Enter the password each time you connect, or check Windows Credential Manager. |
| A tunnel could not be opened | Another program is using the same port, or the server does not allow it (`AllowTcpForwarding`). |
| Korean text is garbled | Change the text encoding in the advanced settings when editing the connection, then reconnect. |
| Command tracking stays on estimating | The shell may be bash older than 4.4 or a different shell. Try clicking **Enable command tracking** at an empty prompt. |

### AI

| Symptom | Solution |
|---|---|
| API key or connection errors | Save the key again in AI settings. For Ollama and Magnitude, check that it is running and that the model has been downloaded. |
| "The AI task was stopped because it timed out" | A command did not finish after three waits. It may still be running, so make a new request after it finishes, or stop it with `Ctrl+C`. |
| "Could not determine whether the command finished" | Check the result on the screen, then make a new request that says what happened. |
| "Not run · the shell did not accept the command" | The shell did not run the command, for example because of a syntax error. The AI proposes a corrected command, so you do not need to do anything. |
| "The analysis was stopped because it did not finish within … seconds" | Increase the analysis time limit in AI settings, or narrow the period or search conditions in your request. |

### Files

| Symptom | Solution |
|---|---|
| A transfer stopped because the server file changed | Download it again, edit it and upload it. |
| The download size limit was exceeded | Increase the limit in AI settings, or cut out only the part you need on the server and download that. |
| The SFTP button is not shown | File transfer is not available on Telnet and serial connections. |
