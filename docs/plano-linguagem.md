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

> Progresso: etapas 1 a 11 prontas e verificadas em 02/12. Verificações: golden
> `operators`, `value_defs`, `vectors`, `defer`, `iterators`, `enum_data`,
> `collections` e `asserts` iguais no interpretador e na VM, 85 erros esperados,
> bootstrap idêntico, 99 páginas do site, testes do LSP, do REPL, do depurador e da extensão. A etapa 12 está em andamento.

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

### 12. Verificador em CL++ — EM ANDAMENTO
- Feito (02/12): o arnês `clpp-boot selfcheck <arquivo|pasta>` roda `src/checker/check.clp` ao lado do verificador Rust; todo erro do de CL++ tem que existir no de Rust (mesma linha e mensagem) e ele mostra quantos já estão portados. Regras portadas: `src/checker/jumps.clp` (break/continue fora de laço, saltos para fora de `defer`), `src/checker/structure.clp` (herdar de `final def` do mesmo arquivo; padrões de `match` com campos) e `src/checker/names.clp` (nomes não definidos, com escopos; global usado antes da linha que o declara). Total: 8 de 86 erros de `errors.fail.clp`, 0 errados em `tests/`, `src/` e `std/`.
- Achado: o parser Rust aceita palavras-chave como nome de parâmetro (`bool defer`, `Ast.Node link`), o parser em CL++ não. Alinhar na etapa 14.
- Próximo: portar regra por regra (nomes não definidos, tipos de variáveis e retornos, membros, chamadas...), mantendo `selfcheck tests/typecheck/errors.fail.clp` e `selfcheck tests/golden` sem erros errados; acrescentar `selfcheck` à suíte.
- Portar o verificador para `src/checker/types.clp`, regra por regra, com teste de equivalência contra o verificador Rust no `errors.fail.clp`.

### 13. Pacotes
- `clpp.toml` (nome, versão, dependências git), `clpp-boot install` e `link "pkg:nome/arquivo.clp"`.

### 14. Fechamento
- Especificação (gramática EBNF) em `docs/reference/`.
- Benchmarks novos (`operators`, `iterators`) rodando o `python benchmarks/run.py`, com o `results.json` atualizado.
- QA: um programa realista por etapa em `tests/golden/`. ROADMAP e site no ar.

## Documentação pendente (pedido do usuário, 02/12)
- Explicar os cabeçalhos de arquivo: `!as Nome` (hoje só uma frase na aula Syntax) e `!style` (convenções de nomes do verificador em CL++, sem documentação nenhuma), com exemplos que rodam.
- Varrer a linguagem atrás de tudo que existe e não está no site: diretivas, palavras-chave, comandos do `clpp-boot` (`selfcheck`, `debug`, `bootstrap`, `fmt`...), opções e mensagens. Cada item vira aula ou entrada da referência. Fazer junto com a etapa 14.
- Reescrever `README.md` e `DEVELOPMENT.md` em português, com a sintaxe certa e exemplos que rodam (o conteúdo atual veio de outra ferramenta e tem `let`, `fn`, `x: number`...).
- Versão do site em português (o usuário acha o inglês difícil); decidir antes de começar.

## Pendências que dependem do usuário
- `README.md` e `DEVELOPMENT.md` têm conteúdo errado de outra ferramenta. Restaurar exige o ok do usuário.
- `bootstrap/.cargo/config.toml` traz o linker local e **não deve ser commitado**.
- Nada é commitado sem o usuário pedir.
