# 上游基线与兼容性记录

## 1. 上游来源

本仓库是 `tg-rcore-tutorial` 的教学改造版本，主要参考章节：

| 章节 | 子仓库 commit（来自 `.gitrepo`） | 用途 |
| --- | --- | --- |
| ch4 | `26676e54625f7c4a799b9b0b7386c9895541e9b0` | lab01、lab02 基线 |
| ch5 | `abe39942e5ae1f2b83a7468d17dca01134cdfec4` | lab03 基线（已有，不修改） |
| ch6 | `1c32714b4b48bfcd3ae6dce6ec674b680b520303` | lab04 基线 |
| ch8 | `4d5bc99a904bc3eeda4191a1ba6506fec7b8ec73` | lab05 基线 |

上游仓库：<https://github.com/rcore-os/tg-rcore-tutorial>（`test` 分支）。
本环境不修改 `lab03/` 的代码与文档；如果上游更新，应以固定 commit 重新生成补丁。

## 2. 共享环境修复

在 Rust 1.100 / edition 2024 下验证时发现：

`tg-rcore-tutorial-syscall/src/user.rs` 的 `ecall` 内联汇编位于 `unsafe fn`
函数体中，但没有显式 `unsafe {}` 块。新版 Rust 将其作为
`unsafe_op_in_unsafe_fn` 告警，而该 crate 开启了 `#![deny(warnings)]`，
导致**从干净缓存构建用户程序**失败。

本环境将 7 处 `asm!("ecall", ...)` 包入显式 `unsafe {}` 块。该修改：

- 不改变系统调用的指令或参数约定；
- 只影响编译期告警；
- 对所有章节（包括 lab03 使用的 Ch5 基础）都适用；
- 已用 lab01/02/04/05 的演示与回归验证。

## 3. 本地验证环境

- Rust: 1.100.1
- QEMU: 8.2.3
- `riscv64gc-unknown-none-elf`
- 目标平台：QEMU `virt`
- 运行模式：`cargo run`（单核，无 KVM）

## 4. 补丁重生成方法

若修改了某个 lab 的 `kernel/` 或 `user/` 生成目录，必须回到**未打补丁的基线**重新
生成 `base.patch`，不要把生成目录直接提交。推荐流程：

```bash
tmp=$(mktemp -d)
cp -a tg-rcore-tutorial-ch4 "$tmp/"
cd "$tmp"
# 修改 tg-rcore-tutorial-ch4/src/... 后，与仓库中的基线比较
# 生成 diff --git 形式并保存为 EduOS/lab01/base.patch
```

`apply.sh` 使用 `git apply -p2 --directory=<tmp>` 应用补丁；用户侧自定义程序放在
`user_src/`，由 `apply.sh` 复制到生成目录，不进入内核补丁。

## 5. 版本边界

- 上游 README 中的 `test` 是分支名；本环境以当前仓库中 `.gitrepo` 记录的 commit
  为准。重新克隆上游后，commit 可能变化，本环境不保证与未来上游兼容。
- 新增的内核行为（事件环、LAZY mmap、延迟回收、统一资源账本）不与上游 API 完全
  一致；它们是教学扩展，不是上游 PR。

## 6. 基础章节保护

本项目**不修改** `tg-rcore-tutorial-ch3`～`tg-rcore-tutorial-ch8` 中的
`src/`、README、exercise、test.sh、Cargo.toml 等教学源文件。所有新实验都通过
`EduOS/labNN/apply.sh` 复制到生成的 `kernel/` 后再应用 `base.patch`，不会把
修改写回基础章节。

验证方法：

```bash
bash EduOS/check_base.sh
```

该脚本对 111 个基础章节文件做 SHA-256 校验（清单在 `EduOS/base_sha256.txt`）。
构建时生成的 `target/`、`Cargo.lock`、自动拉取的 `tg-rcore-tutorial-user/`
不在清单内；当前工作区已清理这些临时产物。

唯一不属于基础章节、但位于仓库基础组件中的修改是
`tg-rcore-tutorial-syscall/src/user.rs`：为 Rust 1.100 / edition 2024 的
`unsafe_op_in_unsafe_fn` 规则，给 7 处 `ecall` 内联汇编增加显式 `unsafe {}`。
它不改变指令、参数和返回值，只消除编译告警；可审查的补丁在
`EduOS/patches/rust2024-syscall-compat.patch`。如需把这条也回退，可在
`EduOS` 的构建脚本中设置 `RUSTFLAGS="-A unsafe_op_in_unsafe_fn"`，但 Lab03
的干净重编译同样依赖此兼容性处理。
