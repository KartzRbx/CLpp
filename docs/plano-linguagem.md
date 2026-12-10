# Plano: completar a linguagem CL++

Ordem de execução do que falta, escrita em 02/12/2026. A engine de jogos fica
para depois (`docs/plano-jogos.md`).

## Regras de toda etapa (definição de pronto)

Uma etapa só está pronta quando cumpre todos os itens:

1. Funciona igual no **interpretador** e na **VM**, comprovado por um teste golden (`tests/golden/*.clp` + `.out`).
2. O **verificador** (`bootstrap/runtime/types.rs` / `analysis.rs`) aceita o uso correto e rejeita o errado. Os erros entram em `tests/typecheck/errors.fail.clp` com `<< expect:`.
3. O **compilador em CL++** (`src/parser`, `src/codegen`) entende a sintaxe nova, e o `clpp-boot bootstrap` continua dando **3 estágios idênticos**.
4. O **editor** cobre a sintaxe nova: autocompletar, hover e cores (`editors/vscode/syntaxes/clpp.tmLanguage.json`).
5. A **documentação** traz uma aula com exemplos executáveis em `docs/learn/lessons*.py`, e o `python docs/learn/build.py --check` passa. ROADMAP atualizado.
6. A **suíte completa** passa: `cargo test`, `clpp-boot test tests`, `clpp-boot golden`, `check --expect`, `bootstrap`, o site e a extensão.

Comando de build (Windows, sem MSVC): `cargo +stable-x86_64-pc-windows-gnu build --release --manifest-path bootstrap/Cargo.toml`.
Se o `clpp-boot.exe` estiver travado pelo VS Code, renomear antes de compilar.

## Etapas, em ordem

> Progresso: etapas 1 a 14 prontas e verificadas (02 e 03/12). Verificações: golden
> `operators`, `value_defs`, `vectors`, `defer`, `iterators`, `enum_data`,
> `collections` e `asserts` iguais no interpretador e na VM, 85 erros esperados,
> bootstrap idêntico, 99 páginas do site, testes do LSP, do REPL, do depurador e da extensão; `selfcheck` com 86 de 86, pacotes com git e pasta, QA e benchmarks.

### 1. Operadores em defs — FEITO (02/12)
- Sintaxe: `Vec2 operator +(Vec2 o) { ... }` para `+ - * / % == <`, e `operator -()` para o menos unário.
- Nomes internos: `__add __sub __mul __div __mod __eq __lt __neg`.
- Derivados: `!=` = não `==`, `>` = `b < a`, `<=` = não `b < a`, `>=` = não `a < b`.
- **Interpretador:** método `operate` antes de `binary()`, usado também por `+=`.
- **VM:** em `Ins::Bin`/`Unary` com objeto, chamar o método e marcar o frame para inverter o resultado no retorno, se for operador derivado.
- **Verificador:** o tipo do resultado é o retorno do método; um operador inexistente é erro.
- **Autocompletar:** esconder os nomes `__*`.

### 2. `value def` — FEITO (02/12)
- `value def Vec2 { float X  float Y }`: imutável. Atribuir a um campo é erro, inclusive dentro dos métodos (o verificador pega; o interpretador também, em tempo de execução).
- `==` compara pelo conteúdo, campo a campo (`values_equal` no interpretador; na VM, a diretiva `.value Nome` no bytecode e `equal` com o programa).
- Parser Rust: prefixo como `abstract`/`final`. CL++: `Node.IsValue`, e o codegen emite `.value`.
- Exemplo de referência: `Vec2` com operadores e `Length()`.

### 3. `@clpp.vec` — FEITO (02/12)
- Feito em CL++: `std/vec.clp`. O `clpp-boot` acha a pasta `std/` subindo a partir do executável, ou pela variável `CLPP_STD` (que ele define para o compilador em CL++). `stdlib::std_file` resolve o link; o codegen usa `StdFile`.
- `Vec2`, `Vec3`, `Vec4` como `value def` com operadores, mais `dot`, `cross`, `length`, `normalize`, `lerp` e `distance`.
- Pode ser escrito em CL++, como biblioteca padrão linkável.

### 4. `defer` — FEITO (02/12)
- Decisão: por **bloco** (como Swift), não só por função; no corpo da função dá no mesmo. Em laço, roda a cada volta. Erro dentro do defer substitui o anterior (como `finally`).
- Codegen: depois de cada `defer`, o resto do bloco fica num TRY; o corpo é compilado inline no fim do bloco, no handler (e relança o erro) e antes de cada return/break/continue, com os escopos de onde foi escrito (`Pending.Scopes`).
- `defer <instrução ou bloco>` roda ao sair da função, em ordem inversa: no `return`, no fim e em erro.
- **Interpretador:** lista de defers por frame. **VM/codegen:** o corpo dentro de um TRY interno; cada `return` passa pelo bloco de defers.

### 5. Iteradores — FEITO (02/12)
- Codegen: em vez de depender do tipo, testa em tempo de execução com o builtin `__isobject` e, se for objeto, faz `CALLM Items` antes do `ITERLIST` (um teste por laço, não por volta).
- Um `for (T x in obj)` em que `obj` é um def com o método `array<T> Items()` itera o retorno.
- **Interpretador:** chama o método. **Codegen:** quando o tipo é um def conhecido, emite `CALLM Items` antes do `ITERLIST`.

### 6. Enums com dados — FEITO (02/12)
- VM sem instrução nova: builtins `__enumfields` (cria com campos), `__samevariant` (mesmo enum e variante) e `__field` (lê um campo). `Shape::Circle` sozinho no match casa com qualquer Circle. Campos só se leem pelo `match` (sem `s.r`).
- `enum class Shape { Circle(float r), Rect(float w, float h), Point }`, com criação `Shape::Circle(2.0)`.
- `match` com ligação: `Shape::Circle(r) => ...`.
- Os runtimes Rust já têm `Value::Enum(e, i, campos)`; faltam o verificador (aridade, tipos, exaustividade) e o parser e codegen em CL++.

### 7. Coleções — FEITO (02/12)
- `std/collections.clp`, registrado em `STD_MODULES`. Documentado como aula (`collections.html`) com a referência de cada tipo; a referência da API gerada (`api_reference.py`) só cobre os módulos nativos em Rust.
- Achado para a etapa 14: um campo cujo tipo é um def começa `null` e o verificador não avisa ao chamar um método nele.
- `@clpp.collections`: `Set`, `Queue`, `Stack` e `SortedMap` como defs genéricos em CL++, documentados na referência da API.

### 8. Testes de primeira classe — FEITO (02/12)
- `assert(cond, msg)` e `assertEqual(atual, esperado)`; a mensagem vem de `stdlib::assert_equal_message`, igual nos dois runtimes. `clpp-boot test [pasta|arquivo] [nome]`; arquivo sem `Test*` continua sendo um teste só. Exemplo: `tests/language/test_functions.clp`.
- `assert(condição, mensagem)` como built-in.
- `clpp-boot test` descobre funções `Test*` e mostra um diff de esperado × obtido.

### 9. Editor — FEITO (02/12)
- `bootstrap/runtime/lsp_more.rs` (referências, renomear, assinatura, quick fixes, inlay hints) e os providers em `editors/vscode/extension.js`. Corrigido também: o auto-import não aplicava o `additionalTextEdits` no VS Code. O `.vsix` leva a pasta `std/` e foi reinstalado.
- Renomear símbolo, achar referências, ajuda de assinatura, *quick fixes* a partir dos "did you mean" e *inlay hints* de `auto`.

### 10. REPL — FEITO (02/12)
- `bootstrap/runtime/repl.rs` + `Interp::repl_session`/`repl_run`: um módulo para a sessão inteira; o verificador roda sobre a sessão + a entrada nova (só os erros da entrada contam). Comando na extensão: CL++: Open REPL.
- `clpp-boot repl`: avalia linha a linha e guarda o estado.

### 11. Depurador (DAP) — FEITO (02/12)
- `bootstrap/runtime/dap.rs`: o interpretador chama o `Hook` antes de cada instrução; parado, o próprio gancho lê os pedidos do editor. Saída do programa vira evento `output` (`stdlib::redirect_output`). Variáveis só do frame parado (os de baixo mostram nome e linha). Sem "pause" enquanto roda.
- `clpp-boot debug`: breakpoints, passo a passo e variáveis, sobre o interpretador. Extensão: configuração de launch.

### 12. Verificador em CL++ — FEITO (02/12): 86 de 86
- `src/checker/check.clp` acha todos os 86 erros que o verificador Rust acha em `tests/typecheck/errors.fail.clp`, com 0 errados em `tests/`, `src/` e `std/`.
- Teste de equivalência na suíte: `clpp-boot selfcheck tests/typecheck/errors.fail.clp --all` (todos achados, nenhum errado) e `clpp-boot selfcheck tests`, `src` e `std` (nenhum errado).
- Regras:
  - `jumps.clp`: break/continue fora de laço, saltos para fora de `defer`.
  - `structure.clp`: herdar de `final def`, padrões de `match` com campos, função que chega ao fim sem retornar.
  - `names.clp`: nomes não definidos (com escopos), global usado antes da sua linha.
  - `typenames.clp`: tipo desconhecido, "não é um tipo", módulo desconhecido, tipo que o módulo não tem / não exporta.
  - `typing.clp`: inferência conservadora (escalares, defs, enums, arrays, dicionários, `func`, `optional` com estreitamento, genéricos, apelidos, arquivos ligados, nativos) com declarações, atribuições, retornos, condições, operadores (inclusive `operator` de defs), chamadas, built-ins, membros, `!private`, `abstract`, `value def`, padrões de campos, variantes, `match`, índices, `for-in` e literais decimais em tipos inteiros.
  - `linked.clp`: lê os arquivos do `link`, a pasta `std/` e as assinaturas nativas de `std/natives.txt` (gerado por `clpp-boot signatures`; um teste Rust garante que está em dia).
- Fora do escopo desta etapa: avisos (código inalcançável, divisão inteira em float...) não são comparados; o compilador ainda usa o verificador Rust (`clpp-boot build`), trocar é uma decisão à parte.
- Achado e corrigido (03/12): o parser Rust aceitava palavras-chave como nomes (`bool defer`, `Ast.Node link`, `bool auto`); agora recusa as mesmas do lexer em CL++ (`NAME_KEYWORDS` em `parse.rs`, teste `name_tests`).

### 13. Pacotes — FEITO (02/12)
- `clpp.toml` com `[dependencies.nome]` (`git` + `rev` opcional, ou `path`), `clpp-boot install` (clona em `clpp_packages/nome/`, grava `clpp_packages/nome.path` para pasta local, escreve `clpp.lock`) e `link "pkg:nome/arquivo.clp"`, resolvido a partir do `clpp.toml` mais próximo acima do arquivo.
- Mesma regra em `bootstrap/runtime/packages.rs` (interpretador, verificador Rust, LSP), no codegen em CL++ (`PackageFile`) e no verificador em CL++ (`linked.clp`).
- Testes: `packages::tests` (repositório git local com tag + pasta), golden `packages.clp` com o projeto `tests/golden/clpp.toml` (a dependência `geometry` é a pasta `lib/geometry`). Aula "Packages".

### 14. Fechamento — FEITO (03/12)
- Especificação: `docs/reference/grammar.md` (gramática EBNF, precedência, palavras reservadas).
- Benchmarks novos `operators` e `iterators`; `python benchmarks/run.py` com interpretador e VM concordando nos 8; `results.json` atualizado. O de iteradores achou e corrigiu um bug do verificador (tipo do item de `Items()`).
- QA: `tests/golden/qa_arena.clp` usa tudo do plano num programa só. Parsers alinhados (palavras-chave não são nomes).
- Site: tema escuro com azul, arquivos ligados dos exemplos agora aparecem na página, referência completa dos comandos. Publicar o site exige `git push` (não feito).

## Fase 2 (escrita em 04/12): o que vem depois das 14 etapas

Mesma "definição de pronto" de antes. Em ordem:

### 15. `!style` de verdade — FEITO (04/12)
- `parse.rs` guarda os pares em `Program.styles` (com os erros do parser em CL++ para alvo/convenção desconhecidos ou repetidos); `analysis.rs` (`style_warnings`, `matches_convention`) dá os avisos para funções, métodos, variáveis (globais, locais, de laço, dentro de lambdas) e parâmetros. Teste `style_tests`.
- O `clpp-boot check` e o editor dão os avisos de nome do `!style` (hoje só o verificador de nomes em CL++ lê a linha). Mesma mensagem: `naming style warning: functions name 'GetValue' should use camelCase`.

### 16. Build de projeto — FEITO (04/12)
- `packages::project` lê `name` e `entry`; `main.rs` (`project_build`) faz `build` sem arquivo e `run`. Teste `project_name_and_entry`; aulas Packages e Compile and Run.
- `clpp-boot build` sem arquivo, numa pasta com `clpp.toml`: compila o `entry` do `[package]` (padrão `main.clp`) para `build/<nome>.clpb`; `clpp-boot run` compila e roda. Erro claro sem `clpp.toml`.

### 17. Gerador de documentação — FEITO (04/12)
- `bootstrap/runtime/doc.rs`: `clpp-boot doc [arquivo|pasta] [-o saída]` usa o índice do verificador (assinaturas, `export`, tags `<<{ }>>`); membros públicos dos defs, operadores escritos como `operator +`. Teste `doc::tests`.
- `clpp-boot doc <arquivo|pasta>`: uma página HTML por módulo com o que é exportado (assinaturas, `<<{ !desc ... }>>`, campos e métodos dos defs), no mesmo estilo do site.

### 18. Tipos estruturais no verificador — FEITO (04/12)
- `def X = A & { F: T }` e `typeof(...)` passam a valer como tipos (hoje só são lidos).
- `typeof(variável)` e `typeof(variável.Campo...)` valem como tipo em declarações, parâmetros e aliases (`def Vidas = typeof(vidas)`), nos dois verificadores e nos dois parsers; em tempo de execução é `auto`. Interseções já eram checadas como interfaces. Golden `typeof`, casos em `errors.fail.clp`, aula typeof; hover mostra `typeof(...)`.

### 19. Concorrência — FEITO (04/12)
- Tarefas e canais (`spawn`, `Channel<T>`) para lógica de jogo, cooperativos, iguais no interpretador e na VM.
- `std/tasks.clp` (`link @clpp.tasks`): `Scheduler` com `Spawn(nome, func () -> bool)`, `Tick`, `Run(limite)`, `Sleep`, `Stop`, `Has`, `Count`; `Channel<T>` com `Send`, `HasValue`, `Receive`, `ReceiveAll`. Escrito em CL++, então interpretador e VM rodam o mesmo código. Golden `tasks`, casos em `errors.fail.clp`, aula Tasks. Sem threads: uma tarefa que não retorna trava as outras.

### 20. Desempenho da VM — FEITO (04/12)
- Opcodes tipados para aritmética de números, `array<T>` contíguo, despacho mais rápido; medir com `benchmarks/run.py`.
- Feito sem mudar o formato do bytecode (o bootstrap continua idêntico): atalho para aritmética/comparação entre inteiros ou floats; `CALL` e `CALLM` copiam argumentos direto dos registradores; `push`, `len`, `__isobject`, `__samevariant`, `__field` respondidos sem lista; `CONV number` sem conversão; campos de enum compartilhados (`Rc<[Value]>`); tabela de operadores por def; `__defaults` só de constantes vira um molde copiado. Medido (VM, antes → depois): arrays 0,195 → 0,122 s, fib 0,095 → 0,052, iteradores 0,459 → 0,175, loops 0,709 → 0,418, objetos 0,183 → 0,109, operadores 0,664 → 0,294. Golden `vm_fast_paths`.
- O `array<T>` já é um `Vec` contíguo; opcodes tipados de verdade exigiriam que o compilador soubesse os tipos (fica para depois, se precisar).
- QA: `NaN <= x` e `NaN >= x` davam `true` nos dois motores; agora `false`.
- Rodada "otimiza tudo que pesa" (04/12): o compilador em CL++ compilando a si mesmo caiu de 16,4 s para 1,8 s na VM e de 20 s para 8,3 s no interpretador. Causas: a VM fazia `is_ascii` na string inteira a cada índice e `len` (agora guarda o formato das strings grandes e reaproveita strings de 1 caractere); o lexer testava as 60 regras de símbolo (agora agrupa pelo primeiro caractere); a lookahead de genéricos do parser varria até o fim do arquivo. Dicionários ganharam índice de hash (`runtime/dict.rs`, a partir de 16 chaves) nos dois motores; o interpretador usa FxHash nas variáveis. Golden `big_dicts`.

### 21. Parser tolerante a erros e Tree-sitter — FEITO (04/12)
- O parser continua depois do primeiro erro (vários erros de sintaxe de uma vez); gramática Tree-sitter para Neovim, Zed e GitHub.
- `parse.rs`: `parse_all` guarda o erro e pula para o próximo comando (até 20 erros); `clpp-boot check` e o editor mostram todos. Testes `parse::recovery_tests`. FEITO depois (07/12): o compilador em CL++ também lista todos os erros de sintaxe (`Parsing.ParseAll`, `Module.Errors`, `Recover` pula para a próxima linha que começa uma declaração; até 20); `Parse` continua parando no primeiro para quem já o usa; o driver `src/clpp.clp` mostra cada erro e sai com 1.
- `editors/tree-sitter-clpp`: `grammar.js`, parser gerado em `src/`, `queries/highlights.scm`, corpus e teste de cores; os 90 `.clp` válidos do repositório são lidos sem `ERROR`. Aula Editor Productivity explica Neovim e Helix.

### 22. Projeto — FEITO (04/12)
- `CONTRIBUTING.md`, `CHANGELOG.md` e política de versões.
- `CONTRIBUTING.md` (ciclo de uma mudança, definição de pronto, estilo, política de versões semver 0.x) e `CHANGELOG.md` (0.1.0 e tudo o que veio depois, em "Não lançado").

### Depois da fase 2 (04/12): o que estava "planned" no ROADMAP
- FEITO: profiler (`clpp-vm --profile`, `execute::<PROFILE>` compilado duas vezes para não custar nada desligado) e cache incremental do build (hash do programa, dos links, do compilador e da std; carimbo em `%TEMP%/clpp-build`, nada no projeto).
- FEITO: FFI (`extern "c" i32 abs(i32 x)`). `runtime/ffi.rs` comum aos dois runtimes: tipos C, `LoadLibraryW`/`dlopen`, chamada em asm x86-64 (Win64 e System V, até 16 argumentos, variádicas). Interpretador: `FnDecl.ext`; VM: instrução `FFI rA "lib" "nome" "assinatura" rB n`; compilador em CL++: `Node.Extern`, parser e codegen; verificador (Rust e CL++) rejeita tipos que não são C. Golden `ffi`, aula Native Functions (EN e PT), Tree-sitter e TextMate.
- FEITO: `comptime { ... }`. Rust: `ExprKind::Comptime(FnDecl)`; o interpretador calcula cada bloco antes do código do módulo (cache por bloco); verificador recusa variáveis em volta, globais, `@this`, `post`/`warn`/`report`/`args` (mesmas mensagens no `names.clp`). Compilador em CL++: `NodeKind::ComptimeExpression`, o bloco vira a função `comptimeN`; no fim do `Generate`, `RunComptimes` monta o programa sem `__main`, chama `Sys.comptime` (roda numa VM dentro do compilador, `vm::comptime_value`) e troca o corpo da função por `LOADx r0 valor; RET r0`. Resultado só `number`/`float`/`bool`/`string`/`null`. Golden `comptime`, aula Compile-Time Values (EN e PT), Tree-sitter, TextMate e snippet.
- FEITO: atributos `!deprecated("motivo")`, `!mustuse`, `!test` acima de funções e métodos (mesma marca `!` de `!as` e `!private`). Rust: `FnDecl.attrs`, `parse.rs` (`attributes`, `unused_attributes`), viram doc tags do símbolo; `types.rs::call_sym` avisa (deprecated e mustuse, este quando a chamada é um comando); `check_function` dá erro para `!mustuse` em void, `!test` em método ou com parâmetros (mesmas mensagens no `structure.clp`); `run_test_functions` roda `!test`; o LSP marca deprecated com a tag 2 (riscado). CL++: `Node.Attributes`, `ParseAttributes`/`UnusedAttributes`. Golden `attributes`, aula Attributes (EN e PT), Tree-sitter, TextMate, snippets.
- FEITO: value defs sem alocação na VM. `Value::Inline(def, [u64; 3])` (o `Value` continua com 32 bytes, teste `a_value_stays_32_bytes`): no carregamento, `inline_shape` escolhe os value defs sem base nem herdeiros, com até 3 campos tipados como número e `__defaults` constante; `NEW` copia o molde, `CALLM __defaults` vira nada, `SETF` grava no próprio registrador (só durante a construção), `GETF`, métodos, operadores, `==`, `__isobject`, `__isa`, tipos e `report` tratam como objeto. Benchmark de 2M passos com `Vec2`: 23,8 s para 8,1 s (antes crescia mais que linear por causa do coletor). Golden `inline_values`.
- FEITO: compilador em CL++ com vários erros de sintaxe de uma vez (ver etapa 21). Testes em `tests/parser/core.clp`.
- FEITO: playground em WebAssembly. `bootstrap/wasm` é um `cdylib` que inclui os módulos de `runtime/` com `#[path]` (alvo `wasm32-unknown-unknown`, pilha de 32 MB em `wasm/.cargo/config.toml`); exporta `clpp_alloc`/`clpp_run(ptr, len, check)` e importa `clpp_write`, `clpp_now` e `clpp_exit`. Em `stdlib.rs`: arquivos virtuais (`set_virtual_files`, `read_file`, `write_file`, `canonical_path`; `std_dir` vira `/std` com os `.clp` da std embutidos) usados por `interp::load_module`, `render_error`, `analysis` e `Fs`; relógio por `now_millis` (no navegador `Date.now()`), `Time.sleep` espera no relógio, `Env` num mapa, `Process.pid`/`cwd`, `Sys.tempDir`/`os` com valores fixos. `MAX_CALL_DEPTH` é 250 no WASM (a pilha do motor JS aguenta uns 350 níveis do interpretador; antes disso vira erro CL++). Página: aula Playground (EN e PT), `playground.js` roda num Web Worker (instância nova por execução, para em 10 s), `clpp-wasm.js` guarda o wasm em base64 (funciona também em file:// quando o navegador permite worker); botão "Try it" em todo exemplo de um arquivo. 312 dos 317 exemplos sem erro dão a mesma saída que no `clpp-boot` (FFI e `Process.run` não existem no navegador; `Math.exp` difere no último bit).
- FEITO: macros (fase 1). Expansão sobre os tokens, antes do parser, nos dois lados: `bootstrap/runtime/macros.rs` (chamado no começo de `parse::parse_all`) e `src/parser/macros.clp` (no começo de `Parsing.ParseAll`; os tokens mudam no próprio array e o texto dos tokens novos é anexado ao fim do source, porque o token em CL++ não tem texto próprio). Declaração `macro nome(tipo p, ...) { corpo }` ou `=> expressão` (até o fim da linha ou dos parênteses), tipos `expr` (entra entre parênteses), `name` (um identificador), `type`, `block` (balanceado; o último pode vir depois do `)`). Higiene: nomes declarados no corpo (`Tipo x =`, `auto x in`, `func(T x)`, `catch (x)`) viram `x__N`; nomes vindos da chamada nunca. Os tokens expandidos ficam na posição da chamada; onde o corpo quebrava linha entra um `;` (o parser separa comandos por linha). Limite de 64 níveis. Erros: tipo de parâmetro desconhecido, número de argumentos, tipo do argumento, macro desconhecida, recursão, `export macro` (ainda não), template string no corpo (ainda não), macro dentro de macro. LSP: hover mostra a assinatura e a expansão da chamada, F12 vai para a `macro` (`macros::hover`). Tree-sitter (`macro_declaration`, `macro_call`, corpo de if/while/for pode ser um nome dentro da macro), TextMate, snippets `macro` e `macro=>`. Testes: `macros::tests` (Rust), `TestMacrosExpandBeforeParsing`/`TestWrongMacroCallsAreErrors` (CL++), golden `macros`, aula Macros (EN e PT). Junto: o formatador deixou de ver `a < b or c > d` como genérico e não separa `swap!(`.
- FEITO: arrays no `comptime`. `vm::comptime_load` gera `NEWARR rN rN 0`, o item no registrador N+1, `CALLB rN+1 push rN 2` e no fim `CALLB rN+1 freeze rN 1` (um registrador por nível de aninhamento; o `RunComptimes` conta o maior registrador usado para o cabeçalho da função). No interpretador o array (e os de dentro) é congelado antes de ir para o cache. Dicionários e objetos continuam erro. Golden `comptime`, `comptime_tests`, aula Compile-Time Values (EN e PT).
- FEITO: macros fase 2. `export macro` (o `Macro` guarda `exported`); quem linka chama `Alias.nome!(...)`. O arquivo linkado só é lido se o alias aparece numa chamada qualificada ou num `!derive(Alias.X)`; as chamadas entre macros do próprio arquivo viram o token único `Alias.nome` (que nenhum texto produz, então as não exportadas continuam privadas). Rust: `macros::in_dir` diz a pasta dos `link` relativos (análise, LSP, fmt); sem ela vale a pasta do arquivo, se for um caminho. CL++: `Macros.ExpandFile(path, ...)` e `Parsing.ParseAllFile`/`ParseFile` (usados por `clpp.clp`, `check.clp`, `linked.clp` e o codegen); o source do arquivo linkado é anexado ao `@Source` e os tokens deslocados. `!derive(A, B.C)` acima de um def (pode ter `export`/`value`/`final`/`abstract`/atributos no meio): o corpo de cada `macro X(def T)` entra no fim do def, depois de um `;`, com `T` = nome do def, `fields!(T, f) { }` repetido por campo (campos = nomes que o corpo do def declara no nível de cima, sem `(` depois) e `nameof!(T)`/`nameof!(f)` como string. Erros: `def` junto com outro parâmetro, `def` com `=>`, `!derive` sem def, macro de `!derive` sem `def`, chamar macro `def` com `!`, macro não exportada, `fields!`/`nameof!` fora de macro `def`. Os parsers aceitam `;` sozinho (comando vazio) no topo e em blocos. Testes: `macros::tests` (derive, erros, export), `TestDeriveWritesMembersFromTheFields`, `TestExportedMacrosAreCalledThroughTheLink`, golden `macros_derive` (+ `lib/derives.clp`), Tree-sitter (`qualified_macro`, `derived_macro`, `export macro`), TextMate, snippet `macrodef`.
- FEITO: testes de tipo `x:is<T>` / `x:isnt<A | B>`. Sintaxe pós-fixa, sem espaços em volta do `:` (o `:` do ternário tem espaços). Rust: `ExprKind::Is(valor, tipos, negado)`; interpretador `value_is`; VM `__is`/`__isnt` com o texto dos tipos (`"string|Mod$Hero|array<u8>"`, `value_is` em `vm.rs`); checker `is_verdict` (NEVER/MAYBE/ALWAYS: nunca = erro, sempre = aviso só para números e bool, que não são null) e estreitamento em `narrowed`/`narrowed_when_false` com um tipo. CL++: `NodeKind::IsExpression` (Name "is"/"isnt", TypeName "A|B"), `RuntimeType` no codegen, `IsVerdict`/`TypeKind`/`NarrowedTo` em `typing.clp`, tipos conferidos em `typenames.clp`. Testes: golden `is_types`, `errors.fail.clp`, Tree-sitter (`type_test`), TextMate, aula Type Tests (EN e PT).
- FEITO: executável standalone. `clpp-boot build x.clp --exe` copia o `clpp-vm` e põe no fim o bytecode, o tamanho (u64 little endian) e a marca `CLPPEXE1` (`make_executable` em `main.rs`); o `clpp-vm` procura essa marca no próprio arquivo ao iniciar (`vm::embedded_bytecode`, lê só o fim) e, se achar, roda o bytecode com todos os argumentos (`run_text_with`). `--exe --run` roda o executável. Teste `exe_tests`, aula Compile and Run (EN e PT). LLVM fica como pesquisa (motivo no ROADMAP: segundo backend para manter igual à VM, dependência grande, build por sistema; o executável já resolve a distribuição).
- FEITO: tipos de função `func<P..., R>` (resultado por último). Rust: `TypeName::render` mantém os argumentos de `func`; `looks_like_decl` aceita `func<...> nome`; no checker, lambda e função com nome têm tipo `func<...>` (`func_type`), e `call_func_value` confere chamadas por variável global/local, campo ou resultado de chamada. CL++: `ParseTypeName` devolve `func<a,b>` (e ainda guarda `@Callback` para C); `typing.clp` tem `FuncParts`, `FunctionValue` e `FuncCall`. `func` sem argumentos continua sem conferência. Testes: golden `typed_funcs`, `errors.fail.clp` (selfcheck 120 de 120), aula Lambdas (EN e PT).
- FEITO: structs e callbacks na FFI. `ffi.rs`: `CParam` (`Plain`, `Array`, `Struct(Layout)`, `Callback(CallbackType)`), `CValue` (com `List`), `Layout::new` calcula os offsets como o C (`fits_register`: 1/2/4/8 bytes sem float). Assinatura em texto no bytecode: `[i32` array, `{Nome:i32,f64}` struct, `(i32:{Slot:i32},u8)` callback (resultado, depois parâmetros). Arrays e structs vão em buffers `u64` e voltam depois da chamada (array congelado não muda). Callbacks: 8 trampolins `extern "C" fn(u64 x6) -> u64` com slots thread-local; o erro do callback fica em `PENDING`, o C recebe 0 e a chamada falha depois. Interpretador: `call_extern`/`run_callback` (ponteiro cru para o `Interp`, o callback só roda durante a chamada). VM: `call_extern`, `run_callback` e `call_sync` (roda um closure até voltar usando `stop_depth` em `do_return`; um `try` dentro do callback ainda pega). Parsers: `extern def` (vira final) e o tipo `func<...>` (o tipo é `func`; no CL++ os tipos C vão para `Parameter.Extern` como `Slot;Slot;i32`). Checkers (iguais): parâmetro/resultado/parâmetro de callback/resultado de callback, campos de extern def só números, extern def sem base. Testes: `ffi::tests` (memcpy de struct e de f64, div, qsort com callback, erro no callback), golden `ffi_structs`, `errors.fail.clp`, Tree-sitter, snippet `externdef`, aula Native Functions (EN e PT).

## Fase 3 (escrita em 10/12): a CL++ enxerga e controla a máquina

Pedido do usuário para o projeto CPU_Manager. A linguagem dá as peças; o app
monta o produto. Ordem: camada 1, depois 4, depois 3; as outras depois.

### Camada 1. Ver a máquina — FEITO (10/12)
- `@clpp.sys`: `cpuName`, `cpuFrequency`, `cpuUsage`, `coreUsage`, `memory`, `uptime`, `disks`, `network`, `processes`, `gpus`, `temperatures`. `bootstrap/runtime/machine.rs`, sem bibliotecas externas: Windows (GetSystemTimes, NtQuerySystemInformation, GlobalMemoryStatusEx, GetIfTable2, Toolhelp32, registro), Linux (/proc, /sys, statvfs). GPU: NVML (NVIDIA), ADL OverdriveN (AMD no Windows), amdgpu (Linux), DXGI + contadores PDH (nome, uso e VRAM de qualquer placa no Windows). Leituras de dois momentos guardam o anterior em `static Mutex`.
- `@clpp.notify` (`runtime/notify.rs`): `send` (toast via PowerShell no Windows, notify-send, osascript), `alert`, `ask` (MessageBoxW, zenity, osascript), `beep`. Textos por variável de ambiente ou argumento, nunca dentro de script. `CLPP_NOTIFY=print` para testes, servidores e o site.
- Teste golden `sys_machine` (só fatos sempre verdadeiros), erros em `errors.fail.clp`, teste de unidade `machine::tests`, páginas API: Sys e API: Notify em EN/PT.
- Falta: macOS (as leituras novas vêm vazias), temperatura da CPU no Windows (precisa de driver), Overdrive 8 da AMD (placas RX 5000+).

### Camada 4. Agir sobre a máquina
- Processos: prioridade, afinidade de núcleos, suspender/continuar, encerrar (e a árvore), `Limit` de CPU e memória (Job Objects no Windows, cgroups no Linux). Plano de energia.

### Camada 3. Tela de terminal (`@clpp.term`)
- Modo cru, teclas sem travar (setas, letras), tela com buffer duplo (só redesenha o que mudou), cores, caixas, barras, gráficos `▁▂▃▅▇`.

### Camadas seguintes
- 2: leituras em segundo plano (`Sys.monitor(segundos)`), depende de threads.
- 5: eventos (processo iniciou, USB, bateria, `Fs.watch`) e regras (`when (cpu > 90 for 10 seconds)` como macro).
- 6: histórico em arquivo, CSV/JSON, comparar períodos.
- 7: servidor HTTP e WebSocket na std; painel web, acesso pelo celular.
- 8: benchmark (CPU, disco, memória) e `clpp-boot profile`.
- 9: FPS de jogos pelo PresentMon.
- Fora: capturar teclas de outros programas (keylogger) e controlar ventoinha.

## Documentação pendente (pedido do usuário, 02/12)
- FEITO: aula File Headers (`!as` e `!style`); de quebra, link sem `as` passou a usar o `!as` em todo lugar.
- Varrer a linguagem atrás de tudo que existe e não está no site: diretivas, palavras-chave, comandos do `clpp-boot` (`selfcheck`, `debug`, `bootstrap`, `fmt`...), opções e mensagens. Cada item vira aula ou entrada da referência. Fazer junto com a etapa 14.
- FEITO: `README.md` e `DEVELOPMENT.md` em português.
- FEITO (04/12): site em português em `docs/learn/pt/`, botão EN/PT no topo. Catálogo `docs/learn/i18n/pt.txt` (`@chave tradução`, chave = início do SHA-1 do texto em inglês): quando o inglês muda, a tradução antiga deixa de valer e o build avisa; `build.py --todo` lista o que falta. Os exemplos rodam uma vez para as duas línguas; comentários `<<` do código são traduzidos, strings não (a saída precisa bater).

## Pendências que dependem do usuário
- `README.md` e `DEVELOPMENT.md` têm conteúdo errado de outra ferramenta. Restaurar exige o ok do usuário.
- `bootstrap/.cargo/config.toml` traz o linker local e **não deve ser commitado**.
- Nada é commitado sem o usuário pedir.
