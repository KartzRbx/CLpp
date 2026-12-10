<div align="center">

<img src="docs/brand/clpp-icon.svg" alt="CL++" width="160">

# CL++

**Uma linguagem tipada e fácil de ler para jogos e ferramentas, com o compilador escrito nela mesma.**

[![CI](https://github.com/KartzRbx/CLpp/actions/workflows/ci.yml/badge.svg)](https://github.com/KartzRbx/CLpp/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/KartzRbx/CLpp?include_prereleases&label=release)](https://github.com/KartzRbx/CLpp/releases/latest)
[![Licença: MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-blue.svg)](LICENSE)

[**Baixar**](https://github.com/KartzRbx/CLpp/releases/latest) ·
[**Aprender**](https://kartzrbx.github.io/CLpp/learn/pt/) ·
[**Playground**](https://kartzrbx.github.io/CLpp/learn/pt/playground.html) ·
[**Novidades**](CHANGELOG.md) ·
[Read in English](README.md)

</div>

```clpp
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

## Por que CL++

- **Tipos que pegam erros antes do programa rodar**, com mensagens claras que apontam o lugar exato e sugerem a correção.
- **Sintaxe conhecida**: quem sabe C++, C#, TypeScript ou Luau lê CL++ no primeiro dia.
- **Auto-hospedada**: o compilador é escrito em CL++ e compila a si mesmo, byte a byte, em toda execução da CI.
- **Dois jeitos de rodar**: um interpretador para resposta rápida e uma máquina virtual de bytecode para velocidade. Os dois dão a mesma saída em todos os testes.
- **Programa em um arquivo só**: `clpp-boot build jogo.clp --exe` gera um executável para mandar para qualquer pessoa.
- **Editor pronto desde o começo**: extensão do VS Code com autocompletar, auto-import, hover, renomear, correções rápidas, dicas de tipo, formatação, depurador e REPL.

## Um gostinho da linguagem

```clpp
def Shape {
    string Name
}
def Circle : Shape {
    number Radius
}

void Describe(Shape shape) {
    if (shape:is<Circle>) {
        post(shape.Name .: " tem raio " .: shape.Radius)   << aqui shape é um Circle
    } else {
        post(shape.Name .: " não é um círculo")
    }
}

const array<number> SQUARES = comptime {    << calculado pelo compilador
    array<number> out = array<number>()
    for (number i in 0 .. 8) {
        push(out, i * i)
    }
    return out
}

Describe(Circle { Name = "roda", Radius = 2 })
post(SQUARES)
```

| Recurso | |
| --- | --- |
| Dados | objetos `def` com herança e interfaces, enums com dados, genéricos, `optional<T>`, arrays, dicionários |
| Controle | `match` com padrões, `guard`, `defer`, iteradores, exceções tipadas, testes de tipo (`x:is<T>`) |
| Em tempo de compilação | blocos `comptime { ... }`, macros com `!derive` |
| Sistemas | números com tamanho (`i8` .. `u64`, `f32`), chamada de bibliotecas em C com structs e callbacks |
| Biblioteca padrão | 22 módulos: `fs`, `json`, `net`, `https`, `regex`, `time`, `random`, `math`, `text`, `process` e outros |
| Ferramentas | formatador, executor de testes, testes golden, gerenciador de pacotes (`clpp.toml`), depurador (DAP), servidor de linguagem (LSP) |

## Instalar

Baixe na [**página de Releases**](https://github.com/KartzRbx/CLpp/releases/latest). Cada sistema (Windows, Linux, macOS) tem dois arquivos:

| Arquivo | Para |
| --- | --- |
| `clpp-dev-<versão>-<sistema>.vsix` | **VS Code.** A extensão já traz o interpretador, o compilador e a VM. Instale em **Extensions → … → Install from VSIX…**, abra um arquivo `.clp` e aperte **Ctrl+F5**. |
| `clpp-<versão>-<sistema>.zip` | **O terminal.** Descompacte onde quiser e coloque a pasta `bin/<sistema>` no `PATH`. |

Ou experimente sem instalar nada no [**Playground**](https://kartzrbx.github.io/CLpp/learn/pt/playground.html), que roda o interpretador de verdade no navegador.

## Usar

```powershell
clpp-boot ola.clp                # verifica os tipos e roda
clpp-boot build ola.clp --run    # compila para bytecode e roda na VM
clpp-boot build jogo.clp --exe   # um executável independente
```

| Comando | O que faz |
| --- | --- |
| `clpp-boot arquivo.clp` | verifica os tipos e roda o programa |
| `clpp-boot check arquivo.clp` | só verifica os tipos |
| `clpp-boot build arquivo.clp` | compila para `arquivo.clpb` (`--run` roda, `--exe` gera um executável) |
| `clpp-vm arquivo.clpb` | roda o bytecode na máquina virtual |
| `clpp-boot test tests` | roda os testes (cada função `Test...`) |
| `clpp-boot repl` | digita código e vê o resultado na hora |
| `clpp-boot fmt arquivo.clp` | formata o arquivo |
| `clpp-boot install` | instala as dependências do `clpp.toml` |

## Aprender

O [**tutorial**](https://kartzrbx.github.io/CLpp/learn/pt/) tem 110 páginas em português e inglês, do primeiro `post("Hello World!")` até genéricos, macros e bibliotecas nativas. Todo exemplo do site é executado quando o site é gerado, então o código que você lê é código que funciona, e cada um tem um botão **Try it**.

Usa um assistente de IA? Aponte para o [`llms.txt`](docs/learn/llms.txt) ou o [`llms-full.txt`](docs/learn/llms-full.txt): a linguagem inteira numa página, com os erros mais comuns de quem vem de C++ ou TypeScript.

## Compilar do código-fonte

Precisa do Rust (`cargo`). No Windows sem o Visual Studio Build Tools, use o toolchain GNU (`cargo +stable-x86_64-pc-windows-gnu ...`).

```powershell
git clone https://github.com/KartzRbx/CLpp.git
cd CLpp
cargo build --release --manifest-path bootstrap/Cargo.toml
bootstrap/target/release/clpp-boot bootstrap    # o compilador compila a si mesmo
```

| Pasta | Conteúdo |
| --- | --- |
| `src/` | o compilador em CL++: lexer, parser, verificador, gerador de bytecode |
| `std/` | os módulos da biblioteca padrão escritos em CL++ |
| `bootstrap/` | o `clpp-boot` (interpretador, verificador, LSP, depurador) e o `clpp-vm`, em Rust |
| `tests/` | testes golden, testes de erros de tipo, testes da biblioteca |
| `docs/` | o site do tutorial, a referência e a gramática |
| `editors/` | a extensão do VS Code e a gramática Tree-sitter |

## Contribuir

Ideias, relatos de bugs e pull requests são bem-vindos. Comece pelo [`CONTRIBUTING.md`](CONTRIBUTING.md) e pelo [`DEVELOPMENT.md`](DEVELOPMENT.md); veja o que está pronto e o que vem depois no [`ROADMAP.md`](ROADMAP.md).

## Licença

[MIT](LICENSE)
