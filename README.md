# CL++

Linguagem de programação com tipos, defs (objetos), enums com dados,
genéricos, operadores, `defer`, iteradores e uma biblioteca padrão com 21
módulos. O compilador é escrito na própria CL++ e se compila sozinho.

```
enum class Result {
    Ok(number value),
    Err(string message)
}

Result Divide(number a, number b) {
    if (b == 0) {
        return Result::Err("divisão por zero")
    }
    return Result::Ok(a / b)
}

match (Divide(84, 2)) {
    Result::Ok(value) => post("deu " .: value)
    Result::Err(message) => post("erro: " .: message)
}
```

## Começar

Precisa do Rust (cargo). No Windows sem Visual Studio Build Tools, use o
toolchain GNU (`+stable-x86_64-pc-windows-gnu`).

```bash
cargo build --release --manifest-path bootstrap/Cargo.toml
```

Isso gera `bootstrap/target/release/clpp-boot` e `clpp-vm`.

| Comando | O que faz |
| --- | --- |
| `clpp-boot jogo.clp` | verifica os tipos e roda o programa |
| `clpp-boot check jogo.clp` | só verifica |
| `clpp-boot build jogo.clp` | compila para `jogo.clpb` (bytecode) |
| `clpp-vm jogo.clpb` | roda o bytecode na máquina virtual |
| `clpp-boot test tests [nome]` | roda os testes (cada função `Test...` separada) |
| `clpp-boot repl` | digita código e vê o resultado na hora |
| `clpp-boot fmt jogo.clp` | formata o arquivo |
| `clpp-boot install` | instala as dependências do `clpp.toml` |
| `clpp-boot debug` / `clpp-boot lsp` | depurador (DAP) e servidor de linguagem, usados pelo editor |

## Documentação

O tutorial completo, com exemplos que rodam, está em `docs/learn/`. Abra
`docs/learn/index.html` no navegador. A referência de todas as funções
nativas fica na seção Reference do mesmo site.
O `docs/learn/playground.html` roda CL++ no próprio navegador (o
interpretador compilado para WebAssembly; para refazer o `clpp-wasm.js`, rode
`python docs/learn/playground/build_wasm.py`).

Para assistentes de IA (Claude e outros): `docs/learn/llms.txt` é o índice
e `docs/learn/llms-full.txt` é a linguagem inteira numa página, com os erros
mais comuns de quem vem de C++ ou TypeScript. O `build.py` roda todos os
exemplos dela. Num projeto em CL++, o fim do `llms.txt` traz um texto pronto
para o `CLAUDE.md` ou `AGENTS.md`.

## Editor

A extensão do VS Code fica em `editors/vscode/`. Ela traz cores,
autocompletar com auto-import, hover, ir para definição, referências,
renomear, ajuda de assinatura, correções rápidas, dicas de tipo, formatação,
depurador (F5) e REPL. Para gerar e instalar:

```bash
python editors/vscode/package.py
code --install-extension editors/vscode/clpp-dev-0.1.0-win32-x64.vsix --force
```

## Estrutura

| Pasta | Conteúdo |
| --- | --- |
| `src/` | o compilador em CL++: lexer, parser, AST, gerador de bytecode e o verificador de tipos em CL++ |
| `std/` | a biblioteca padrão escrita em CL++ (`@clpp.vec`, `@clpp.collections`, `@clpp.tasks`) |
| `bootstrap/` | o `clpp-boot` (interpretador, verificador, LSP, depurador) e o `clpp-vm`, em Rust |
| `tests/` | testes golden, testes de erros de tipo e testes da biblioteca |
| `docs/` | tutorial, referência, planos (`docs/plano-linguagem.md`) |
| `editors/vscode/` | a extensão do VS Code |

Para quem vai mexer no código da linguagem: veja `DEVELOPMENT.md`; para propor mudanças, `CONTRIBUTING.md`.
O que mudou em cada versão: `CHANGELOG.md`.
O que está pronto e o que falta: `ROADMAP.md`.
