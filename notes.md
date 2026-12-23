Copperweft v0.6.1 makes the AI assistant work on Windows, asks before work is lost and finds Japanese, Chinese and Korean fonts on more Linux systems.

### What changed

- **AI assistant on Windows** ([#81](https://github.com/tdaira/copperweft/pull/81)). In v0.6.0 every request to Claude Code or Codex failed on Windows. Copperweft now finds both where their installers put them, and both can run its commands. We tested the window with both assistants on Windows Server 2022.
- **Confirmation before work is lost** ([#80](https://github.com/tdaira/copperweft/pull/80)). Closing the window or quitting with unsaved changes asks first, and so does reverting to before the AI was asked. Components on the schematic can no longer be deleted from the layout page.
- **Current values in the window** ([#80](https://github.com/tdaira/copperweft/pull/80)). Zone nets, net roles, track width and "do not populate" show what the board has now. The AI bar says why a request was not started.
- **Newest Opus** ([#80](https://github.com/tdaira/copperweft/pull/80)). Claude Code is started with the newest Opus model.
- **3D view** ([#80](https://github.com/tdaira/copperweft/pull/80)). Thermal vias under a package are no longer drawn as header pins.
- **CJK fonts on Linux** ([#69](https://github.com/tdaira/copperweft/pull/69)). When no font is at the usual paths, Copperweft asks fontconfig. Thank you to [@kaznak](https://github.com/kaznak) for this contribution.

### Choose a download

| Platform | Archive | Launch after extraction |
| --- | --- | --- |
| macOS on Apple Silicon | `Copperweft-v0.6.1-macOS-arm64.zip` | Open `Copperweft.app`. The app is ad-hoc signed and has no Apple notarization. macOS may block launch. |
| Windows x64 | `Copperweft-v0.6.1-Windows-x64.zip` | Run `copperweft-app.exe`. The executable is unsigned. Windows may show a warning. |
| Linux x86-64 | `Copperweft-v0.6.1-Linux-x86_64.tar.gz` | Run `./copperweft-app` in the extracted directory. Built on Ubuntu 24.04. Use a desktop with OpenGL and a working file chooser portal. |

On Ubuntu 24.04, X11 requires `libxkbcommon-x11-0`. See `LINUX.md` in the archive for runtime dependencies. The downloads include documentation, examples and licence notices. Compare the SHA-256 digest of the archive you downloaded with `SHA256SUMS.txt`.

### Using the AI assistant

Install Claude Code (`claude`) or the Codex CLI (`codex`), start it once in a terminal and sign in. On Windows, an installation inside WSL is not visible to Copperweft. Codex uses its `unelevated` sandbox there, whose network isolation is weaker than on macOS and Linux. For a project in a shared Windows folder, install Git for Windows if you use Claude Code.

[Source and build instructions](https://github.com/tdaira/copperweft/tree/v0.6.1#run-it) · [All changes since v0.6.0](https://github.com/tdaira/copperweft/compare/v0.6.0...v0.6.1)
