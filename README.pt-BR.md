<p align="right"><a href="README.md">English</a></p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark.pt-BR.svg">
  <img alt="Eavely v1.0: uma ilha no topo da sua tela. Windows 11, Rust nativo, sem telemetria." src="assets/banner-light.pt-BR.svg" width="100%">
</picture>

# <img src="assets/logo.png" width="36" alt=""> Eavely

![version](assets/badge-version.svg) ![license](assets/badge-license.svg) ![Projeto Brasileiro Open-Source](assets/badge-brasil.svg)

**Uma ilha no topo da tela que mostra o que o seu agente de código está pedindo e deixa você responder sem trocar de
janela.**

<div align="center">

<img src="assets/demo.gif" width="760" alt="O Eavely em uso: um pedido de permissão, uma pergunta, um trabalho concluído, tarefas, o Pomodoro e o Eavy tonto">

</div>

## O que faz

- **Claude Code ao vivo:** pedidos de permissão (permitir, negar ou sempre), perguntas e avisos de "terminou", respondidos na ilha
- **Tarefas:** os agentes só podem *propor*; quem aceita é você
- **Dia a dia:** Pomodoro, controle de mídia, avisos de volume e bateria, prateleira de arquivos
- **Eavy:** mora na ilha, reage ao que acontece e fica tonto se você clicar demais
- **Nativo e privado:** Rust com [Makepad](https://github.com/makepad/makepad), sem WebView, sem conta, sem telemetria

<table>
<tr>
<td><img src="assets/shot-approval.png" alt="Um pedido de permissão na ilha"></td>
<td><img src="assets/shot-question.png" alt="Uma pergunta do agente, respondida na ilha"></td>
</tr>
<tr>
<td><img src="assets/shot-shelf.png" alt="Arquivos guardados na prateleira"></td>
<td><img src="assets/shot-dizzy.png" alt="O Eavy tonto depois de cliques demais"></td>
</tr>
</table>

## Configurações

<img src="assets/settings.png" width="760" alt="A janela de Configurações: a página do Pomodoro, com os personagens animados no topo">

## Instalar

1. Baixe `Eavely-Setup-<versão>.exe` em [Releases](https://github.com/LimaEdu-7x/eavely/releases).
2. Execute. A instalação é só para o seu usuário, sem pedir administrador.

Requer Windows 11 (x64) e o [Microsoft Visual C++ Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).
O instalador não tem assinatura de código, então o Windows pode mostrar um aviso.

## Ligar o Claude Code

1. Abra as Configurações do Eavely (a engrenagem na ilha).
2. Em **Agentes**, na parte **Claude Code**, clique em **Instalar hooks** e clique de novo para confirmar.
3. Abra uma nova sessão do Claude Code. Os pedidos e as perguntas passam a aparecer na ilha.

Isso altera o `settings.json` do Claude Code, mantendo os seus hooks e guardando uma cópia. **Remover hooks**, na mesma
tela, desfaz; desinstalar o Eavely também os tira.

## Privacidade

Os seus dados ficam no seu computador. Veja [PRIVACY.md](PRIVACY.md).

## Compilar

Precisa de Windows 11, [Rust](https://rustup.rs) (MSVC, testado com 1.99) e as ferramentas de C++ do Visual Studio.

```powershell
cargo build --release
cargo test
```

O instalador também precisa de Python 3 e Inno Setup 6.3+:

```powershell
.\installer\empacotar.ps1 -Canal stable -Versao 1.0.0
```

## Licença

Código sob a [licença Apache 2.0](LICENSE); os trechos portados seguem a [licença MIT](LICENSE-MIT).

As licenças **não cobrem o personagem Eavy, a logo nem o nome Eavely**: veja o [NOTICE](NOTICE). Forks devem usar os
seus.

---

<sub>Baseado no [Coucou](https://github.com/Louis-CFM/coucou), de Louis Raillé, com permissão.</sub>
