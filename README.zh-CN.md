<p align="center">
  <img src="docs/assets/logo.svg" width="104" height="104" alt="QVM-Lite logo">
</p>

<h1 align="center">QVM-Lite</h1>

<p align="center">
  <b>量子汇编语言与量子虚拟机</b><br>
  在 CPU 上进行的经典状态向量模拟 — 使用 Rust 实现
</p>

<p align="center">
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/version-0.1.0-5EC8F0" alt="version 0.1.0"></a>
  <img src="https://img.shields.io/badge/license-MIT-5EC8F0" alt="MIT license">
  <img src="https://img.shields.io/badge/tests-315%20passing-7ED37E" alt="315 tests passing">
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Ubuntu%20%7C%20macOS-4E9AD9" alt="platforms">
</p>

<p align="center">
  <img src="docs/assets/hero-banner.svg" alt="QVM-Lite banner">
</p>

---

### 联系作者

**Lei Meng**

📧 [evangel2022@163.com](mailto:evangel2022@163.com)

欢迎就项目合作、技术交流、意见反馈及其他项目事宜联系作者。

---

## 项目简介

QVM-Lite 可以汇编 QVM 汇编语言（`.qvma`），把经过验证的程序保存为 QVM 字节码
（`.qbc`），并在模拟的量子态上执行它们。它还提供一个交互式终端界面，用于单步
执行程序并观察状态向量的变化。

> **QVM-Lite 是量子程序的经典模拟器，不是真实的量子处理器。** 它**不能**在真实
> 量子硬件上运行，**不会执行物理 QPU 指令**，也不对 QPU 执行作任何声明。量子态与
> 量子门全部通过经典数值计算模拟；每一次测量结果都由 CPU 上带种子的伪随机数生成器
> 产生。

> **V0.1.0 的范围边界：** 仅支持最多 **16 个量子比特**（`MAX_QUBITS = 16`）；
> **不宣称** GPU 加速；**不宣称** OpenQASM 完整兼容。

[English](README.md) · [架构设计](docs/ARCHITECTURE.md) ·
[指令集规范](docs/ISA-SPEC.md) · [字节码规范](docs/BYTECODE-SPEC.md) ·
[汇编语言规范](docs/ASSEMBLY-SPEC.md) · [TUI 设计](docs/TUI-DESIGN.md) ·
[变更日志](CHANGELOG.md)

---

## 架构总览

<p align="center">
  <img src="docs/assets/architecture-overview.svg" alt="QVM-Lite 架构：汇编源码 → 汇编器 → 字节码 → 虚拟机 → 状态向量">
</p>

一个程序依次经过五个阶段，每个阶段都是独立的 crate 并配有各自的测试：
**汇编源码** → **汇编器** → **`QVMB` 字节码容器** → **虚拟机** →
承载量子门、测量与经典寄存器的**状态向量模拟器**。

## 目录

- [项目简介](#项目简介)
- [架构总览](#架构总览)
- [特性](#特性)
- [快速开始](#快速开始)
- [量子示例](#量子示例)
- [示例输出](#示例输出)
- [四个示例程序](#四个示例程序)
- [命令行参考](#命令行参考)
- [汇编语言速览](#汇编语言速览)
- [交互式 TUI](#交互式-tui)
- [跨平台验证](#跨平台验证)
- [架构限制](#架构限制)
- [默认运行限制](#默认运行限制)
- [工作区结构](#工作区结构)
- [构建与测试](#构建与测试)
- [确定性与可复现性](#确定性与可复现性)
- [V0.1.0 已知限制](#v010-已知限制)
- [许可证检查](#许可证检查)
- [许可证](#许可证)

---

## 特性


- **单个二进制中的完整工具链。** 汇编、运行、反汇编、检查与交互式探索一个程序，
  无需任何外部工具。
- **经过验证的字节码容器。** `QVMB` 格式带 CRC-32 头部、除 `Code` 之外每个分区的
  校验和，以及经过边界检查的分区表。加载时会**重新验证每一条指令**，这正是
  `Code` 分区刻意不带自身校验和的原因。
- **确定性的测量。** 指定 `--seed` 后，程序在任意平台、任意次运行中都会产生相同的
  结果计数。随机性来自 ChaCha20 伪随机数生成器（`rand_chacha`）。
- **从构造上保证资源安全。** 硬性架构限制（16 个量子比特）、每发（shot）指令数
  上限（默认 1 000 000）、状态向量内存预算（默认 256 MiB）与发射数上限
  （默认 1 000 000）保证恶意或有缺陷的程序既无法挂起机器，也无法耗尽内存。
- **稳定的诊断码。** 汇编器的每个错误与警告都有稳定的代码（`E0400`、`W1100` 等）、
  源码位置、插入符（caret）片段，并在可行处附带修复提示。
- **两套前端，一个核心。** CLI 与 TUI 都是同一个 `Vm` 的薄壳，双方都不重复实现
  模拟逻辑。
- **可测试的界面。** 布局与渲染都是应用状态的纯函数，因此 TUI 可以通过 Ratatui 的
  `TestBackend` 在无终端环境下测试。

## 快速开始

要求：Rust 1.86 或更新版本（edition 2021）。

```console
$ git clone https://github.com/qvm-lite/qvm-lite
$ cd qvm-lite
$ cargo build -p qvm-cli
```

直接从源码运行内置示例：

```console
$ ./target/debug/qvm run examples/bell.qvma --shots 10000 --seed 42
```

把它汇编成字节码，检查字节码，然后执行字节码：

```console
$ ./target/debug/qvm assemble examples/bell.qvma -o bell.qbc
$ ./target/debug/qvm inspect bell.qbc
$ ./target/debug/qvm exec bell.qbc --shots 10000 --seed 42
```

启动交互式界面：

```console
$ ./target/debug/qvm tui examples/bell.qvma
```

在 Windows 上请使用 `.\target\debug\qvm.exe` 代替 `./target/debug/qvm`。

## 量子示例

<p align="center">
  <img src="docs/assets/quantum-examples.svg" alt="叠加态、Bell 态与 GHZ 态的结果分布">
</p>

叠加态、Bell 态与 GHZ 态在模拟器中的输出结果。柱状条是依据状态向量计算得到的
**精确概率**；随附的示例程序通过反复测量重现这些分布。

## 示例输出

下面是 `qvm run examples/bell.qvma --shots 10000 --seed 42` 的真实输出
（在本仓库的开发环境中抓取）：

```text
  state             count  frequency  histogram
  ---------- ------------ ----------  ----------------------------------------
  00                 5011     50.11%  ████████████████████████████████████████
  11                 4989     49.89%  ████████████████████████████████████████

Execution summary
  qubits          : 2
  shots           : 10000
  successful      : 10000
  instructions    : 70000
  seed            : 42
  elapsed         : 33.049 ms
  throughput      : 302577 shots/s
```

结果中只会出现 `00` 和 `11`，绝不会出现 `01` 或 `10`，因为两个量子比特处于纠缠
状态。全部 10 000 发都成功完成。

> **这些数字取决于种子。** `--seed 42` 在任意平台都会精确复现上述**结果计数**；换
> 一个种子，或干脆省略 `--seed`（此时会在启动时根据系统时钟、进程号和一个栈地址
> 派生新种子），都会得到不同的计数。`elapsed` 与 `throughput` 两行是实际耗时测量，
> 因此即使固定种子也会因运行而异——此处显示的取值来自某一台特定机器，仅供参照。

`--json` 以机器可读的文档给出同样的信息：

```console
$ ./target/debug/qvm run examples/bell.qvma --shots 100 --seed 42 --json
```

```json
{
  "qubits": 2,
  "shots": 100,
  "successful_shots": 100,
  "instructions": 700,
  "seed": 42,
  "elapsed_ms": 0.340100,
  "shots_per_second": 294031.167,
  "counts": {
    "11": { "count": 60, "frequency": 0.600000000000 },
    "00": { "count": 40, "frequency": 0.400000000000 }
  }
}
```

`counts` 对象在给定种子下完全可复现；`elapsed_ms` 与 `shots_per_second` 则会在
不同运行之间变化。

## 四个示例程序

四个程序都位于 [`examples/`](examples)，同时也被编译进 TUI（不带参数的
`qvm tui` 会从它们开始）。可以用 `qvm examples` 列出它们。

| 程序 | 量子比特数 | 演示内容 | 代表性结果（`--shots 1000`） |
|---|---|---|---|
| [`superposition.qvma`](examples/superposition.qvma) | 1 | 单个量子比特上的 `H`：公平抛硬币 | `0` 490 / `1` 510（`--seed 7`） |
| [`bell.qvma`](examples/bell.qvma) | 2 | Bell 态 Φ⁺：测量结果完全相关 | 只有 `00` / `11` |
| [`ghz.qvma`](examples/ghz.qvma) | 3 | 三量子比特 GHZ 态，附带一个 `BARRIER` | `000` 510 / `111` 490（`--seed 42`） |
| [`teleportation.qvma`](examples/teleportation.qvma) | 3 | 基于 `JMP_IF` + `X` 的经典反馈 | 每一发验证位都 `r0 = 1` |

**量子隐形传态** 示例传送的是*已知*状态 |1⟩（通过 `X q0` 制备）。Bob 完成经典
Bob 的修正由测量的 Bell 基比特 `r2` 经 `JMP_IF` 选择，最后的 `MEASURE q2, r0` 在每一发中都给出 `1`。
如果经典反馈出错，大约一半的发射会报告 `1`。由于反事实分支同样重要，测试套件
还会额外检查 Bob 的修正路径在每一发之间是否不同。

## 命令行参考

可执行文件名是 `qvm`（crate 为 `qvm-cli`）。运行 `qvm <子命令> --help` 可获得
权威的参数列表。

### 子命令

| 命令 | 用途 |
|---|---|
| `qvm assemble <INPUT>` | 将 `.qvma` 源文件汇编为 `.qbc` 字节码文件 |
| `qvm run <INPUT>` | 汇编并运行 `.qvma` 文件，或直接运行 `.qbc` 文件 |
| `qvm exec <INPUT>` | 运行已有的 `.qbc` 字节码文件 |
| `qvm inspect <INPUT>` | 描述 `.qbc` 文件：头部字段、元数据与指令列表 |
| `qvm tui [INPUT]` | 启动交互式终端界面 |
| `qvm examples` | 列出内置示例程序 |

`qvm run` 通过扩展名判断输入类型（`.qbc`/`.qvmb` 视为字节码，`.qvma`/`.asm`
视为源码），对未知扩展名则回退到检测 `QVMB` 四字节魔数。

### 参数

**`qvm assemble`**

| 参数 | 默认值 | 含义 |
|---|---|---|
| `-o, --output <PATH>` | `<input>.qbc` | 输出字节码路径 |
| `--deny-warnings` | 关闭 | 把警告视为错误：不写出任何文件，退出码为 `1` |
| `-v, --verbose` | 关闭 | 额外打印经典寄存器数量、格式版本与指令列表 |
| `-h, --help` | — | 打印帮助 |

**`qvm run` 与 `qvm exec`**（共享的执行参数）

| 参数 | 默认值 | 含义 |
|---|---|---|
| `-n, --shots <N>` | `1` | 独立发射（shot）数 |
| `--seed <N>` | 无 | 用于可复现测量的伪随机数种子 |
| `--max-steps <N>` | `1000000` | 每发最多执行的指令数（死循环保护） |
| `--max-memory-mb <N>` | `256` | 状态向量内存上限（MiB） |
| `--trace` | 关闭 | 打印每一条执行的指令 |
| `--state` | 关闭 | 打印最终状态向量（振幅非零的基态） |
| `--json` | 关闭 | 以 JSON 打印执行摘要 |

**`qvm inspect`**

| 参数 | 默认值 | 含义 |
|---|---|---|
| `-l, --listing` | 关闭 | 打印反汇编列表 |
| `--header` | 关闭 | 只打印头部字段与元数据，不打印列表 |
| `--json` | 关闭 | 以 JSON 打印结构信息 |

> 注意：目前文本列表默认就会打印；`--listing` 参数当前不产生效果。若要去掉列表，
> 请使用 `--header`。

**`qvm tui`**

| 参数 | 默认值 | 含义 |
|---|---|---|
| `<INPUT>`（可选位置参数） | 内置示例 | 与四个内置示例一同加载的 `.qvma` 或 `.qbc` 文件 |
| `--seed <N>` | 无 | TUI 会话中测量使用的伪随机数种子 |

### 退出码

| 退出码 | 含义 |
|---|---|
| `0` | 成功 |
| `1` | 执行或验证失败：汇编错误、非法字节码、运行时失败，或 `--deny-warnings` 且存在警告 |
| `2` | 用法错误：参数错误、未知子命令、无法读取输入或输出文件、运行配置非法 |

## 汇编语言速览

```asm
# bell.qvma — the Bell state (Phi+): (|00> + |11>) / sqrt(2)
.source "bell.qvma"
.name "bell"
.desc "Bell pair: perfectly correlated measurement outcomes"

QALLOC q0
QALLOC q1

        H q0                 ; superposition on q0
        CNOT q0, q1          ; flip q1 when q0 is |1>
        MEASURE q0, r0
        MEASURE q1, r1

HALT
```

- 每行一条指令或伪指令，之前可以写任意多个 `label:` 定义。
- 注释：`#`、`//`、`;` 到行尾；`/* ... */` 可以跨行。
- 助记符大小写不敏感（`h q0` 与 `H q0` 都会汇编为 `H q0`）。
- 跳转目标可以是标签、整数指令索引，或相对偏移 `+N` / `-N`（相对于*下一条*
  指令的地址）。
- 每个程序都必须包含 `HALT`。

完整的语法、伪指令集合与诊断码表见
[`docs/ASSEMBLY-SPEC.md`](docs/ASSEMBLY-SPEC.md)。

## 交互式 TUI

<p align="center">
  <img src="docs/assets/qvm-tui.png" alt="QVM-Lite TUI 运行 examples/teleportation.qvma">
</p>

<p align="center"><sub>
<code>qvm tui examples/teleportation.qvma</code> 按下 <code>R</code> 之后的真实控制台截图。
六个面板分别显示：汇编列表、量子态、测量直方图，以及执行轨迹——其中可见经典反馈跳转
<code>JMP_IF r2, 13</code> 被执行为 <code>JMP 14</code>。
</sub></p>


`qvm tui` 打开一个基于 **Ratatui 0.29** 与 **Crossterm 0.28** 构建的六面板界面：

| 面板 | 内容 |
|---|---|
| Header | 标题、版本、程序名、`pc n/N  \|  shot k/K  \|  MODE`、当前指令 |
| Assembly | 指令列表，程序计数器所在行带 `▶` 标记 |
| Quantum State | 概率高于阈值的基态，附带振幅与 \|a\|² |
| Measurement | 累计发射的结果直方图 |
| Execution Trace | 最近执行的指令 |
| Footer | 按键帮助与最近一次错误 |

| 按键 | 动作 |
|---|---|
| `R` | 运行程序（所有排队发射） |
| `S` | 单步执行一条指令 |
| `P` | 暂停 / 继续 |
| `E` | 切换到下一个示例程序 |
| `H` 或 `?` | 切换帮助浮层 |
| `B` | 重启当前程序 |
| `T` | 切换紧凑执行跟踪 |
| `↑` / `↓` | 滚动汇编面板 |
| `Q` 或 `Esc` | 退出并恢复终端 |

布局会随终端尺寸优雅降级：≥ 100×30 为 Full，≥ 70×20 为 Compact，≥ 40×12 为
Minimal，更小则只显示一条说明信息。终端在正常退出、发生错误以及发生 panic 时
都会恢复。

完整设计见 [`docs/TUI-DESIGN.md`](docs/TUI-DESIGN.md)。

## 跨平台验证

<p align="center">
  <img src="docs/assets/cross-platform-ci.svg" alt="Windows、Ubuntu 与 macOS 的 CI 结果">
</p>

每次推送都会在三个操作系统上通过
[GitHub Actions](https://github.com/evangel2022/QVM-Lite/actions/runs/48193404311)
运行完整测试：

| 平台 | Runner | 测试套件 | 通过测试数 | 失败数 |
|---|---|---:|---:|---:|
| Windows | `windows-latest` | 28 | **315** | 0 |
| Ubuntu | `ubuntu-latest` | 28 | **315** | 0 |
| macOS | `macos-latest` | 28 | **315** | 0 |

在每个平台上，CI 还会执行 Release 构建、`cargo fmt --check`、
`cargo clippy -- -D warnings`，并让四个示例完整走一遍
`run → assemble → exec → inspect`，再做一次相同种子的可复现性校验。

## 架构限制

这些是 ISA v1 的硬性限制，汇编器、字节码验证器与 VM 都会强制执行。

| 限制 | 取值 | 说明 |
|---|---|---|
| 量子比特（状态向量） | **16** | 2¹⁶ = 65 536 个振幅；每个振幅 2 个 `f64`，共 16 MiB |
| 量子寄存器 | **32**（`q0`..`q31`） | 由于量子比特上限，同时最多只能有 16 个存活 |
| 经典寄存器 | **64**（`r0`..`r63`） | 由一个 64 位字承载 |
| 摘要位串中的寄存器 | **16**（`r0`..`r15`） | 运行摘要只显示前 16 个经典寄存器；全部 64 个都可执行 |
| 跳转地址 | **`u16`** | 目标是指令索引，合法范围 `0..指令数-1` |
| 每个程序的指令数 | 65 536 | |
| 字节码文件大小 | 4 MiB | 加载器在分配内存前拒绝更大的文件 |

## 默认运行限制

可在运行时通过 `RunConfig` 与相应的命令行参数调整。

| 限制 | 默认值 | 命令行参数 |
|---|---|---|
| 每次运行的发射数 | 1 | `-n, --shots` |
| 每发指令数（fuel） | 1 000 000 | `--max-steps` |
| 状态向量内存预算 | 256 MiB | `--max-memory-mb` |
| 允许的最大发射数 | 1 000 000 | —（会做校验，超过则属于用法错误） |
| 保留的跟踪记录数 | 16 384（CLI，配合 `--trace`） | — |

`RunConfig.max_total_steps` 提供跨所有发射的额外全局预算；其值为 `0`
（不限制），且未暴露在命令行上。

## 工作区结构

一个包含**六个 crate** 的 Cargo 工作区：

```
qvm-lite/
├── Cargo.toml                 workspace manifest (version 0.1.0, edition 2021, Rust 1.86)
├── README.md                  this file
├── README.zh-CN.md            Simplified Chinese translation
├── CHANGELOG.md               Keep a Changelog history
├── CONTRIBUTING.md            how to build, test and contribute
├── LICENSE                    MIT
├── crates/
│   ├── qvm-isa/               opcodes, operand layouts, limits, instruction codec
│   ├── qvm-bytecode/          the QVMB container: file, sections, checksums
│   ├── qvm-assembler/         lexer, parser, symbols, semantic checks, diagnostics
│   ├── qvm-core/              state vector, gates, machine, RNG, VM, trace
│   ├── qvm-cli/               the `qvm` binary (assemble/run/exec/inspect/tui/examples)
│   └── qvm-tui/               Ratatui + Crossterm interface
├── docs/                      normative specifications
└── examples/                  superposition, bell, ghz, teleportation
```

| Crate | 依赖 |
|---|---|
| `qvm-isa` | *（无）* |
| `qvm-bytecode` | `qvm-isa`, `thiserror` |
| `qvm-assembler` | `qvm-isa`, `qvm-bytecode` |
| `qvm-core` | `qvm-isa`, `qvm-bytecode`, `rand`, `rand_chacha`, `thiserror` |
| `qvm-cli` | `qvm-isa`, `qvm-bytecode`, `qvm-assembler`, `qvm-core`, `qvm-tui`, `clap` |
| `qvm-tui` | `qvm-isa`, `qvm-bytecode`, `qvm-assembler`, `qvm-core`, `ratatui`, `crossterm` |

数据单向流动：汇编文本 → `qvm-assembler` → `qvm-bytecode` 的 `Program` →
`qvm-core` 的 `Vm` → CLI/TUI 展示。详见
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)。

## 构建与测试

```console
$ cargo build                     # build every crate (debug)
$ cargo build --release -p qvm-cli
$ cargo test                      # run the test suites
$ cargo clippy --all-targets
$ cargo fmt --check
```

release 配置为 `opt-level = 3`、thin LTO、单 codegen unit；即使在 dev 配置下，
依赖也以 `opt-level = 2` 编译，以保持 `cargo test` 与 `cargo clippy` 的速度。

本环境中的测试状态（Windows，debug 配置，撰写本文档时）：`qvm-isa` 通过 17 个、
`qvm-bytecode` 通过 14 个、`qvm-core` 通过 77 个、`qvm-cli` 通过 18 个、
`qvm-tui` 通过 32 个。`qvm-assembler` 报告 45 个通过、1 个失败：
`assembler::tests::aliases_and_constants_work` 失败，因为其测试夹具在被
`JMP_IF RES, end` 读取 `r0` 之前从未写入过 `r0`，链接器现在将其报告为 `E0404`。
这是过时的测试夹具而非文档问题，已单独跟踪——见
[`CONTRIBUTING.md`](CONTRIBUTING.md#known-failing-test)。

## 确定性与可复现性

- 测量结果来自 `rand_chacha::ChaCha20Rng`，以 `seed_from_u64(--seed)` 初始化。
  相同的种子在任意平台都会产生相同的 `[0, 1)` `f64` 序列，因此结果计数可复现。
- 每一发都会把量子机器重置为 |0…0⟩、清空经典寄存器并重置程序计数器；只有累计
  计数与计时统计会延续。因此各发在统计上相互独立。
- 未指定 `--seed` 时，会在启动时根据系统时钟、进程号与一个栈地址派生种子。摘要
  会打印实际使用的种子，从而可以重放该次运行。
- 字节码编码是确定性的：同一份源码汇编两次会产生逐字节相同的输出（没有时间戳，
  也没有哈希顺序）。
- 实际耗时字段（`elapsed`、`throughput`、`elapsed_ms`、`shots_per_second`）
  天然会随运行不同。

## V0.1.0 已知限制

- **没有动态量子比特复用。** `QFREE` 释放的是寄存器*名称*，而不是物理量子比特：
  量子比特会被追加到状态向量中，并且在发射结束前永不回收。如果一个程序在同一发
  中执行的 `QALLOC` 超过 16 次，即使中途释放了寄存器，也会耗尽量子比特池。
  （`QRESET` 会先释放再分配，因此同样会消耗一个新的量子比特。）
- **最多 16 个量子比特。**
- **不支持 OpenQASM 导入或导出。**
- **没有 GPU 加速**——执行在 CPU 上单线程进行。
- **TUI 没有编辑器**；它只可视化程序，不编辑程序。
- **经典寄存器是单个比特**——没有算术、没有按位组合、没有可变宽度寄存器。
- **没有中断与异常**——执行只能通过 `HALT` 停止；运行越过程序末尾（属于错误）、
  耗尽 fuel 预算或发生运行时错误也会停止。

## 许可证检查

QVM-Lite V0.1.0 的依赖许可证已经过审计，与本项目的 MIT 许可证兼容：

| 依赖 | 版本（工作区） | 许可证 |
|---|---|---|
| `clap` | 4.6 | MIT OR Apache-2.0 |
| `ratatui` | 0.29 | MIT |
| `crossterm` | 0.28 | MIT |
| `rand` / `rand_chacha` | 0.9 | MIT OR Apache-2.0 |
| `thiserror` | 2 | MIT OR Apache-2.0 |

以上均为宽松许可证；因此以 MIT 许可证分发 QVM-Lite 与每一个直接依赖都兼容。

关于完整传递依赖树的详细、自动生成的审计，请参见
[`docs/VALIDATION.md`](docs/VALIDATION.md)。该文档与本 README 分开维护。

## 许可证

QVM-Lite 依据 MIT 许可证的条款分发。见 [`LICENSE`](LICENSE)。
Copyright © 2026 QVM-Lite Contributors。
