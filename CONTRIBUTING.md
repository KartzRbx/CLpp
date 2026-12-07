# Contribuindo com a CL++

Obrigado por querer ajudar! Este guia diz como propor uma mudança. Para
entender como as peças do código se encaixam (interpretador, VM, compilador
em CL++, verificadores, editor), leia antes o [DEVELOPMENT.md](DEVELOPMENT.md).

## Antes de começar

- **Bug:** abra uma issue com o menor programa `.clp` que mostra o problema,
  a saída esperada e a que você recebeu (e se foi no `clpp-boot` ou na `clpp-vm`).
- **Recurso novo da linguagem:** abra uma issue antes do código. Mudanças de
  sintaxe precisam caber no [plano](docs/plano-linguagem.md) e no
  [ROADMAP](ROADMAP.md); uma conversa curta evita trabalho jogado fora.
- **Documentação e exemplos:** pode mandar direto o pull request.

## O ciclo de uma mudança

1. Faça um fork e crie um branch a partir de `main` (`feat/...`, `fix/...`, `docs/...`).
2. Compile (`cargo build --release --manifest-path bootstrap/Cargo.toml`).
3. Faça a mudança seguindo a "definição de pronto" abaixo.
4. Rode a suíte completa (tabela em [DEVELOPMENT.md](DEVELOPMENT.md#a-suíte-completa)).
5. Acrescente uma linha em `CHANGELOG.md`, na seção **Não lançado**.
6. Abra o pull request explicando o que muda para quem escreve CL++.

## Definição de pronto

Um recurso da linguagem só está pronto quando:

- o **interpretador e a VM** dão a mesma saída (um teste em `tests/golden/`, `.clp` + `.out`);
- o **verificador** aceita o uso certo e recusa o errado, com uma linha
  `<< expect:` em `tests/typecheck/errors.fail.clp`;
- o **compilador em CL++** (`src/`) entende o recurso e o `clpp-boot bootstrap`
  continua com 3 estágios idênticos;
- o **verificador em CL++** (`src/checker/`) concorda: `clpp-boot selfcheck ... --all`
  continua em 100% e sem nenhum "wrong";
- o **editor** cobre o recurso (cores, hover, autocompletar quando fizer sentido);
- existe uma **aula** em `docs/learn/lessons*.py` com exemplos que rodam, e o `ROADMAP.md` foi atualizado;
- se a sintaxe mudou, o guia para IAs `docs/learn/llms-full.txt` também mudou (o `build.py` roda os exemplos dele);
- a aula também está em português: `python docs/learn/build.py --todo` lista em `docs/learn/i18n/pt.todo.txt` os textos sem tradução; traduza cada linha (`@chave texto`) e acrescente em `docs/learn/i18n/pt.txt`.

Correções de bug precisam de um teste que falhava antes da correção.

## Estilo

- **Rust:** `cargo fmt`; nada de `unwrap()` em caminho que o usuário alcança,
  mensagens de erro dizem o que fazer (`help:`).
- **CL++:** PascalCase para funções, defs e campos; camelCase para variáveis e
  parâmetros; `<<` para comentários. Palavras-chave (`defer`, `link`, `auto`...) não podem ser nomes.
- **Mensagens de erro** iguais nos dois verificadores (o `selfcheck` compara o texto).
- **Commits** no formato `tipo(área): resumo` em inglês, no imperativo
  (`feat(checker): ...`, `fix(vm): ...`, `docs(site): ...`).

## Versões

A CL++ segue [versionamento semântico](https://semver.org/lang/pt-BR/), com a
regra de sempre para a série `0.x`:

- **0.MENOR.0** pode quebrar código: mudanças de sintaxe, de regras do
  verificador ou de nomes da biblioteca. Toda quebra aparece em `CHANGELOG.md`
  na seção **Quebras**, com o jeito de atualizar o código.
- **0.x.CORREÇÃO** só corrige bugs e documentação; programas que rodavam continuam rodando.
- O formato do bytecode (`.clpb`) pode mudar entre versões menores: recompile os
  projetos (`clpp-boot build`) ao atualizar.
- `clpp-boot`, `clpp-vm` e a extensão do VS Code saem sempre com o mesmo
  número de versão (`bootstrap/Cargo.toml` e `editors/vscode/package.json`).
- A partir da **1.0**, código que compila numa versão 1.x compila em todas as 1.y seguintes.

Para lançar uma versão: mova a seção **Não lançado** do `CHANGELOG.md` para o
número novo com a data, atualize as duas versões acima, crie a tag `vX.Y.Z` e
deixe o CI gerar os `.vsix`.

## Licença

Ao contribuir você concorda que seu código seja distribuído sob a licença MIT do projeto ([LICENSE](LICENSE)).
