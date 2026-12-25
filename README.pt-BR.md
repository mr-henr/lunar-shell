<div align="center">

# Lunar Shell

**Um shell de área de trabalho rápido, nativo e bonito para Windows 10 e 11, feito em Rust.**

Dock estilo macOS · barra superior personalizável · ilha dinâmica · launcher instantâneo

[English](README.md) · [Arquitetura](docs/architecture.md) · [Roadmap](docs/roadmap.md) · [Guia do usuário](docs/guia-do-usuario.md) · [Configuração](docs/configuration.md) · [Como contribuir](CONTRIBUTING.md)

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

O Lunar está em **pré-alfa**. As Fases 0 a 5 (fundação, dock, barra superior e
launcher, ilha dinâmica e central de controle, produtividade, papel de
parede e temas) estão
implementadas; veja o [roadmap](docs/roadmap.md).

| Recurso | Situação |
| --- | --- |
| Dock de vidro com ampliação estilo macOS, ou destaque de elevação, brilho ou nenhum (embaixo, à esquerda ou à direita) | Pronto |
| Tamanho da dock, flutuante ou colada na borda, formato pílula/arredondado/quadrado, barra na largura toda, ocultar automaticamente | Pronto |
| Apps fixados, apps abertos, alternância de janelas, indicadores, nome do app ao passar o mouse, miniaturas das janelas | Pronto |
| Vários monitores: escolha o monitor da dock, da barra e da ilha; opcionalmente mostre só as janelas daquele monitor | Pronto |
| Arrastar para reordenar, fixar e desafixar na dock; soltar programas ou arquivos do Explorer entre os ícones para fixá-los, ou segurar arquivos sobre um app aberto para trazer a janela dele (a dock escondida reaparece para isso) | Pronto |
| Esconder a barra nativa, reservar espaço na tela, sobreviver ao reinício do Explorer | Pronto |
| Ficar acima das janelas e se esconder em apps de tela cheia | Pronto |
| Captura da tecla Windows (Iniciar, nada ou launcher do Lunar) | Pronto |
| Supervisor com recuperação de falhas e início automático | Pronto |
| `config.toml` com recarga ao vivo, interface em inglês e português (Brasil) | Pronto |
| Barra superior: relógio, data, CPU e RAM, Configurações rápidas e notificações | Pronto |
| Layout da barra superior no estilo do KDE: escolher, ordenar e remover itens à esquerda, no centro (junto da ilha) e à direita, e item de uso do disco; espaços e separadores na dock | Implementado |
| Relógio do seu jeito: dia da semana, dia, mês, ano, por extenso ou abreviado, 12 ou 24 horas, segundos ou um formato próprio; o que está tocando na barra superior, nos widgets ou nos dois | Implementado |
| Menu Iniciar do Lunar (opcional, na tecla Windows e no botão da dock), visual Órbita, Fases ou Bismuth, com cor de vidro própria: coleções que você cria, nomeia, colore, organiza arrastando e compacta, foto de perfil, todos os apps por letra, arquivos recentes, a lua do dia, bloquear e energia | Implementado |
| Launcher na tecla Windows: apps, ferramentas do Windows (Gerenciamento de Disco, Gerenciador de Dispositivos, Serviços…), configurações, pastas, arquivos, arquivos recentes, calculadora, pesquisa na web, filtros por tipo e exclusões; atalho extra opcional | Pronto |
| Alternador de janelas no Alt + Tab, com miniaturas ao vivo por último uso | Implementado, a validar em hardware |
| Visão de tarefas no Win + Tab: janelas abertas e áreas de trabalho virtuais (ir, criar, fechar) | Implementado, a validar em hardware |
| Encaixe de janelas arrastando até a borda ou com Win + setas, oferecendo as outras janelas para a parte vazia | Implementado, a validar em hardware |
| Executar no Win + R (argumentos, pastas, endereços, como administrador, comandos já usados) e menu rápido no Win + X | Implementado, a validar em hardware |
| Menu da área de trabalho: tamanho e ordem dos ícones, atualizar, colar, novos itens, configurações; o do Windows a um clique | Implementado, a validar em hardware |
| Ilha dinâmica: o que está tocando em qualquer app, controles de mídia, volume e brilho (no lugar do indicador original do Windows 10) | Pronto |
| Ilha ao redor do relógio centralizado: o relógio não sai do lugar e um anel mostra quanto da música já tocou | Pronto |
| Bateria do notebook como uma lua na barra superior: a parte iluminada é a carga, crescente na tomada e minguante na bateria, com avisos na ilha ao ligar ou tirar o carregador, com carga cheia e baixa | Pronto |
| Modos de energia no menu da bateria: Alto desempenho, Performance, Equilibrado e Economia de energia, também em notebooks em que o Windows só tem o plano Equilibrado | Implementado, ainda sem teste em notebook |
| Atividades na ilha: prateleira de arquivos (solte arquivos na barra e arraste-os depois), cronômetro, próximo lembrete | Pronto |
| Cartão de mídia: barra de progresso com avanço, letras sincronizadas (LRCLIB) ou, sem sincronização, letra para rolar, miniaturas de vídeo, botão para fixar aberto e mais largo, com mais letra | Pronto |
| Integrado ao Windows: modo claro ou escuro, cor de destaque, transparência, efeitos de animação e alto contraste seguidos ao vivo | Pronto |
| Teclado no menu Iniciar, launcher, central de controle e Configurações; dock e Configurações lidas por leitores de tela (UI Automation) | Implementado, a validar em hardware |
| Dock que se esconde de forma inteligente: só quando uma janela a cobre | Pronto |
| Respeita o Não perturbe; modo jogo libera a CPU para jogos em tela cheia | Pronto |
| Central de controle: Wi-Fi, Bluetooth, volume e brilho | Pronto |
| Emparelhar e remover dispositivos Bluetooth, também pela notificação | Implementado, a validar em hardware |
| Visual: cor de destaque do papel de parede, ícones da dock tingidos ou em cinza, botões rápidos da central de controle escolhidos e ordenados | Pronto |
| Notificações na ilha dinâmica | Implementado |
| Histórico da área de transferência no Win + V: textos, imagens e arquivos, busca, fixar e colar | Implementado |
| Conversor radial de arquivos no Ctrl + arrastar: imagens para PNG, JPG, PDF, ICO, BMP, TIFF; áudio e vídeo para MP3, M4A, WAV, FLAC, MP4, WMV | Implementado |
| Widgets em um painel central com abas (relógio, Win + W ou barra superior), montado por uma pergunta no primeiro uso, com galeria que explica e busca cada um; modo de edição, pilhas, painel lateral ou na área de trabalho; clima, foco, tarefas com prazo, notas, kanban, calendário, relógios mundiais, fotos, aparelhos, monitor do sistema, atalhos, lembretes, área de transferência, agenda (iCal), música | Implementado |
| Temas: cor de destaque do Windows ou personalizada, cores de vidro prontas e uma opção de transparência para todas as superfícies | Pronto |
| Papel de parede animado atrás dos ícones: vídeo decodificado pela GPU, estilos aurora e gradiente desenhados pelo compositor, ou as imagens paradas Lua e Eclipse; pausado quando coberto, bloqueado, na bateria ou na economia de bateria | Pronto |
| Descansos de tela abertos pelo próprio Windows (eclipse ao vivo, relógio em órbita e nascer da Terra), com o PIN na volta, e seis imagens originais para a tela de bloqueio, que podem combinar com o estilo visual | Pronto, falta validar em hardware |
| Janela de configurações: as opções mais usadas como desenhos, amostras de cor, chaves e controles deslizantes, com busca, aplicadas na hora | Pronto |
| Estilos visuais: Clássico, Luar e Eclipse, uma escolha para todas as superfícies | Pronto |
| `Win + Esc` desliga o Lunar (volta à barra do Windows) e liga de novo; opção de iniciar com o Windows | Pronto |
| Instalador por usuário (sem admin) e publicação automática de versões | Pronto |
| Ícones da bandeja dos outros apps na barra superior (experimental) | Pronto |
| Itens da barra superior enviados para a gaveta da bandeja com o botão direito | Implementado |
| Remoção segura de pendrives e outros dispositivos pela barra superior | Implementado |
| Atualização automática, builds assinados | Planejado |

## Primeiros passos

### Instalar

Rode o `LunarShell-Setup-<versão>.exe` das
[releases](https://github.com/mr-henr/lunar-shell/releases). Ele instala só
para o seu usuário, não pede permissão de administrador e pode iniciar o
Lunar quando você entra no Windows. Veja [instalação e
publicação](docs/releasing.md) (em inglês).

### Requisitos (para compilar o código)

- Windows 10 1903 ou mais novo (Windows 11 recomendado para o melhor efeito de vidro)
- [Rust](https://rustup.rs) estável (toolchain MSVC)

### Compilar e executar

```powershell
git clone https://github.com/mr-henr/lunar-shell
cd lunar-shell
cargo build --release
.\target\release\lunar.exe
```

O `lunar.exe` é o supervisor; ele inicia o `lunar-ui.exe` (dock, barra superior e
launcher) da mesma pasta.

Para iniciar o Lunar ao entrar no Windows:

```powershell
.\target\release\lunar.exe --install-autostart   # ativar
.\target\release\lunar.exe --remove-autostart    # desativar
```

### Saídas de emergência

| Situação | O que fazer |
| --- | --- |
| Algo parece errado | Pressione **Ctrl + Alt + Shift + Esc**: o Lunar devolve a barra nativa e fecha |
| O Lunar não está rodando e a barra continua escondida | Execute `lunar-ui.exe --restore-taskbar` |
| O Lunar continua caindo | O supervisor devolve a barra sozinho após 3 quedas em 60 s |

## Configuração

As configurações ficam em `%APPDATA%\Lunar\config.toml`, criado na primeira
execução. As mudanças valem na hora. Clique com o botão direito na dock e
escolha **Editar configurações** para abrir o arquivo. Veja todas as opções em
[docs/configuration.md](docs/configuration.md).

Os logs ficam em `%LOCALAPPDATA%\Lunar\logs`. Para relatar um problema, use
**Relatório de diagnóstico…** na janela de configurações: ele salva na Área de
Trabalho um arquivo de texto com a versão do Windows, as preferências que o
Lunar enxerga, os monitores, o `config.toml` e o fim dos logs.

O idioma da interface segue o Windows; para fixar um, use
`language = "pt-BR"` ou `language = "en"` na seção `[shell]`.

## Launcher

Toque na **tecla Windows** para abrir o launcher, digite e pressione **Enter**.

| Entrada | Ação |
| --- | --- |
| Prefixo `a:` `s:` `p:` `f:` | Busca só apps, configurações, pastas ou arquivos |
| Prefixo `=`, ou qualquer conta como `12*(3+4)` | Calculadora; Enter copia o resultado |
| Prefixo `>`, ou Win + R | Executa um comando, com seus argumentos |
| Setas para cima e para baixo, Page Up / Page Down | Move a seleção |
| Tab / Shift + Tab | Troca o filtro de tipo (Tudo, Apps, Configurações, Pastas, Arquivos) |
| Shift + Enter | Mostra o arquivo ou a pasta no Explorer |
| Esc | Limpa a busca e depois fecha |

Os resultados que você abre com frequência sobem no ranking. Tipos removidos de
`default_kinds` continuam acessíveis pelo prefixo.

## Estrutura do projeto

```text
apps/
  lunar/          supervisor: inicia e reinicia os módulos, início automático
  lunar-ui/       dock, barra superior e launcher (um processo, uma thread de UI)
crates/
  lunar-core/     configuração, layout, busca, calculadora, idiomas, log (independe de plataforma, com testes)
  shell-win/      integração com o shell do Windows: barra, AppBar, janelas, hooks, ícones, apps, sistema
  ui-kit/         kit de UI sobre a Visual Layer: vidro, texto, superfícies, animação
docs/             arquitetura, roadmap, guia do usuário, configuração, guia de desenvolvimento
```

## Licença

O Lunar Shell é software livre, sob a
[Licença Pública Geral GNU versão 3](LICENSE) (GPL-3.0-only). Você pode usar,
estudar, compartilhar e modificar; quem distribuir uma versão modificada
precisa publicar o código dela sob a mesma licença. Copyright © 2026 Flavio
Henrique.
