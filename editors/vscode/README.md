# Fastc for Visual Studio Code

Open .fc files with native syntax highlighting, bracket matching, comments,
indentation, and Run / Check commands. The extension uses your installed
compiler, not a bundled executable.

Install locally from this directory:

```sh
npx --yes @vscode/vsce package
code --install-extension fastc-language-0.3.0.vsix
```

For WSL, install in the remote WSL extension host and set fastc.compilerPath
to the Linux compiler path if fastc is not on PATH.

Use the editor Run button or the command palette (Fastc: Run Current File,
Fastc: Check Current File). Diagnostics appear in the task terminal.
Use Format Document (Shift+Alt+F on Windows/Linux), or enable editor.formatOnSave for Fastc. Formatting uses a temporary copy of the current buffer, including unsaved changes, and never rewrites the original file directly. Inline diagnostics, completion and navigation are future work.

Fastc provides light and dark language file icons. File icon themes may override these icons. Editor defaults are language-specific and can be overridden in user settings.
