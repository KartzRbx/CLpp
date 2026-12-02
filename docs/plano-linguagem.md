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

### 1. Operadores em defs
- Sintaxe: `Vec2 operator +(Vec2 o) { ... }` para `+ - * / % == <`, e `operator -()` para o menos unário.
- Nomes internos: `__add __sub __mul __div __mod __eq __lt __neg`.
- Derivados: `!=` = não `==`, `>` = `b < a`, `<=` = não `b < a`, `>=` = não `a < b`.
- **Interpretador:** método `operate` antes de `binary()`, usado também por `+=`.
- **VM:** em `Ins::Bin`/`Unary` com objeto, chamar o método e marcar o frame para inverter o resultado no retorno, se for operador derivado.
- **Verificador:** o tipo do resultado é o retorno do método; um operador inexistente é erro.
- **Autocompletar:** esconder os nomes `__*`.

### 2. `value def`
- `value def Vec2 { float X  float Y }`: imutável. Atribuir a um campo é erro, inclusive dentro dos métodos (o verificador pega; o interpretador também, em tempo de execução).
- `==` compara pelo conteúdo, campo a campo (`values_equal` no interpretador; na VM, a diretiva `.value Nome` no bytecode e `equal` com o programa).
- Parser Rust: prefixo como `abstract`/`final`. CL++: `Node.IsValue`, e o codegen emite `.value`.
- Exemplo de referência: `Vec2` com operadores e `Length()`.

### 3. `@clpp.vec`
- `Vec2`, `Vec3`, `Vec4` como `value def` com operadores, mais `dot`, `cross`, `length`, `normalize`, `lerp` e `distance`.
- Pode ser escrito em CL++, como biblioteca padrão linkável.

### 4. `defer`
- `defer <instrução ou bloco>` roda ao sair da função, em ordem inversa: no `return`, no fim e em erro.
- **Interpretador:** lista de defers por frame. **VM/codegen:** o corpo dentro de um TRY interno; cada `return` passa pelo bloco de defers.

### 5. Iteradores
- Um `for (T x in obj)` em que `obj` é um def com o método `array<T> Items()` itera o retorno.
- **Interpretador:** chama o método. **Codegen:** quando o tipo é um def conhecido, emite `CALLM Items` antes do `ITERLIST`.

### 6. Enums com dados
- `enum class Shape { Circle(float r), Rect(float w, float h), Point }`, com criação `Shape::Circle(2.0)`.
- `match` com ligação: `Shape::Circle(r) => ...`.
- Os runtimes Rust já têm `Value::Enum(e, i, campos)`; faltam o verificador (aridade, tipos, exaustividade) e o parser e codegen em CL++.

### 7. Coleções
- `@clpp.collections`: `Set`, `Queue`, `Stack` e `SortedMap` como defs genéricos em CL++, documentados na referência da API.

### 8. Testes de primeira classe
- `assert(condição, mensagem)` como built-in.
- `clpp-boot test` descobre funções `Test*` e mostra um diff de esperado × obtido.

### 9. Editor
- Renomear símbolo, achar referências, ajuda de assinatura, *quick fixes* a partir dos "did you mean" e *inlay hints* de `auto`.

### 10. REPL
- `clpp-boot repl`: avalia linha a linha e guarda o estado.

### 11. Depurador (DAP)
- `clpp-boot debug`: breakpoints, passo a passo e variáveis, sobre o interpretador. Extensão: configuração de launch.

### 12. Verificador em CL++
- Portar o verificador para `src/checker/types.clp`, regra por regra, com teste de equivalência contra o verificador Rust no `errors.fail.clp`.

### 13. Pacotes
- `clpp.toml` (nome, versão, dependências git), `clpp-boot install` e `link "pkg:nome/arquivo.clp"`.

### 14. Fechamento
- Especificação (gramática EBNF) em `docs/reference/`.
- Benchmarks novos (`operators`, `iterators`) rodando o `python benchmarks/run.py`, com o `results.json` atualizado.
- QA: um programa realista por etapa em `tests/golden/`. ROADMAP e site no ar.

## Pendências que dependem do usuário
- `README.md` e `DEVELOPMENT.md` têm conteúdo errado de outra ferramenta. Restaurar exige o ok do usuário.
- `bootstrap/.cargo/config.toml` traz o linker local e **não deve ser commitado**.
- Nada é commitado sem o usuário pedir.
