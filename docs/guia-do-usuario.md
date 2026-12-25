# Guia do usuário do Lunar Shell

[English](user-guide.md) · [README](../README.pt-BR.md) · [Configuração](configuration.md)

Este guia mostra como usar o Lunar no dia a dia. Cada opção tem um nome
em **Configurações** (clique com o botão direito na dock > **Configurações**)
e uma chave no arquivo `%APPDATA%\Lunar\config.toml`, descrita em
[configuration.md](configuration.md). As mudanças valem na hora.

## Sumário

1. [Primeiros passos](#primeiros-passos)
2. [Dock](#dock)
3. [Barra superior](#barra-superior)
4. [Ilha dinâmica](#ilha-dinâmica)
5. [Busca (launcher) e menu Iniciar](#busca-launcher-e-menu-iniciar)
6. [Central de controle](#central-de-controle)
7. [Notificações](#notificações)
8. [Widgets](#widgets)
9. [Área de transferência e conversor](#área-de-transferência-e-conversor)
10. [Aparência e papel de parede](#aparência-e-papel-de-parede)
11. [Descanso de tela e bloqueio](#descanso-de-tela-e-bloqueio)
12. [Vários monitores](#vários-monitores)
13. [Atalhos de teclado](#atalhos-de-teclado)
14. [Problemas e segurança](#problemas-e-segurança)

## Primeiros passos

- **Instalar:** rode o instalador da página de releases. Ele instala só
  para o seu usuário, sem pedir administrador. Marque **Iniciar com o
  Windows** se quiser o Lunar ao entrar.
- **Ligar e desligar:** **Win + Esc** liga ou desliga o Lunar. Ao
  desligar, a barra de tarefas do Windows volta.
- **Consumo:** o Lunar fica parado quando você não mexe nele, perto de
  0% de CPU e uns 25 MB de memória. O log registra a memória a cada 5
  minutos em `%LOCALAPPDATA%\Lunar\logs`.

## Dock

- **Abrir e alternar apps:** clique no ícone. Com o app aberto, o clique
  traz a janela para a frente; outro clique minimiza.
- **Fixar e desafixar:** botão direito no ícone > **Fixar na dock** ou
  **Desafixar**. Também dá para arrastar um arquivo ou atalho do
  Explorador para o espaço entre dois ícones.
- **Levar um arquivo até um app:** arraste-o até a dock (se ela estiver
  escondida, vá até a borda da tela que ela aparece) e segure-o sobre o
  ícone de um app aberto. Depois de meio segundo a janela do app vem para
  a frente, mesmo minimizada; solte o arquivo nela.
- **Reordenar:** arraste o ícone para o lugar novo.
- **Miniaturas:** pare o mouse sobre um app aberto para ver as janelas
  dele; clique numa para ir até ela.
- **Pastas na dock:** fixe uma pasta (Downloads, por exemplo) e clique
  nela para ver os itens em grade, por data ou por nome.
- **Grupos de apps:** botão direito num app > **Adicionar ao grupo**. O
  grupo mostra quatro ícones e abre como uma pequena dock.
- **Lixeira:** fica no fim da dock. Solte arquivos nela para apagar;
  botão direito para esvaziar.
- **Widgets na dock:** clima, foco e relógio podem virar ícones vivos
  (botão direito na dock > **Adicionar**).
- **Pontos sob o ícone:** um por janela aberta, até três. Um ponto na cor
  de destaque que pulsa quer dizer que o app pede a sua atenção.
- **Ícones do mesmo tamanho:** ícones de formato irregular ficam sobre
  uma base arredondada. Desligue em Configurações > Dock.
- **Contador de notificações:** o número vermelho no ícone mostra
  quantas notificações o app tem.
- **Aparência:** em Configurações > Dock você escolhe posição (embaixo,
  esquerda, direita), tamanho, efeito ao passar o mouse (Ampliar, Sutil,
  Erguer, Brilho, Windows), indicador de app aberto, cores dos ícones
  (do app, tons do destaque ou cinza) e se a dock se esconde sozinha.

## Barra superior

- **Itens:** relógio, data, CPU e memória, disco, clima, agenda,
  relógios mundiais, Wi-Fi, som, notificações, bandeja e mais.
  Em Configurações > Barra superior, monte a barra em três
  partes (esquerda, centro e direita) e use o menu de cada item para
  mover, tirar ou **Juntar ao relógio**.
- **Junto ao relógio:** clima, próximo evento e relógios mundiais podem
  aparecer logo depois da hora, sempre ou só com o mouse em cima.
- **Bateria (notebooks):** uma lua em que a parte iluminada é a carga. Na
  tomada, a luz fica à direita e um pequeno satélite aparece, que
  gira em volta da lua enquanto a bateria carrega; na bateria,
  a luz fica à esquerda; com 20% ou menos, ela fica vermelha. Clique para
  ver o tempo restante e os **modos de energia**: Alto desempenho,
  Performance, Equilibrado e Economia de energia, com uma marca no que está
  em uso. Escolher um troca o Windows na hora, e a ilha confirma. Em
  notebooks em que o Windows só tem o plano Equilibrado, os modos são as
  posições do controle de energia do próprio Windows, e Performance é um
  plano que o Lunar cria na primeira vez que você o escolhe ("Performance
  (Lunar)", entre o Equilibrado e o Alto desempenho). Para apagá-lo, escolha
  outro modo e rode `powercfg /delete 4c554e41-5250-4552-8a11-9d3c5e0b7f21`. O modo escolhido
  continua valendo ao ligar ou tirar o carregador.
- **Bandeja:** os ícones da bandeja ficam numa gaveta que a seta abre.
  Botão direito na seta escolhe, para cada app, Barra, Gaveta ou
  Escondido.
- **Barra mais limpa:** clique com o botão direito num item do Lunar (a
  área de transferência, por exemplo) e escolha **Enviar para a bandeja**
  para guardá-lo na gaveta. Lá, botão direito e **Mostrar na barra** traz
  o item de volta. **Remover da barra** tira o item de vez; para tê-lo de
  novo, adicione em Configurações > Barra e ilha.
- **Brilho:** fica na central de controle. Para tê-lo também na barra,
  adicione o item nas configurações da barra; ele só aparece quando a tela
  deixa o Lunar mudar o brilho (quase todo notebook e monitores com DDC/CI
  ligado).
- **Remover com segurança:** um ícone de USB aparece enquanto há um
  pendrive ou outro dispositivo que precise disso. Clique nele, escolha o
  dispositivo e espere o aviso **Pode desconectar**. Se aparecer
  **Dispositivo em uso**, feche os arquivos e programas que o usam e
  tente de novo.
- **Menu da barra:** botão direito num espaço vazio da barra para
  **Iniciar cronômetro**, **Abrir a prateleira** ou **Novo lembrete**.

## Ilha dinâmica

A pílula no centro da barra.

- **Mídia:** mostra o que toca em qualquer app (Spotify, navegador,
  players). Passe o mouse para o cartão com capa, progresso, letras
  sincronizadas e controles. Role a roda do mouse sobre ela para mudar
  o volume. O alfinete no canto mantém o cartão aberto e o alarga
  para mostrar mais da letra; outro clique solta. Letras sem sincronização acompanham a música de forma
  aproximada: role a roda sobre elas para ajustar.
- **Ao redor do relógio:** com o relógio no centro da barra, a ilha dá a
  volta nele e o relógio não sai do lugar. O anel mostra quanto da música
  já tocou, e o nome aparece por 4 segundos quando a música troca. Passe
  o mouse em um dos lados para o cartão, que abre embaixo da barra. Em
  Configurações > Ilha, deixe o nome sempre à vista ou volte ao relógio
  ao lado da ilha.
- **Volume e brilho:** as teclas mostram o nível na ilha, também sobre
  apps em tela cheia. No Windows 10, substituem o indicador original.
- **Notificações:** chegam na ilha. O **×** no canto dispensa sem abrir
  o app.
- **Bateria:** ao ligar o carregador, a lua passa por cheia; ao tirar,
  por um eclipse. Carga completa, 20% e 10% também aparecem.
- **Prateleira de arquivos:** arraste arquivos do Explorador para a
  barra superior; eles ficam guardados (até 50). Clique no ícone da
  prateleira na ilha para abrir a grade: clique para abrir, arraste
  para uma pasta, e-mail ou chat, ou use o botão direito para **Mostrar
  na pasta**, **Copiar** e **Tirar da prateleira**. Os arquivos
  continuam onde estavam; a prateleira guarda só o caminho.
- **Cronômetro:** inicie pelo menu da barra. Um clique pausa e continua;
  botão direito para recomeçar ou parar.
- **Próximo lembrete:** um lembrete com hora marcada aparece 15 minutos
  antes, com os minutos que faltam.

## Busca (launcher) e menu Iniciar

- **Abrir:** toque a tecla **Windows**, digite e aperte **Enter**.
- **Resultados por tipo:** apps, configurações, pastas e arquivos vêm em
  grupos com título; a linha embaixo mostra as teclas que agem sobre o
  selecionado.
- **Filtrar:** **Tab** alterna entre Tudo, Apps, Configurações, Pastas e
  Arquivos. Prefixos `a:` `s:` `p:` `f:` fazem o mesmo.
- **Ferramentas do Windows:** Gerenciamento de Disco, Gerenciador de
  Dispositivos, Serviços, Visualizador de Eventos, Editor do Registro e
  outras aparecem pelo nome em português ou inglês, ou pelo nome do
  arquivo (`diskmgmt.msc`). Elas também estão em "Todos os apps" do menu
  Iniciar do Lunar.
- **Calculadora:** digite uma conta (`12*(3+4)`); **Enter** copia o
  resultado.
- **Mostrar na pasta:** **Shift + Enter** num arquivo ou pasta.
- **Menu do resultado:** botão direito num resultado (ou a tecla de
  menu) para **Abrir**, **Executar como administrador**, **Abrir local
  do arquivo**, **Fixar** ou **Desafixar da dock**, **Copiar caminho** e
  **Desinstalar…**. Só aparece o que faz sentido para cada resultado.
- **Fechar:** **Esc** limpa o texto e, de novo, fecha a busca; a janela
  que estava na frente recebe o foco de volta.
- **Menu Iniciar do Lunar:** em Configurações você pode trocar a tecla
  Windows para abrir o menu Iniciar do Lunar, com coleções de apps. As
  setas andam por ele, **Tab** vai para o próximo grupo e **Enter** abre.
- **Memória:** três minutos depois de fechada, a busca devolve o índice
  de arquivos e os ícones, e carrega tudo de novo na próxima vez.

## Central de controle

O botão na direita da barra superior.

- **Wi-Fi e Bluetooth:** clique para ligar ou desligar; a seta abre a
  lista de redes ou aparelhos. Redes com senha pedem a senha ali mesmo.
- **Pelo teclado:** as setas andam entre os botões e mudam os controles
  deslizantes, e **Enter** liga ou desliga um botão.
- **Emparelhar um dispositivo Bluetooth:** deixe-o em modo de
  emparelhamento, abra a seta do Bluetooth e escolha **Emparelhar um
  dispositivo**; clique nele quando aparecer. Se surgir um código,
  confira se é o mesmo no aparelho, ou digite-o no teclado que está
  sendo emparelhado. **Remover um dispositivo** desfaz o emparelhamento.
  Aparelhos antigos, que pedem um código digitado no PC, são
  emparelhados nas configurações do Windows, abertas pela mesma lista.
- **Volume e brilho:** arraste as barras; a seta do volume escolhe a
  saída de som e o volume de cada app. O sol ao lado do
  brilho entra em eclipse conforme a tela escurece: inteiro em 100%, um
  anel de luz em 0.
- **Botões rápidos:** Hotspot, Modo avião, Não perturbe, Modo escuro,
  Manter ativo e Capturar tela. **Botão direito no painel** escolhe
  quais aparecem; sobre um botão, também move para a esquerda ou para a
  direita.

## Notificações

- **Clique numa notificação** para ir ao assunto dela: a aba do navegador,
  a conversa ou a página. Alguns apps não têm como receber o clique de
  fora; neles, a janela vem para a frente, ou o app abre.
- Quando o Windows percebe um dispositivo Bluetooth novo por perto, a
  notificação na ilha tem o botão **Emparelhar**. O Lunar emparelha o
  dispositivo citado nela; quando não dá para saber qual é, mostra a
  lista para você escolher.
- O sino na barra abre a central de notificações, agrupada por app, com
  **Limpar tudo** e **Não perturbe**.
- Em Configurações > Ilha, **Só a ilha mostra notificações** desliga o
  balão do Windows no canto, para a notificação não aparecer duas
  vezes. O Lunar desfaz isso ao desligar a opção ou ao sair.

## Widgets

- **Abrir:** um clique no relógio, **Win + W** ou o botão de widgets na
  barra. O painel abre no meio da tela, embaixo da barra.
- **Primeira vez:** o painel pergunta o que você quer ver. Deixe marcado o
  que serve para você e clique em **Montar meu painel**. **Pular** mostra
  tudo.
- **Abas:** **Hoje** (calendário, clima, próximos compromissos, tarefas e
  foco), **Agenda** (calendário, compromissos, lembretes e relógios
  mundiais), **Foco** (cronômetro, tarefas, notas e quadro), **Meu PC**
  (desempenho, bateria dos aparelhos, atalhos e área de transferência) e
  **Mídia** (o que está tocando e fotos). **Ctrl + 1** a **5** troca de aba.
- **Widget vazio:** ocupa uma linha, que diz para que ele serve e tem o
  botão para começar, como **Escolher cidade** ou **Criar lembrete**.
- **Adicionar:** o botão **Adicionar** abre a galeria, com o que cada
  widget faz. Dá para buscar pelo que você precisa, como `bateria`.
- **Editar:** o lápis permite arrastar, remover, mudar a largura (1 a 3
  colunas), empilhar, renomear e criar abas. Botão direito num widget
  abre as opções dele.
- **Painel na lateral:** em Configurações > Widgets e conversor, desligue
  **Painel largo com abas** para usar o painel estreito.
- **Lembretes:** digite numa linha, como `Dentista amanhã 15h` ou
  `Viagem 20/12`.

## Área de transferência e conversor

- **Histórico:** **Win + V** abre o histórico do Lunar. **Enter** cola o
  item onde você estava digitando; **Shift + Enter** só copia.
- **Conversor:** segure **Ctrl** e arraste um arquivo; um círculo de
  formatos aparece em volta do cursor. Solte numa fatia e a cópia
  convertida é criada ao lado do original (imagens, PDF, áudio, vídeo e
  ZIP), sem instalar nada.

## Aparência e papel de parede

- **Configurações:** as opções são desenhos, amostras de cor e controles
  deslizantes, por seção. É só digitar para buscar em todas. Uma opção
  apagada diz o que ligar antes, e a seta ao lado do nome volta ao padrão.
  Uma opção que o seu PC ou a edição do Windows dele não consegue usar (as
  de bateria num PC de mesa, por exemplo) aparece desativada, diz o motivo
  e só pode ser desligada.
- **Estilo visual:** **Clássico**, **Luar** (vidro escuro iluminado pela
  lua, com a lua de hoje na dock) ou **Eclipse** (vidro preto com anéis de
  luz na sua cor de destaque). Muda tudo de uma vez.
- **Cor de destaque:** a do Windows, uma das prontas ou **Do papel de
  parede**, que segue a cor principal da sua imagem de fundo.
- **Vidro:** cor e intensidade do vidro de todas as superfícies, ou
  **Integrado ao Windows**, que segue o modo claro ou escuro, a cor e a
  transparência do sistema.
- **Papel de parede animado:** vídeo em loop, os estilos Aurora e
  Gradiente, que se mexem, ou Lua e Eclipse, imagens paradas feitas para
  os estilos acima. O vídeo pausa quando janelas cobrem a área de trabalho, na
  bateria e em jogos em tela cheia, e o Lunar faz uma cópia leve dele.

## Descanso de tela e bloqueio

Em **Configurações > Descanso e bloqueio**:

- **Descanso de tela do Lunar** entra no lugar do descanso do Windows.
  Escolha **Eclipse ao vivo**, **Órbita** (o relógio com uma lua marcando
  os segundos) ou **Horizonte** (a Terra nascendo atrás da lua) e clique em
  **Testar** para ver na hora.
- Ele aparece depois dos minutos que você escolher, desde que o Windows
  demore mais que isso para desligar a tela; a opção avisa quando não é o
  caso. Mexer o mouse ou apertar uma
  tecla fecha, e o Windows pede o seu PIN ou senha.
- Se ele pede o PIN, **Bloquear** nos menus do Lunar abre o descanso na
  hora. O PC é bloqueado assim que você sai dele, mesmo que seja logo. O
  Win + L continua o do Windows.
- Na bateria a tela só fica preta, para economizar. **Mostrar a cena na
  bateria** muda isso.
- **Imagem** põe uma das seis imagens do Lunar na tela de bloqueio do
  Windows, ou a que combina com o seu estilo visual. O relógio e o PIN por
  cima continuam os do Windows. **A do Windows** devolve a sua imagem.
- **Ir direto ao PIN** tira a imagem que sobe antes do PIN, também no
  Win + L. O Windows pede o administrador. Algumas edições do Windows podem
  ignorar isso: a opção então fica indisponível e diz o motivo.
- Na versão portátil, desligue os dois antes de apagar a pasta do Lunar.

## Vários monitores

- **Win + P** abre o menu de telas: Somente tela do PC, Duplicar,
  Estender ou Somente segunda tela.
- Em Configurações, escolha o monitor da dock, da barra e da ilha, e se
  a dock mostra só as janelas daquele monitor. No arquivo, `0` é o
  monitor principal e `1`, `2`, ... contam os monitores da esquerda para
  a direita: com o principal à esquerda, o segundo monitor é o `2`.
- O Lunar aparece em um monitor só. A barra do Windows continua
  escondida nos outros, então no modo Estender eles ficam sem barra.

## Atalhos de teclado

| Atalho | O que faz |
| --- | --- |
| Windows | Busca (ou menu Iniciar do Lunar) |
| Alt + Tab | Trocar de janela: Shift ou as setas para andar, Delete fecha uma, Esc desiste |
| Win + Tab | Todas as janelas e áreas de trabalho: setas e Enter, ou clique; Delete fecha, e também o X na área de trabalho |
| Win + setas | Encaixar a janela em metade ou um quarto da tela, maximizar, restaurar, minimizar. Arrastar até a borda também funciona |
| Win + V | Histórico da área de transferência |
| Win + R | Executar um programa, pasta, documento ou site; Ctrl + Shift + Enter como administrador |
| Win + X | Menu rápido: ferramentas do Windows, terminal e opções de energia |
| Clique direito na área de trabalho | Menu do Lunar: tamanho e ordem dos ícones, atualizar, colar, novo, configurações. "Mais opções" abre o do Windows |
| Win + W | Widgets |
| Win + P | Modo das telas |
| Win + Esc | Liga ou desliga o Lunar |
| Ctrl + Alt + Shift + Esc | Saída de emergência: restaura a barra do Windows e fecha |
| Ctrl + arrastar arquivo | Conversor de arquivos |
| Tab, Enter nas Configurações | Ir de opção em opção, mudar a atual. Para cima e para baixo trocam a seção |

Os outros atalhos Win + tecla continuam com o Windows.

## Problemas e segurança

- **Algo estranho na tela:** **Ctrl + Alt + Shift + Esc** fecha o Lunar e
  devolve a barra do Windows.
- **Lunar fechado e barra sumida:** rode `lunar-ui.exe --restore-taskbar`.
- **Leitores de tela:** o Narrador e o NVDA leem a dock e as
  Configurações. As outras partes ainda não são descritas.
- **Relatar um problema:** em Configurações, **Relatório de
  diagnóstico…** salva um arquivo de texto na Área de Trabalho com a
  versão do Windows, os monitores, as configurações e o fim dos logs.
- **Privacidade:** o Lunar não envia dados. Ele acessa a internet só
  para o clima (Open-Meteo), as letras (LRCLIB) e a agenda que você
  configurar.
