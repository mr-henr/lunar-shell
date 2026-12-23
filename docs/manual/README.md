# User manual · Manual do usuário

[English](#english) · [Português (Brasil)](#português-brasil)

## English

[`Lunar-Shell-Manual-do-Usuario.pdf`](Lunar-Shell-Manual-do-Usuario.pdf) is
the user manual, written in Brazilian Portuguese. It covers installing
Lunar, every surface (dock, top bar, dynamic island, notifications, control
center, launcher, Start menu, widgets, converter, live wallpaper), the
settings window, `config.toml`, customization recipes, keyboard shortcuts
and troubleshooting, with screenshots, diagrams and step-by-step examples.

### Layout

```text
docs/manual/
  Lunar-Shell-Manual-do-Usuario.pdf   the built manual (committed)
  build.py                            builds the PDF
  source/
    cover.html                        cover page
    parts/NN.html                     chapters, in order
    style.css                         print layout (A4, headers, components)
    img/                              screenshots and composed images
```

Each chapter is a `<section class="chapter" data-n="N">` with a
`<div class="chap-head">` holding its `<h1>`. Every `<h1>` and `<h2>` goes
into the table of contents and the PDF bookmarks on its own, with its page
number. Reusable blocks are defined in `style.css`: `.callout` (`tip`,
`note`, `warn`, `example`), `.steps`, `.cards`, `.where` (a settings path),
`.kbd`, `.diagram` (inline SVG) and `.anat` (an image with numbered pins).

### Building

Requirements: Google Chrome, Chromium or Microsoft Edge, Python 3.10 or newer
and PyMuPDF.

```powershell
pip install pymupdf
python docs/manual/build.py            # or: --chrome "C:\path\to\chrome.exe"
```

The script prints the page twice (the first pass finds the page of each
heading), then adds bookmarks and metadata, and writes the PDF next to it.

### Keeping it current

When a pull request changes something users see, update the matching
chapter in `source/parts`, refresh any screenshot that no longer matches in
`source/img`, rebuild the PDF and commit both. Screenshots come from the
smoke run of the CI workflow; crop them to the surface being shown.

## Português (Brasil)

[`Lunar-Shell-Manual-do-Usuario.pdf`](Lunar-Shell-Manual-do-Usuario.pdf) é o
manual do usuário. Ele explica a instalação, cada parte do Lunar (dock, barra
superior, ilha dinâmica, notificações, central de controle, launcher, menu
Iniciar, widgets, conversor, papel de parede animado), a janela de
configurações, o `config.toml`, receitas de personalização, atalhos e
solução de problemas, com capturas de tela, diagramas e exemplos passo a
passo.

### Estrutura

- `build.py` gera o PDF.
- `source/cover.html` é a capa; `source/parts/NN.html` são os capítulos, em
  ordem; `source/style.css` é o layout de impressão; `source/img/` guarda as
  imagens.

Cada `<h1>` e `<h2>` entra sozinho no sumário e nos marcadores do PDF, com o
número da página.

### Gerar o PDF

É preciso ter o Google Chrome, o Chromium ou o Microsoft Edge, o Python 3.10
ou mais novo e o PyMuPDF.

```powershell
pip install pymupdf
python docs/manual/build.py            # ou: --chrome "C:\caminho\chrome.exe"
```

### Manter atualizado

Quando um pull request muda algo que o usuário vê, atualize o capítulo
correspondente em `source/parts`, troque as capturas que ficaram
desatualizadas em `source/img`, gere o PDF de novo e envie os dois no
commit.
