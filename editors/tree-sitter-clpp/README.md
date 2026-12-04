# tree-sitter-clpp

Gramática [Tree-sitter](https://tree-sitter.github.io/) da CL++, para cores e
navegação no Neovim, Helix, Zed e no GitHub. Segue `docs/reference/grammar.md`;
quem confere tipos e erros de verdade é o `clpp-boot` (use `clpp-boot lsp` como
servidor de linguagem nesses editores).

- `grammar.js`: a gramática; `src/` é o parser gerado a partir dela (fica no git
  para os editores compilarem sem o CLI).
- `queries/highlights.scm`: as cores (o último padrão que casa vence).
- `test/corpus/`: árvores esperadas; `test/highlight/`: cores esperadas.

```bash
cargo install tree-sitter-cli
tree-sitter generate --js-runtime native   # depois de mudar grammar.js
tree-sitter test                           # corpus e cores
tree-sitter parse ../../tests/golden/tasks.clp
```

Todo `.clp` válido do repositório (compilador, `std/`, testes, benchmarks) é
lido sem nós `ERROR`. Instruções para cada editor: aula "Editor Productivity" do site.
