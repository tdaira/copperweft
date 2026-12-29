Copperweft v0.7.1 lets you move individual silkscreen reference labels on crowded boards ([#90](https://github.com/tdaira/copperweft/pull/90)).

### Adjusting labels

- Select a component in Layout and enable manual positioning in the selection inspector. Set X and Y relative to the component origin along the board axes. Clear the checkbox to restore automatic placement.
- Choose compact 0.5 mm lettering or rotate a label 90° to fit a narrow space. Layout, the 3D view and Gerber export use the same stroke geometry.
- The project saves these settings in `placement.json`. Older versions may discard them when saving.

Check the final artwork for overlaps before fabrication. JLC assembly mode reserves valid manual positions first and can move or omit labels to meet its clearance and size requirements.

### Choose a download

| Platform | Archive | Launch after extraction |
| --- | --- | --- |
| macOS on Apple Silicon | `Copperweft-v0.7.1-macOS-arm64.zip` | Open `Copperweft.app`. The app is ad-hoc signed and has no Apple notarization. macOS may block launch. |
| Windows x64 | `Copperweft-v0.7.1-Windows-x64.zip` | Run `copperweft-app.exe`. The executable is unsigned. Windows may show a warning. |
| Linux x86-64 | `Copperweft-v0.7.1-Linux-x86_64.tar.gz` | Run `./copperweft-app` in the extracted directory. Built on Ubuntu 24.04. Use a desktop with OpenGL and a working file chooser portal. |

On Ubuntu 24.04, X11 requires `libxkbcommon-x11-0`. See `LINUX.md` in the archive for runtime dependencies. The downloads include documentation, examples and licence notices. Compare the SHA-256 digest of the archive you downloaded with `SHA256SUMS.txt`.

### Using the AI assistant

Install Claude Code (`claude`) or the Codex CLI (`codex`), start it once in a terminal and sign in. On Windows, an installation inside WSL is not visible to Copperweft. Codex uses its `unelevated` sandbox there, whose network isolation is weaker than on macOS and Linux. For a project in a shared Windows folder, install Git for Windows if you use Claude Code.

[Source and build instructions](https://github.com/tdaira/copperweft/tree/v0.7.1#run-it) · [All changes since v0.7.0](https://github.com/tdaira/copperweft/compare/v0.7.0...v0.7.1)

