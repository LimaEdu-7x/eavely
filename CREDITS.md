# Créditos

## Licença do Eavely

O código-fonte é **Apache License 2.0** (`LICENSE`, `NOTICE`). A Apache 2.0 **não cobre o personagem Eavy nem a
arte derivada do Mochi** (desenho, expressões, animações como personagem, ícones e imagens que o mostram): eles
seguem a permissão abaixo, que vale só para o Eavely e não passa para quem reutilizar o código. Os trechos
portados do Coucou continuam sob a MIT dele (`LICENSE-MIT`) e `third_party/makepad-hal` sob a licença do
Makepad.

A **logo** (`assets/eavely.ico`, `assets/eavely-tray.ico`) e o nome **Eavely** também ficam fora da Apache 2.0:
arte do autor do Eavely, todos os direitos reservados (`NOTICE`).

## Coucou, de Louis Raillé

O Eavely é uma cópia fiel da interface e das animações do **Coucou**, de Louis Raillé.

- Repositório: https://github.com/Louis-CFM/coucou
- Commit de referência: `202082ee0204bbc4fb78d8178cea3f0c6fcc34e4` (2026-11-24)
- Código: MIT License, Copyright (c) 2026 Louis Raillé.
- Nome, personagem Mochi, ícone, sons e mídia: `LICENSE-ASSETS.md` do Coucou (todos os direitos reservados ao autor).

### Escopo da permissão do autor

Permissão escrita de Louis Raillé (2026-11-20), para o projeto Eavely, nestes limites:

- **Uso não comercial.** O Eavely é grátis, sem anúncios e sem telemetria.
- **Sem o nome "Coucou" nem "Mochi"** e **sem o ícone do Coucou**. O personagem se chama **Eavy** (Mochi + 3 traços).
- **Sem os sons do Coucou.** Os sons do Eavely são próprios.

### Arquivos derivados do Coucou

Todo trecho copiado do Coucou mantém o aviso de copyright MIT no arquivo e cita o arquivo de origem. Lista:

| Arquivo do Eavely | Origem no Coucou (commit acima) | O que foi usado |
|---|---|---|
| `crates/shell/src/geometria.rs` | `windows/src/core/layout.ts:71-72`, `src/style.css:62-69` | Faixa de revelação de 240x6 DIP e o atraso de 0,6 s para recolher (valores). |
| `crates/common/src/win.rs` | `windows/hook/src/win.rs` | SID do usuário (`sid_do_token`). |
| `crates/common/src/protocolo.rs`, `app/eavely-cli/src/main.rs` | `windows/hook/src/main.rs` | Regras do relay, corte de texto e saída `hookSpecificOutput`. |
| `crates/common/src/pipe.rs` | `windows/hook/src/win.rs` | Conferência do dono do servidor do pipe, espera em `ERROR_PIPE_BUSY`, observação do processo pai. |
| `crates/ui/src/eavy.rs` | `windows/src/mochi/engine.ts`, `core/layout.ts`, `island/island.ts` | O motor do personagem: animações, olhos, estados, emotes, aceno, partículas, lugar na ilha, carinho e tapa. |
| `crates/ui/src/tropa.rs` | `windows/src/hub/hero.ts`, `hub/frames.ts`, `mochi/engine.ts`, `mochi/outfits.ts` | A faixa animada das Configurações: fundo, partículas, andar, saltos, temas por página, mãos, óculos e coroa. |
| `crates/ui/src/app.rs`, `forma.rs` | `windows/src/views/`, `island/`, `core/layout.ts`, `src/style.css` | A ilha: formas, tempos, cartões (inclusive o de atualização) e medidas. |
| `crates/ui/src/config.rs` | `windows/src/hub/shell.ts`, `hub/hub.css`, `settings/main.ts`, `settings/updates.ts`, `settings/settings.css`, `core/shortcuts.ts` | A janela de Configurações: menu, páginas, opções, textos (traduzidos) e medidas. |

## Makepad (cópia local de um crate)

`third_party/makepad-hal`: cópia de `platform/hal` do Makepad (commit `506ec05105b9adb08d1d21f9879df181b5244ea7`),
MIT License, Copyright (c) 2023 Makepad B.V. (`third_party/makepad-hal/LICENSE`). Mudanças: não cria as threads de
gamepad e as janelas usam o ícone do exe.
