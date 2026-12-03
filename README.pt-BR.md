<div align="center">

# Lunar Shell

**Um shell de área de trabalho rápido, nativo e bonito para Windows 10 e 11, feito em Rust.**

Dock estilo macOS · barra superior personalizável · ilha dinâmica · launcher instantâneo

[English](README.md) · [Arquitetura](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [Configuração](docs/configuration.md) · [Como contribuir](CONTRIBUTING.md)

![status](https://img.shields.io/badge/status-pre--alpha-orange)
![plataforma](https://img.shields.io/badge/plataforma-Windows%2010%20%7C%2011-blue)
![linguagem](https://img.shields.io/badge/linguagem-Rust-b7410e)

</div>

---

## Por que o Lunar

Os personalizadores de shell que existem para Windows ou são pesados (um motor
de navegador inteiro por widget) ou rodam *ao lado* da barra de tarefas e do
menu Iniciar nativos, em vez de substituí-los. O Lunar segue outro caminho:

- **Renderização nativa.** Toda superfície é desenhada com a Visual Layer do
  Windows (`Windows.UI.Composition`). Sem WebView, sem Electron.
- **Zero trabalho em repouso.** As animações rodam dentro do compositor do
  sistema (DWM), então o processo do Lunar dorme enquanto nada muda.
- **Substitui o shell de verdade.** A barra e o Iniciar nativos são escondidos
  e substituídos, e a tecla Windows pode ser direcionada para o Lunar.
- **Nunca deixa você sem saída.** Um supervisor mínimo reinicia módulos que
  caírem e devolve a barra nativa se algo continuar falhando.

## Situação

O Lunar está em **pré-alfa**. A Fase 0 (fundação) e a Fase 1 (dock) estão
implementadas; veja o [roadmap](docs/roadmap.md).

| Recurso | Situação |
| --- | --- |
| Dock de vidro com ampliação estilo macOS (embaixo, à esquerda ou à direita) | Pronto |
| Apps fixados, apps abertos, alternância de janelas, indicadores | Pronto |
| Esconder a barra nativa, reservar espaço na tela, sobreviver ao reinício do Explorer | Pronto |
| Ficar acima das janelas e se esconder em apps de tela cheia | Pronto |
| Captura da tecla Windows (Iniciar, nada ou launcher do Lunar) | Pronto |
| Supervisor com recuperação de falhas e início automático | Pronto |
| `config.toml` com recarga ao vivo | Pronto |
| Barra superior, bandeja, ilha dinâmica, launcher, widgets, wallpapers | Planejado |

## Primeiros passos

### Requisitos

- Windows 10 1903 ou mais novo (Windows 11 recomendado para o melhor efeito de vidro)
- [Rust](https://rustup.rs) estável (toolchain MSVC)

### Compilar e executar

```powershell
git clone https://github.com/mr-henr/lunar-shell
cd lunar-shell
cargo build --release
.\target\release\lunar.exe
```

O `lunar.exe` é o supervisor; ele inicia o `lunar-dock.exe` da mesma pasta.

Para iniciar o Lunar ao entrar no Windows:

```powershell
.\target\release\lunar.exe --install-autostart   # ativar
.\target\release\lunar.exe --remove-autostart    # desativar
```

### Saídas de emergência

| Situação | O que fazer |
| --- | --- |
| Algo parece errado | Pressione **Ctrl + Alt + Shift + Esc**: o Lunar devolve a barra nativa e fecha |
| O Lunar não está rodando e a barra continua escondida | Execute `lunar-dock.exe --restore-taskbar` |
| A dock continua caindo | O supervisor devolve a barra sozinho após 3 quedas em 60 s |

## Configuração

As configurações ficam em `%APPDATA%\Lunar\config.toml`, criado na primeira
execução. As mudanças valem na hora. Clique com o botão direito na dock e
escolha **Edit settings** para abrir o arquivo. Veja todas as opções em
[docs/configuration.md](docs/configuration.md).

Os logs ficam em `%LOCALAPPDATA%\Lunar\logs`.

## Estrutura do projeto

```text
apps/
  lunar/          supervisor: inicia e reinicia os módulos, início automático
  lunar-dock/     a dock
crates/
  lunar-core/     configuração, cálculo de layout, log (independe de plataforma, com testes)
  shell-win/      integração com o shell do Windows: barra, AppBar, janelas, hooks, ícones
  ui-kit/         kit de UI sobre a Visual Layer: vidro, superfícies, animação
docs/             arquitetura, roadmap, configuração, guia de desenvolvimento
```

## Licença

A licença ainda não foi escolhida. Até lá, todos os direitos são reservados ao
dono do projeto.
