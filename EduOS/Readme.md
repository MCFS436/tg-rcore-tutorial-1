<<<<<<< HEAD
# EduOS：面向学生自主学习的 RISC-V 操作系统内核实验环境

EduOS 不是另起炉灶的新内核，而是在课程已使用的 `tg-rcore-tutorial` 之上做二次设计：
保留可运行的内核骨架与自动化测例，把“学生需要观察、修改、解释、对比”的部分
重新组织成五个实验，并为每个实验补齐设计文档、参考答案、可重复运行的脚本和回归验证。

当前版本包含：

- `lab01`：安全系统调用与内核事件环（Ch4 基线）
- `lab02`：基于缺页异常的按需分页与统计（Ch4 基线）
- `lab03`：FIFO / Stride 调度比较与回放（Ch5 基线，已用另一种思路搭建；本版本不改动）
- `lab04`：文件生命周期管理与延迟回收（Ch6 基线）
- `lab05`：统一资源账本、死锁检测与线程退出清理（Ch8 基线）

设计总结、学习路径、评估方案与三方对比见
[教学设计总结报告](教学设计总结报告.md)。

## 1. 环境要求

- Rust stable，目标 `riscv64gc-unknown-none-elf`
- `qemu-system-riscv64`（建议 ≥ 7.0）
- `git`（应用补丁用）
- 可选：`cargo-binutils`、`cargo-clone`

本环境在 Linux、Rust 1.100.1、QEMU 8.2.3 下验证。若使用更老的 Rust，Rust 2024
对 `unsafe_op_in_unsafe_fn` 的行为不同，可能看不到本环境中修复的告警；建议使用
较新的 stable，或显式固定与课程一致的版本。

## 2. 目录约定

```text
EduOS/
├── Readme.md                 本文件
├── 教学设计总结报告.md        设计、实现、评估与对比
├── UPSTREAM.md               上游版本、共享兼容性、基础章节保护
├── check_base.sh             ch3～ch8 基础章节 SHA-256 校验
├── base_sha256.txt           基础章节文件清单
├── patches/                  共享兼容性补丁存档
├── docs/                     知识点地图、评估方案、AI 协作模板
├── lab01/
│   ├── README.md             实验说明
│   ├── solution.md           参考答案与思考题
│   ├── apply.sh              复制基线并应用补丁
│   ├── run.sh                demo / regression
│   ├── check.sh              自动检查并保留日志
│   ├── base.patch            内核侧参考实现
│   └── user_src/             自定义用户程序与 cases.toml
├── lab02/                    同上
├── lab03/                    FIFO/Stride 调度比较（已有）
├── lab04/                    同上
└── lab05/                    同上
```

`apply.sh` 生成的 `kernel/`、`user/` 以及运行日志不纳入版本控制；
需要重装时删除对应目录再运行 `apply.sh`。

## 3. 五分钟上手

在仓库根目录执行（以 Lab02 为例）：

```bash
bash EduOS/lab02/apply.sh     # 复制 Ch4 基线并应用按需分页补丁
bash EduOS/lab02/run.sh demo  # 运行自定义演示
bash EduOS/lab02/check.sh all # 演示 + 上游回归
```

Lab01/04/05 的命令完全相同，只替换目录名。Lab03 使用它原有的方式：

```bash
bash EduOS/lab03/apply.sh
bash EduOS/lab03/run.sh fifo   > fifo.log
bash EduOS/lab03/run.sh stride > stride.log
```

详细观察方法见各 `README.md`。

## 4. 五个实验的定位

| 实验 | 核心问题 | 新增机制 | 主要观察 | 难度 |
| --- | --- | --- | --- | --- |
| lab01 | 用户指针为什么不能直接解引用？ | usercopy、事件环、系统调用观测 | 非法地址返回 -1、跨页复制、逐事件轨迹 | 中等 |
| lab02 | 虚拟内存为什么可以“先预约、后分配”？ | LAZY mmap、缺页异常、VmStats | 100 MiB 预约只驻留少量页 | 较难 |
| lab03 | 不同调度策略如何影响运行时间？ | FIFO/Stride 回放、调度日志、可视化 | 优先级与调度次数、stride 间隔 | 中等 |
| lab04 | 文件没有路径了还能读吗？何时回收？ | open_count、孤儿 inode、延迟回收 | nlink、旧 fd 可读、inode 复用 | 较难 |
| lab05 | 混合资源怎样形成环？线程死了资源怎么办？ | 统一资源号、退出清理、资源快照 | `-0xDEAD`、资源关系、持锁线程退出 | 挑战 |

每个实验都遵循同一结构：

```text
背景与问题 → 理论知识点 → 源码地图 → 任务 → 提示 → 运行 → 验收 → 思考题 → 进步挑战
```

## 4.1 基础章节保护

本项目不改写 `tg-rcore-tutorial-ch3`～`ch8` 的源文件。可以运行：

```bash
bash EduOS/check_base.sh
```

校验清单包含 111 个基础章节文件。实验改动全部位于 `EduOS/labNN` 的补丁中，
由 `apply.sh` 应用到复制出的 `kernel/`。唯一的共享 crate 兼容性修复是
`tg-rcore-tutorial-syscall/src/user.rs` 的 7 处显式 `unsafe`，补丁存档见
`EduOS/patches/rust2024-syscall-compat.patch`，原因见 [UPSTREAM.md](UPSTREAM.md)。

## 5. 自动检查与回归

`check.sh` 做两件事：

1. 运行自定义演示，检查关键标记（如 `Lab02 OK`）；
2. 运行上游 `exercise` 测例，检查原有功能没有回归。

回归规模：

| 实验 | 上游回归测例数 | 自定义程序 |
| --- | ---: | --- |
| lab01 | 10 | `lab01_observe`、`lab01_isolation` |
| lab02 | 10 | `lab02_demand` |
| lab03 | 原有 fifo/stride 回放 | FIFO/Stride 两组日志 |
| lab04 | 33 | `lab04_filelife` |
| lab05 | 26 | `lab05_resources` |

`check.sh` 会把最近一次输出保存为 `last-demo.log`、`last-regression.log`，方便学生
在报告里引用真实结果，而不是凭截图填写。

## 6. 学习方式建议

1. **先读，再跑**：先看 `README.md` 的"源码地图"，再打开 `kernel/src/` 对应文件；
2. **先跑基线，再改代码**：先执行 `run.sh demo` 看参考实现如何工作，再尝试在自己的
   分支上实现；
3. **保留失败证据**：把 panic、`StorePageFault`、`-0xDEAD`、错误 inode 号等保存下来，
   它们比"最后编译通过"更能说明你理解了内核；
4. **每个观察都对应一个概念**：事件环对应特权级/系统调用，`resident=0` 对应虚拟内存，
   `ino` 复用对应引用计数，`[RES]` 快照对应资源分配图；
5. **用回归保护自己**：功能完成不等于实验完成，原有测例必须继续通过。

## 7. AI 协作规范（建议）

AI 可以承担四类角色，但不应替代学生做决定：

| 角色 | 建议提问方式 | 学生必须做的事 |
| --- | --- | --- |
| 理论教师 | "请用页表遍历解释为什么 U 位必要" | 用自己的话复述，找出反例 |
| 源码助手 | "指出从 ecall 到 Trace::trace 的调用链" | 打开源码核对行号 |
| 调试助手 | "这段 panic 的 stval/sepc 说明什么" | 跑一次，保留日志，验证原因 |
| 代码审查员 | "检查 A/B/C 场景下 open_count 是否配对" | 写出反例，补测试 |

每次实验至少记录：

```text
现象 / 失败日志
→ 我的假设
→ 向 AI 提的问题
→ AI 建议
→ 我接受或拒绝的原因
→ 实际修改
→ 重新验证结果
```

这既是学习证据，也能避免"让 AI 写完整答案、自己只粘贴"的空心化。

## 8. 评估入口

报告中的学习效率评估使用五维指数：

```text
LEI = 0.25 K + 0.20 I + 0.20 D + 0.20 T + 0.15 Q
```

- `K`：理论前后测提升（归一化）；
- `I`：独立完成的任务比例；
- `D`：同难度 Bug 定位效率；
- `T`：迁移到未见任务的能力；
- `Q`：代码质量/回归/边界测试。

详细测量方法、目标值、三方对比与"哪些数还没有实测"见
[教学设计总结报告](教学设计总结报告.md) 第 7～8 节，以及
[学习效率评估方案](docs/学习效率评估方案.md)。本环境不把"代码能跑"直接等同于
"学会了"，也不把开发者的自评当作学生对照实验的结论。

## 9. 与上游、参考蓝图的关系

- 上游基础：`tg-rcore-tutorial`（GPL-3.0），保留其章节、README、测试与版权信息；
- 参考蓝图：本题提供的《优化实验总结报告》中对五个实验的建议；
- EduOS 的实现选择：保留原内核框架与测例，新增 lab01/02/04/05 的参考实现与用户
  测试；lab03 沿用已有的 FIFO/Stride 方案，不修改。

上游版本与共享兼容性修改记录见 [UPSTREAM.md](UPSTREAM.md)。

## 10. 已知边界

- 实验面向单处理器 QEMU `virt`；多核、TLB shootdown、页表锁尚未实现；
- Lab05 仍是"教学启发式"的安全性检查，不是完整最大需求银行家算法；
- Lab04 的 fork 复制 `FileHandle`/偏移，与 POSIX 的共享打开文件描述不完全相同；
- Lab01 的 `trace` 事件记录过滤了 trace 自身，换取确定性查询；
- 缺少真实的课堂前后测数据；报告中相关数值明确标注为"待采集"或"本地样本"。

这些边界不是缺陷清单，而是下一步实验与课程研究的问题入口。

## 11. 许可证与致谢

本仓库基于 GPL-3.0 的上游教材代码。所有派生文件保留原版权声明与许可证；
新增实验文档与测试同样按兼容方式发布。感谢 `rcore-os` / `tg-rcore-tutorial`
社区提供的基线与教学素材。
=======
本路径为自主设计的操作系统内核练习仓库
>>>>>>> origin/main
