# Plano: CL++ para jogos e engine

Objetivo: escrever jogos inteiros em CL++ (lógica, entidades, IA, UI e o loop
de frame), com a parte pesada (janela, GPU, áudio, input) num host em Rust
exposto como módulos `@clpp`. É o modelo híbrido: Love2D sobre Lua, Godot
sobre GDScript, Roblox sobre Luau.

## 1. Onde estamos hoje (verificado no código, dezembro de 2026)

| Afirmação do diagnóstico | Situação real |
| --- | --- |
| Domínio e simulação fortes (abstract/final, genéricos, optional) | **Correto.** Há testes golden e o porte do movimento do Anime Castel roda em 60 FPS simulados. |
| Tipos numéricos com largura | **Correto.** `u8`…`i64`, `f16`…`f64`, sufixos `255u8`, regras documentadas em "Number Rules". |
| `freeze` para configuração e snapshots | **Correto**, raso como em Luau. |
| `try/catch` e `guard` isolam falhas | **Correto**, com `catch` tipado nos dois runtimes. |
| Falta janela, GPU, áudio e input | **Correto.** Não existe nada disso hoje. |
| Hot loop: alocação, boxing, pausas | **Parcialmente.** Não há pausas longas (contagem de referência mais coletor de ciclos). Mas todo objeto é alocado no heap: um `Vec3` por frame por entidade aloca. |
| Layout contíguo, orientado a cache | **Correto que falta.** Um `array<float>` guarda valores genéricos, não `f32` contíguos. |
| Matemática de jogo | **Parcialmente.** `Math` tem `lerp`, `clamp`, `atan2` e `hypot`, mas não há `Vec2`/`Vec3`/`Mat4`/`Quat` nem operadores para eles. |
| Concorrência | **Correto que falta.** Os dois runtimes são de uma thread só. |
| Depuração e profiling | **Parcialmente.** Já há call stack legível, `Time.clock()` e erros com linha e sugestão. Faltam debugger, profiler por sistema e hot-reload. |

Conclusão: o diagnóstico procede. Os pontos fracos reais, em ordem de
impacto, são estes:
1. Não há host multimídia.
2. Não há tipos por valor nem matemática vetorial com operadores.
3. O hot path da VM ainda é genérico.
4. Não há concorrência.
5. Faltam ferramentas: hot-reload e profiler.

## 2. Arquitetura alvo

```
 jogo.clp  (lógica, entidades, cenas)            <- CL++
     |  @clpp.window  @clpp.input  @clpp.draw
     |  @clpp.audio   @clpp.assets @clpp.vec
     v
 clpp-engine  (crate Rust separado)              <- host
     winit (janela/eventos)  wgpu (GPU)  cpal (áudio)
     |
 clpp-vm / interpretador  (mesmo runtime de hoje)
```

- O núcleo (`clpp-boot`, `clpp-vm`) continua **sem dependências externas**.
- As bibliotecas de janela, GPU e áudio ficam só no crate `clpp-engine`. Isso
  mantém o compilador leve, e quem não faz jogos não carrega a engine.
- O jogo é um script com ciclo de vida fixo:

```clpp
link @clpp.window as Window
link @clpp.draw as Draw
link @clpp.input as Input

void Init() { ... }
void Update(float dt) { ... }   << passo fixo, 60 Hz
void Draw() { ... }             << uma vez por frame
```

## 3. Fases

Cada fase termina com uma demo e um teste automático. Uma fase só conta como
pronta quando roda igual no interpretador e na VM.

### Fase 1: base de linguagem para jogos (sem janela)

| Entrega | Detalhe |
| --- | --- |
| **`value def`** (tipo por valor) | `value def Vec3 { float X; float Y; float Z }` é copiado na atribuição e guardado inline nos registradores da VM e nos campos, sem alocação no heap. É a base de toda a matemática. |
| **Operadores em defs** | `Vec3 operator +(Vec3 o) { ... }` permite escrever `a + b * 2.0`. Valem só `+ - * / == != < unário-`, sem sobrecarga arbitrária. |
| **`@clpp.vec`** | `Vec2`, `Vec3`, `Vec4`, `Quat`, `Mat3`, `Mat4` com `dot`, `cross`, `length`, `normalize`, `lerp`, `slerp`, `lookAt`, `perspective` e `rotate`, implementados em Rust e expostos como `value def`. |
| **`buffer<T>`** | Array contíguo de `f32`, `i32`, `u8` e `value def`, com dados lado a lado na memória para partículas, vértices e structs-of-arrays. |
| **Sinais / eventos** | `signal<T>`: `connect`, `emit` e `disconnect`, com cópia na emissão (o que a demo do movimento faz hoje à mão com `Runner`). |
| **Passo fixo** | Função padrão de acumulador: `Update` sempre com o mesmo `dt` e o `Draw` interpolando. |

**Aceite:** uma simulação de 10.000 partículas em `buffer<Vec3>` roda sem
alocar nada por frame, verificado por um contador de alocações da VM em
modo de teste.

### Fase 2: hot path da VM

| Entrega | Detalhe |
| --- | --- |
| Opcodes tipados | `ADDI`/`ADDF`/`MULF`… emitidos quando o verificador já sabe o tipo, em vez de testar o tipo a cada instrução. |
| Registradores sem `Rc` para valores | Números, bools e `value def` ficam inline, sem contagem de referência. |
| Chamadas mais baratas | Quadros de chamada reutilizados e argumentos passados sem `Vec` temporário. |
| Coletor de ciclos com orçamento | Coleta incremental limitada a N µs por frame, sem pausa perceptível. |
| `@clpp.profile` | `Profile.begin("Physics")` / `Profile.end()` e um relatório por sistema por frame. |

**Aceite:** a atualização de 100.000 partículas com `Vec3` leva menos de 4 ms
por frame na VM, medida por `benchmarks/run.py` com um novo caso `particles`.
Nenhum benchmark atual pode piorar.

### Fase 3: host `clpp-engine` 2D

| Módulo | Conteúdo mínimo |
| --- | --- |
| `@clpp.window` | Abrir, título, tamanho, tela cheia, vsync, `shouldClose` |
| `@clpp.input` | Teclado, mouse e gamepad; estados `down`/`pressed`/`released` por frame |
| `@clpp.draw` | Sprites com atlas, retângulos, linhas, texto com fonte bitmap, câmera 2D, camadas e batching automático |
| `@clpp.audio` | Tocar e parar sons, volume, música em streaming |
| `@clpp.assets` | Carregar PNG, WAV/OGG e fontes, com cache e recarga quando o arquivo muda |

**Aceite:** a demo "bunnymark" com 20.000 sprites a 60 FPS numa GPU
integrada, e um jogo pequeno completo (Pong ou Breakout) em CL++ puro.

### Fase 4: concorrência segura

- `task` executa uma função em outra thread com **cópia** dos argumentos. Só
  valores congelados (`freeze`) podem ser compartilhados sem cópia, e isso
  encaixa no modelo atual de estado.
- `channel<T>` tem `send` e `receive` entre tasks.
- O uso é carregar assets, calcular caminhos (A\*) e gerar terreno sem travar
  o frame.

**Aceite:** carregar 200 texturas em paralelo sem queda de frame, e um teste
que prova que um objeto não congelado não cruza tasks sem cópia.

### Fase 5: ferramentas

- **Hot-reload:** salvar o arquivo `.clp` recarrega as funções sem perder o
  estado dos objetos.
- **Debugger (DAP):** breakpoints, passo a passo e inspeção de variáveis no
  VS Code.
- **Inspector:** árvore de objetos do jogo em execução.

### Fase 6: 3D (depois)

Malhas, materiais simples, câmera 3D e luz direcional sobre o mesmo `wgpu`,
usando `Mat4` e `Quat` da Fase 1.

## 4. Ordem e dependências

```
Fase 1 (value def, operadores, vec, buffer) ──> Fase 2 (VM rápida)
        └──────────────> Fase 3 (host 2D) ──> Fase 5 (ferramentas)
Fase 2 + Fase 3 ──> Fase 4 (tasks) ──> Fase 6 (3D)
```

A Fase 1 é a fundação: sem tipos por valor, a matemática de jogo aloca a cada
operação, e nada nas fases seguintes compensa isso.

## 5. Integrar pronto, não escrever do zero

Nada de janela, GPU ou áudio é escrito à mão. O trabalho do CL++ é só a
**ponte**: cada função da biblioteca vira um nativo `@clpp`, como já acontece
com `Https` sobre o `curl`. As opções reais são estas:

| Opção | O que traz | Esforço da ponte | Quando escolher |
| --- | --- | --- | --- |
| **raylib** (via `raylib-rs`) | Janela, input, gamepad, 2D, 3D básico, áudio, fontes e texturas numa biblioteca só, com API simples e estável | **Baixo:** ~150 funções que viram nativos quase 1:1 | **Recomendado para começar:** um jogo 2D jogável em semanas, não meses |
| macroquad | Parecido com raylib, em Rust puro, 2D forte | Baixo | Se quiser zero código em C |
| winit + wgpu + cpal | Controle total, base de engines grandes (Bevy usa wgpu) | **Alto:** escrever renderer, batching e câmera | Só depois, se a raylib limitar |
| Bevy (engine inteira) | Tudo, inclusive ECS e editor | Alto e acoplado ao modelo dela | Não recomendado: o CL++ viraria só script de outra engine |

**Recomendação:** a Fase 3 vira "ponte raylib". Isso corta a maior parte do
trabalho da engine. O que continua sendo nosso, e é o que realmente
diferencia a linguagem, é a Fase 1 (`value def`, operadores, `@clpp.vec`,
`buffer<T>`) e a Fase 2 (VM rápida): nenhuma biblioteca resolve isso por nós,
porque mora dentro do runtime.

## 6. Decisões que dependem de você

1. **Dependências externas no crate da engine** (raylib, ou winit/wgpu/cpal): elas são
   necessárias para janela, GPU e áudio portáveis. O núcleo continua sem
   nenhuma.
2. **2D primeiro** (recomendado) ou 2D e 3D juntos.
3. **Sintaxe de operadores:** `operator +` (estilo C++/C#) ou métodos com nome
   fixo (`Add`, `Mul`, estilo Rust).
4. **`value def`** como palavra-chave nova, ou `struct`.

## 7. Riscos

| Risco | Mitigação |
| --- | --- |
| `value def` mexe em todo o pipeline (verificador, interpretador, codegen, VM) | Implementar primeiro no interpretador, com testes golden de semântica de cópia, e só então na VM. |
| Compilador self-hosted precisa entender a sintaxe nova | Cada fase inclui o parser e o codegen em CL++, e o bootstrap em três estágios tem de continuar idêntico. |
| Drivers de GPU variam | O `wgpu` escolhe Vulkan, DX12 ou Metal, e a demo roda no CI com renderização por software. |
