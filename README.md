<p align="right"><a href="README.pt-BR.md">Português</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark.en.svg">
  <img alt="Eavely v1.0: an island at the top of your screen. Windows 11, native Rust, no telemetry." src="assets/banner-light.en.svg" width="100%">
</picture>

# <img src="assets/logo.png" width="36" alt=""> Eavely

![version](assets/badge-version.svg) ![license](assets/badge-license.svg) ![Projeto Brasileiro Open-Source](assets/badge-brasil.svg)

**An island at the top of your screen that shows what your coding agent is asking for, and lets you answer without
switching windows.**

<div align="center">

<img src="assets/demo.gif" width="760" alt="Eavely in action: a permission request, a question, a finished job, tasks, the Pomodoro and a dizzy Eavy">

</div>

The interface is in Brazilian Portuguese for now.

## What it does

- **Claude Code, live:** permission requests (allow, deny or always), questions and "done" notices, answered from the island
- **Tasks:** agents can only *propose* them; you accept
- **Everyday things:** Pomodoro, media controls, volume and battery notices, a file shelf
- **Eavy:** lives in the island, reacts to what happens, and gets dizzy if you click too much
- **Native and private:** Rust with [Makepad](https://github.com/makepad/makepad), no WebView, no accounts, no telemetry

<table>
<tr>
<td><img src="assets/shot-approval.png" alt="A permission request on the island"></td>
<td><img src="assets/shot-question.png" alt="A question from the agent, answered on the island"></td>
</tr>
<tr>
<td><img src="assets/shot-shelf.png" alt="Files kept on the shelf"></td>
<td><img src="assets/shot-dizzy.png" alt="Eavy dizzy after too many clicks"></td>
</tr>
</table>

## Settings

<img src="assets/settings.png" width="760" alt="The settings window: the Pomodoro page, with the animated characters on top">

## Install

1. Download `Eavely-Setup-<version>.exe` from [Releases](https://github.com/LimaEdu-7x/eavely/releases).
2. Run it. It installs for your user only, without administrator rights.

Requires Windows 11 (x64) and the [Microsoft Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).
The installer is not code-signed, so Windows may show a warning.

## Connect Claude Code

1. Open Eavely's settings (the gear on the island).
2. Go to **Agentes** (Agents), section **Claude Code**, click **Instalar hooks** (Install hooks) and click again to confirm.
3. Start a new Claude Code session. Its requests and questions now show up on the island.

This edits your Claude Code `settings.json`, keeping your own hooks and a backup copy. **Remover hooks** (Uninstall
hooks), on the same page, undoes it; uninstalling Eavely removes them too.

## Privacy

Your data stays on your computer. See [PRIVACY.md](PRIVACY.md).

## Build from source

Needs Windows 11, [Rust](https://rustup.rs) (MSVC toolchain, tested with 1.99) and the Visual Studio C++ build tools.

```powershell
cargo build --release
cargo test
```

The installer also needs Python 3 and Inno Setup 6.3+:

```powershell
.\installer\empacotar.ps1 -Canal stable -Versao 1.0.0
```

## License

Source code under the [Apache License 2.0](LICENSE); ported parts keep their [MIT license](LICENSE-MIT).

The licenses **do not cover the Eavy character, the Eavely logo or the Eavely name**: see [NOTICE](NOTICE). Forks must
use their own.

---

<sub>Based on [Coucou](https://github.com/Louis-CFM/coucou), by Louis Raillé, with permission.</sub>
