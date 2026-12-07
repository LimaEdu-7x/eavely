# Privacy / Privacidade

## English

Eavely has no accounts, no telemetry and no ads.

- **Stored on your computer** (`%APPDATA%\Eavely`): settings, tasks, the file shelf (paths only, no copies) and logs
  kept for up to 7 days, which may include file paths.
- **Agent requests** travel through a local Windows named pipe restricted to your user. They are not sent anywhere.
- **Claude Code:** when you connect it, Eavely edits `~/.claude/settings.json` to add its hooks, and keeps a backup.
- **Network:** only the update check, which downloads files from this repository's GitHub releases. It runs only if
  you turn it on. GitHub sees your IP address, as with any download.

## Português

O Eavely não tem conta, telemetria nem anúncios.

- **Fica no seu computador** (`%APPDATA%\Eavely`): configurações, tarefas, a shelf (só caminhos, sem cópias) e logs
  guardados por até 7 dias, que podem conter caminhos de arquivos.
- **Os pedidos dos agentes** passam por um pipe local do Windows restrito ao seu usuário. Não são enviados a lugar
  nenhum.
- **Claude Code:** quando você o conecta, o Eavely edita `~/.claude/settings.json` para incluir os hooks e guarda uma
  cópia.
- **Rede:** só a checagem de atualização, que baixa arquivos dos releases deste repositório no GitHub. Ela só roda se
  você ligar. O GitHub vê o seu IP, como em qualquer download.
