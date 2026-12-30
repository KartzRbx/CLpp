# Changelog

Todas as mudanças importantes da CL++ ficam aqui. O formato segue o
[Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e as versões seguem
a política de [CONTRIBUTING.md](CONTRIBUTING.md#versões).

## Não lançado

### Novidades
- `sort` aceita uma função que diz quem vem primeiro, e assim ordena qualquer lista: `sort(placar, func(Player a, Player b) -> bool { return a.Points > b.Points })`. Quem empata continua na ordem em que estava.
- Em projetos Cluaupp, criar uma instância aceita `Children = { ... }` e eventos (`Activated = func() { ... }`).
- Em projetos Cluaupp, `link` aceita módulos Luau (`.luau`, `.lua` ou uma pasta com `init.luau`): o editor trata o módulo como `any`.
- `catch (any e)` pega qualquer erro com o valor como foi lançado: o objeto do `report`, ou o texto.
- A máquina por dentro em `@clpp.sys`: `cpuName`, `cpuFrequency`, `cpuUsage` e `coreUsage` (em %), `memory`, `uptime`, `disks`, `network` (velocidade em bytes por segundo), `processes` (com CPU e memória de cada um), `gpus` (temperatura, uso, VRAM, consumo e ventoinha; NVIDIA, AMD e, no Windows, qualquer placa) e `temperatures`. Lê direto do sistema, sem programas nem bibliotecas extras, em Windows e Linux. Aula API: Sys com um monitor de exemplo.
- `@clpp.notify`: `Notify.send(título, mensagem)` mostra o card de notificação no canto da tela; `alert` e `ask` abrem uma janela e esperam o clique; `beep` toca o som do sistema. `CLPP_NOTIFY=print` escreve no terminal em vez de mostrar (testes e servidores). Aula API: Notify.
- Editor em projetos Cluaupp (pasta com `cluaupp.toml`): autocomplete, hover e erros da API da Roblox. Classes, membros, eventos, `Enum.X::Y`, tipos de dados com operadores e serviços, que entram já com o `link @roblox.X`. Fora desses projetos nada muda.
- Em projetos Cluaupp, `wait`, `spawn`, `delay` e `cancel` são funções da linguagem, sem `link`, e `Task` e `Coroutine` já existem em todo arquivo.
- Editor: contratos `.flare` do Cluaupp (remotes com tipo). O arquivo tem cores, autocomplete e erros na linha certa, e `Remotes.BuyItem.` oferece só o que aquele lado pode usar (`Fire` no cliente, `Connect` no servidor). Usar do lado errado, enviar outro tipo ou receber valores demais é erro.
- Um def genérico de outro arquivo pode ser criado com o tipo: `Boxes.Box<number> { Value = 7 }`.

### Correções
- Um número inteiro passado para um parâmetro `float`, ou devolvido por uma função `float`, vira `float`. Antes continuava inteiro, e `x / 2` cortava a parte decimal: `Half(5)` dava `2`, não `2.5`. Vale também para `f16`, `f32` e `f64`.
- Um número inteiro guardado numa coleção de `float` vira `float`: `array<float> fs = { 1, 3 }` seguido de `fs[1] / 2` dava `1`, agora dá `1.5`. Vale para os valores do literal, `push`, `insert`, `fs[0] = 9`, dicionários, coleções dentro de coleções, `optional<float>`, a variável de `for (float k in ...)` e os campos de um enum, no interpretador e no programa compilado.
- Uma função cujo `match` cobre todos os casos de um enum, com `return` em cada um, não precisa mais de um `return` depois dele.
- Editor e `check`: um def acha os membros herdados mesmo quando a base está a muitos arquivos de distância. Antes, a partir do quinto, davam "has no member".
- Comparar um objeto com outro de um def que herda dele (`animal == gato`) não dá mais o erro "is always false".
- Dentro de `while (item != null)`, `item = item.Next` não é mais erro quando `Next` é `optional`.
- `{}` vira um dicionário vazio em todo lugar que espera um dicionário (`seen = {}`, `mapa["a"] = {}`, `Take({})`, `return {}`, `push(lista, {})`, campos `optional`), e não só na declaração. Antes virava um array vazio, tanto no interpretador quanto no programa compilado.

## 0.1.2 - 2026-12-10

### Novidades
- Espera por tempo em `@clpp.tasks`, como o `task.wait` do Luau: `game.Wait(segundos)` pausa só a tarefa que chamou, `game.Delay(nome, segundos, step)` começa uma tarefa mais tarde (`task.delay`) e `game.Loop(step)` roda tudo dormindo só enquanto todas as tarefas esperam, sem gastar CPU. Aula Tasks.
- Tipos de função: `func<parâmetros..., resultado>` (o resultado sempre por último). `func<number, number> MakeAdder(number n)` devolve uma função; `func<void>` não recebe nem devolve nada; `def Cleanup = func<void>` dá nome ao tipo. Os dois checkers conferem chamadas por variável, parâmetro ou campo (quantidade e tipo dos argumentos, tipo do resultado) e se a lambda ou a função passada combina com o tipo. Uma lambda sem `-> tipo` é `func<..., void>`. O `func` simples continua aceitando qualquer função. Aula Lambdas.
- Aulas mais completas: Constants, Operators, Break and Continue, Guard, Command-Line Arguments, Enums, Type Conversion, Methods, Inheritance, Text, Time, JSON, Files, Table Functions e Collection Rules ganharam seções com exemplos (todos rodam no build do site), em inglês e português. Cada módulo da API (Crypto, Random, Encoding, Semver, Net, Regex, Https) tem um exemplo "Na prática".

### Correções
- Autocomplete: dentro do corpo de um `def` a lista vinha vazia (`def Draw {` era confundido com criar um objeto). O auto-import agora procura no projeto inteiro (pasta do `clpp.toml` ou a pasta aberta no VS Code) e liga arquivos de pastas irmãs com o caminho relativo (`../Helps/Kinds.clp`).
- VS Code: a extensão é o formatador padrão dos arquivos `.clp`, mesmo quando a pasta configura outro formatador para todas as linguagens (StyLua, Prettier).
- Site: as páginas de API de Crypto, Random, Encoding, Semver, Net, Https e parte de Regex saíam sem a tabela de funções nem os exemplos (uma descrição com `];` cortava o catálogo).

## 0.1.1 - 2026-12-09

### Novidades
- Novo ícone da CL++: óculos verde limão (`#A3E635`) com um "+" em cada lente, o "++" escondido. Está na extensão (arquivos `.clp`), no site, no README e em `docs/brand/` (SVG colorido, preto, branco e em fundo escuro).
- Discord Rich Presence na extensão do VS Code: com um arquivo `.clp` aberto, o Discord mostra "Jogando CL++" com o ícone, o arquivo e a pasta. Conversa só com o Discord instalado no computador (o socket local dele); configurações `clppDev.discord.*` para esconder o arquivo, a pasta ou o botão do GitHub.
- A extensão agora se chama só "CL++".
- Downloads prontos: cada tag `v*` publica uma release com um zip (`clpp-boot`, `clpp-vm`, compilador e `std/`) e a extensão para Windows, Linux e macOS; o site é publicado pelo GitHub Pages. README novo em inglês e português.
- Aula Data Types: o tipo `any`.
- Testes de tipo: `valor:is<Tipo>` e `valor:isnt<Tipo>` dizem, com o programa rodando, se um valor (variável, campo ou retorno de função) tem o tipo; `|` aceita vários (`x:is<string | number>`). Dentro de `if (forma:is<Circulo>)` (e depois de `guard`) a variável passa a ser do tipo testado. O checker dá erro num teste que nunca pode passar e aviso num que sempre passa. Aula Type Tests.
- `clpp-boot build game.clp --exe`: um executável só (a VM com o bytecode no fim), que roda o programa sem nada instalado. Em projeto, `clpp-boot build --exe` gera `build/<nome>.exe`.
- FFI com structs e callbacks: `extern def Div { i32 Quot; i32 Rem }` é um def organizado como struct C (vai por ponteiro e o que o C escreve volta; como resultado, se couber em 8 bytes de inteiros). `array<i32>` (e outros números) vai como array C e é copiado de volta. Um parâmetro `func<Slot, Slot, i32>` recebe uma função ou lambda do CL++ que o C chama durante a chamada (`qsort`); um erro no callback vira erro da chamada. Funciona no `clpp-boot` e na VM.
- Macros fase 2: `export macro` deixa outro arquivo usar a macro, chamada pelo nome do link (`Tools.clampTo!(hp, 0, 100)`). E `macro Describe(def T) { ... }` com `!derive(Describe)` em cima de um def escreve métodos para ele: `fields!(T, f) { ... }` repete o bloco para cada campo e `nameof!(...)` dá o nome como texto. Os dois parsers também aceitam um `;` sozinho como comando vazio.
- `comptime` agora pode devolver arrays (de números, floats, bools, strings ou outros arrays): `const array<number> SQUARES = comptime { ... }`. O compilador grava o array pronto no bytecode, e ele fica congelado porque todo uso compartilha o mesmo valor.
- Guia para assistentes de IA: `docs/learn/llms.txt` (índice no padrão llms.txt) e `docs/learn/llms-full.txt` (a linguagem numa página, com tabela de erros comuns vindos de C++/TypeScript). Os exemplos do guia rodam em todo `build.py` (`llms_check.py`).
- Macros: `macro swap(name a, name b) { ... }` e `macro twice(expr x) => x * 2`, chamadas com `swap!(x, y)`. Parâmetros `expr`, `name`, `type` e `block` (o bloco pode vir depois do `)`, como em `repeat!(3) { ... }`), variáveis da macro renomeadas a cada expansão (higiene), erros na linha da chamada e hover no editor mostrando o código gerado. Aula Macros (EN e PT).
- O formatador não confunde mais `a < b or c > d` com um tipo genérico.
- Playground no site: `docs/learn/playground.html` roda CL++ no navegador com o próprio interpretador e checador de tipos compilados para WebAssembly (`bootstrap/wasm`). Cada exemplo do tutorial ganhou um botão "Try it"/"Testar", o botão Compartilhar gera um link com o código, e um laço sem fim para depois de 10 s sem travar a página.
- O compilador escrito em CL++ mostra todos os erros de sintaxe de um arquivo de uma vez (até 20), sem a pilha interna do parser, e segue lendo na próxima declaração.
- VM: `value def` com até 3 campos numéricos e padrões constantes (`Vec2`, `Vec3`) fica nos registradores, sem alocar nem passar pelo coletor de ciclos; contas com vetores ficaram cerca de 3x mais rápidas e o tempo cresce de forma linear.
- Atributos acima de funções e métodos: `!deprecated("motivo")` (aviso em cada chamada, riscada no editor), `!mustuse` (aviso quando o resultado é jogado fora) e `!test` (o `clpp-boot test` roda a função com qualquer nome). Aula Attributes.
- `comptime { return 1024 * 512 }`: o compilador roda o bloco e grava só o valor no bytecode (`number`, `float`, `bool`, `string` ou `null`); o `clpp-boot` calcula cada bloco uma vez antes do arquivo rodar. Os dois verificadores recusam variáveis, `@this` e `post` dentro do bloco. Aula Compile-Time Values.
- FFI: `extern "c" i32 abs(i32 x)` chama funções de bibliotecas nativas (C) no `clpp-boot` e na VM, em x86-64 Windows, Linux e macOS. Aula Native Functions.
- Site em português (`docs/learn/pt/`), com botão EN/PT em todas as páginas.
- `clpp-vm --profile` (e `clpp-boot build --profile --run`): instruções e chamadas por função e por tipo de instrução, sem custo quando desligado.
- `clpp-boot build` reaproveita o `.clpb` quando nada mudou (o programa, o que ele linka, o compilador): `up to date`; `--force` compila de novo.
- `clpp-boot --help` lista todos os comandos.
- O parser continua depois de um erro de sintaxe: `clpp-boot check` e o editor mostram todos (até 20).
- Gramática Tree-sitter em `editors/tree-sitter-clpp` (Neovim, Helix, Zed, GitHub).
- `CONTRIBUTING.md`, este `CHANGELOG.md` e a política de versões.
- `@clpp.tasks`: tarefas cooperativas (`Scheduler`, um tick por vez, `Sleep`, `Stop`) e `Channel<T>` para lógica de jogo.
- `typeof(variável)` e `typeof(variável.Campo)` como tipo, também em aliases (`def Vidas = typeof(vidas)`).
- `clpp-boot doc`: páginas HTML do que cada módulo exporta, com os doc comments.
- `clpp-boot build` e `clpp-boot run` sem arquivo compilam o projeto do `clpp.toml`.
- `!style` no cabeçalho do arquivo: convenções de nomes viram avisos no `clpp-boot` e no editor.
- Pacotes: `clpp.toml`, `clpp-boot install`, `clpp.lock` e links `pkg:nome/arquivo.clp`.
- Verificador de tipos escrito em CL++ (`src/checker/`), comparado com o de Rust por `clpp-boot selfcheck`.
- `defer`, iteradores (`Items()`), enums com dados, operadores em defs, value defs.
- Biblioteca em CL++: `@clpp.vec` (Vec2/3/4) e `@clpp.collections` (Set, Queue, Stack, SortedMap).
- Testes: `assert`, `assertEqual` e `clpp-boot test`.
- Ferramentas: REPL, depurador (DAP), formatador, renomear, referências, ajuda de assinatura, inlay hints.
- Gramática de referência em `docs/reference/grammar.md`; site de documentação com tema escuro.

### Quebras
- Palavras-chave (`defer`, `link`, `auto`...) não podem mais ser nomes, também no parser em Rust.
- Um `link` sem `as` usa o nome `!as` do arquivo linkado (antes era sempre o nome do arquivo).

### Desempenho
- VM de 1,6x a 2,6x mais rápida nos benchmarks: atalhos para números, chamadas sem lista de argumentos, builtins de laço e `match`, tabela de operadores e molde de valores padrão por def.
- Dicionários com índice de hash nos dois motores: busca, troca e `remove` deixam de percorrer todas as chaves (5.000 chaves: 1,55 s → 0,06 s na VM).
- Interpretador de 1,2x a 2,2x mais rápido nos benchmarks: hash rápido para variáveis e atribuição sem alocar.
- Compilador em CL++ compilando a si mesmo: 16,4 s → 1,8 s na VM e 20 s → 8,3 s no interpretador (índice e tamanho de texto sem varrer a string, lexer que só testa os símbolos com o primeiro caractere certo, parser que não olha até o fim do arquivo a cada `<`).

### Correções
- `NaN <= x` e `NaN >= x` davam `true`; agora dão `false`, no interpretador e na VM.
- O tipo dos itens de `Items()` que devolve valores de enum vem do arquivo do def.

## 0.1.0 - 2026-11-13

Primeira versão pública.

- Interpretador (`clpp-boot`), compilador de bytecode escrito em CL++ e VM de registradores (`clpp-vm`).
- Auto-hospedagem: o compilador se compila em 3 estágios idênticos.
- Verificador de tipos estático, `match`, lambdas, genéricos, tipos opcionais, template strings, herança.
- Módulos `@clpp.math`, `text`, `table`, `fs`, `time`, `json`.
- Servidor de linguagem e extensão do VS Code (`.vsix` por plataforma).
- Tutorial em `docs/learn/` e benchmarks.

