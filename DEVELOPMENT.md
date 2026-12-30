# Desenvolvimento da CL++

Guia para quem mexe no código da linguagem. Para usar a linguagem, veja o
`README.md` e o tutorial em `docs/learn/`.

## Como as peças se encaixam

```
 arquivo.clp
     │
     ├─► clpp-boot (Rust, bootstrap/runtime/)
     │     lex.rs → parse.rs → ast.rs        texto → árvore
     │     analysis.rs + types.rs            verificador de tipos (erros e avisos)
     │     interp.rs                         interpretador (roda a árvore direto)
     │     lsp.rs, lsp_more.rs, dap.rs        editor: servidor de linguagem e depurador
     │     repl.rs, packages.rs, fmt.rs       REPL, pacotes, formatador
     │
     └─► compilador em CL++ (src/), rodando no clpp-boot
           lexer/ → parser/ → codegen/       árvore → bytecode (.clpb)
           checker/                           verificador de tipos em CL++
                 │
                 ▼
           clpp-vm (Rust, vm.rs)              máquina virtual de registradores
```

- **Dois runtimes, um comportamento.** O interpretador (`interp.rs`) e a VM
  (`vm.rs`) têm que imprimir exatamente a mesma coisa para todo programa. Os
  módulos `@clpp.*` ficam em `stdlib.rs` e `stdlib_more.rs` e são usados pelos dois.
- **Auto-hospedado.** O compilador em `src/` é um programa CL++. O
  `clpp-boot bootstrap` compila o compilador três vezes (com o interpretador,
  depois com a VM, depois de novo com a VM) e exige que os três bytecodes
  sejam idênticos.
- **Dois verificadores.** O verificador em Rust é o que roda hoje
  (`clpp-boot check`, editor). O `src/checker/check.clp` é a versão em CL++;
  o `clpp-boot selfcheck` compara os dois e não aceita nenhum erro que o de
  Rust não dê.
- **`{}` depende do tipo.** `x = {}` cria um array ou um dicionário conforme o
  tipo esperado, e quem sabe isso é o verificador em Rust
  (`analysis::settled`). O interpretador pergunta ao carregar o
  arquivo, mesmo com `--no-check`; o compilador em CL++ pergunta com
  `Sys.emptyLiterals`. Um `{}` ao lado do tipo (`array<T> x = {}`) não precisa
  da pergunta. A `clpp-vm` não tem verificador: o compilador rodando nela chama
  o `clpp-boot` que está na mesma pasta.
- **Inteiro em lugar `float` depende do tipo.** `push(fs, 3)` guarda `3.0` se
  `fs` é um `array<float>`. O verificador em Rust marca cada lugar assim
  (`ast::Site`): o interpretador lê a marca, e o compilador em CL++ pergunta com
  `Sys.floatSites`. Os dois parsers precisam contar os mesmos lugares, na mesma
  ordem (`placed` em `parse.rs`, `FindSites` em `codegen.clp`).
- **Biblioteca em CL++.** `std/vec.clp` e `std/collections.clp` são linkados
  como `@clpp.vec` e `@clpp.collections`; o `clpp-boot` acha a pasta `std/`
  subindo a partir do executável (ou pela variável `CLPP_STD`).

## Compilar

```bash
cargo build --release --manifest-path bootstrap/Cargo.toml
```

No Windows sem Visual Studio Build Tools:

```bash
cargo +stable-x86_64-pc-windows-gnu build --release --manifest-path bootstrap/Cargo.toml
```

Se o VS Code estiver usando o `clpp-boot.exe` (servidor de linguagem), o
Windows trava o arquivo: renomeie o `.exe` antigo antes de compilar.

## A suíte completa

Rode tudo antes de dar uma mudança por pronta (`B=bootstrap/target/release/clpp-boot`):

| Comando | O que garante |
| --- | --- |
| `cargo test --release --manifest-path bootstrap/Cargo.toml` | testes de unidade em Rust (LSP, REPL, depurador, pacotes, VM...) |
| `$B test tests` | os programas de teste em CL++ |
| `$B golden tests/golden` | cada programa dá a mesma saída no interpretador e na VM (e igual ao `.out`) |
| `$B check --expect tests/typecheck/errors.fail.clp` | o verificador acha cada erro marcado com `<< expect:` |
| `$B selfcheck tests/typecheck/errors.fail.clp --all` | o verificador em CL++ acha os mesmos erros |
| `$B selfcheck tests`, `src`, `std` | o verificador em CL++ não acusa nada que o de Rust não acuse |
| `$B bootstrap` | o compilador se compila em 3 estágios idênticos |
| `python docs/learn/build.py` | gera o site; todo exemplo é executado e verificado |
| `node editors/vscode/test/extension.test.js` (pelo Electron do VS Code) | a extensão conversa com o servidor |

## Acrescentar um recurso à linguagem

O plano em `docs/plano-linguagem.md` tem a "definição de pronto". Em resumo,
um recurso novo passa por:

1. **Parser Rust** (`parse.rs`, `ast.rs`) e **interpretador** (`interp.rs`).
2. **Verificador** (`types.rs` / `analysis.rs`): o uso errado vira erro, com
   uma linha `<< expect:` em `tests/typecheck/errors.fail.clp`.
3. **Compilador em CL++** (`src/parser`, `src/codegen`) e, se precisar, uma
   instrução ou builtin na VM (`vm.rs`). O bootstrap tem que continuar idêntico.
4. **Verificador em CL++** (`src/checker`), mantendo o `selfcheck` em 100%.
5. **Teste golden** em `tests/golden/` (`.clp` + `.out`).
6. **Editor**: cores (`editors/vscode/syntaxes/`), autocompletar, hover.
7. **Documentação**: uma aula em `docs/learn/lessons*.py` com exemplos que rodam,
   e o `ROADMAP.md`.

## Sintaxe em um minuto

```
link @clpp.text as Text

def Point {
    number X
    number Y

    number Length2() {
        return @X * @X + @Y * @Y
    }
}

Point p = Point { X = 3, Y = 4 }
post(p.Length2())

auto names = { "Ada", "Bob" }
for (string name in names) {
    post(Text.upper(name))
}
```

- Tipo antes do nome (`number x = 1`, `auto` para inferir); não existe `let` nem `fn`.
- `def` agrupa campos e métodos; dentro de um método, `@Campo` é o campo do próprio objeto.
- Comentários com `<<`; texto se junta com `.:`; `post(...)` imprime.
