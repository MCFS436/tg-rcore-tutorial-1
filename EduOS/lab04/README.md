# Lab04 文件生命周期管理与延迟回收

> 基础章节：Ch6 文件系统（easy-fs）  
> 难度：较难  
> 建议学时：6～8 学时  
> 形式：文件操作 → 观察 nlink 与 ino → 用 inode 复用证明回收

## 1. 实验背景

Ch6 已经实现了 `open`/`close`、硬链接 `linkat`、`unlinkat` 和 `fstat`。在那些
实现里，`unlink` 只看磁盘 inode 的 `nlink`，一旦归零就立即回收数据块和 inode。

但在真实文件系统中，“目录项不再指向 inode”和“inode 不再被任何打开文件使用”
是两件事。一个仍然打开的文件可以被 `unlink`，之后：

- 通过旧路径已经无法打开它；
- 通过旧的文件描述符（fd）仍然可以读写它；
- 只有最后一个打开引用关闭时，inode 和数据块才能真正回收。

本实验要求把这两种引用区分开，并实现**孤儿 inode（orphan inode）的延迟回收**。

## 2. 你将掌握

| 理论概念 | 在本实验中的落点 | 可观察结果 |
| --- | --- | --- |
| inode / 目录项 | `nlink` 记录目录项引用数 | `fstat` 的 `nlink` |
| 硬链接 | 两个目录项指向同一 inode | `ino` 相同、`nlink=2` |
| 文件描述符表 | 每个 fd 持有一个 `FileHandle` | `close` 后 fd 无效 |
| 打开引用 | 运行时 `open_count`，不在磁盘上 | 最后一个 fd 关闭才回收 |
| 引用计数与生命周期 | `nlink==0 && open_count==0` | 新建文件复用旧 `ino` |
| fork 继承 fd | 子进程复制 fd 表 | 子进程关闭不提前回收 |
| 资源回收 | 释放数据块、索引块、inode 位图 | 后续文件可复用 inode |

## 3. 实验任务

1. 在 easy-fs 的 VFS 层增加运行时打开引用计数；
2. `FileHandle::new` 与 `FileHandle::clone` 增加打开引用；
3. `FileHandle::drop` 释放打开引用，并在“最后一个打开引用关闭”时尝试回收；
4. 修改 `unlink`：`nlink` 归零但仍有打开引用时，只解除目录项，不回收；
5. 让 `fork` 复制文件描述符表时正确增加打开引用；
6. 让最后一个 `close` 触发 `reclaim_if_unlinked`；
7. 不改变原有 Ch6 `exercise` 测例的语义；
8. 用 `fstat` 的 `ino` 复用证明 inode 确实被回收，而不是永久泄漏。

本实验不新增系统调用。打开引用是内核运行态；磁盘只需要保留原有的 `nlink`。

## 4. 源码地图

```
kernel/tg-rcore-tutorial-easy-fs/src/
├── file.rs    FileHandle 的 new/Clone/Drop
└── vfs.rs     Inode、OPEN_FILES、acquire_open/release_open、unlink、reclaim_if_unlinked
```

推荐阅读顺序：

1. `vfs.rs` 的 `Inode::unlink`：先看原始“nlink 归零立即回收”的逻辑；
2. `file.rs` 的 `FileHandle`：看它持有什么、复制时发生什么；
3. `vfs.rs` 的 `OPEN_FILES` 与 `Inode::release_open`：理解“运行时打开引用”；
4. `main.rs` 的 `fork`/`close`：看 fd 表复制与 fd 删除如何影响文件句柄。

## 5. 实现提示

1. **`FileHandle` 原本派生 `Clone`**。派生实现只会复制 `Arc<Inode>`，不会增加
   打开引用；必须手写 `Clone`，并在其中调用 `inode.acquire_open()`。
2. **`Drop` 里不能再持有文件系统锁**。`release_open` 先更新打开计数，只有最后
   一个引用才进入回收路径；回收路径再获取文件系统锁和块缓存锁。
3. **回收前重新读一次 `nlink`**。`unlink` 和 `close` 的相对顺序可能不同；
   在锁内再读一次，避免“已经被回收的 inode 又被释放一次”。
4. **不要把 `open_count` 放进 `DiskInode`**。它只属于当前运行的内核，重新
   启动后没有意义；磁盘应有的状态是 `nlink`。
5. **注意临时 `Arc` 的析构**。`FS.open` 返回 `Arc<FileHandle>`，`main` 把它
   `clone()` 进 `fd_table` 后临时 `Arc` 会 drop；此时 `open_count` 从 2 变回 1，
   不应误回收有目录项的文件。
6. **测试用 inode 复用做“黑盒证明”**。easy-fs 的 inode 位图从低到高找第一个
   空闲位；创建 A、关闭 A、再创建 C，若 `C.ino == A.ino`，就可以推断 A 已被
   回收。测试中同时创建 B，用来排除“根本没有回收、只是碰巧编号相同”。
7. **fork 会增加打开引用**。子进程复制 fd 表后，父子两个 `FileHandle` 指向同一
   inode；子进程关闭只减少一个引用。参考测试在子进程关闭后由父进程继续读取。

## 6. 运行与验收

```bash
bash EduOS/lab04/apply.sh
bash EduOS/lab04/run.sh demo
bash EduOS/lab04/check.sh all
```

演示应包含：

```text
[L4] unlinked-but-open inode 3 is still readable (nlink=0)
[L4] after last close, recreated file reused inode 3 (B used 4)
[L4] child close did not reclaim inode 5; parent fd still reads
[L4] after parent close, recreated file reused inode 5
[L4] hardlink removal + last close reclaimed inode 6
Lab04 OK: open references delay inode reclamation across unlink and fork
```

回归应包含：

```text
Usertests: Test ch6_file2 in Process ... exited with code 0
Usertests: Test ch6_file3 in Process ... exited with code 0
ch6 Usertests passed!
```

## 7. 思考题

1. 为什么 `open_count` 不应该写入磁盘 inode 的持久化结构？
2. `nlink` 和 `open_count` 各回答什么问题？在什么情况下它们的值会不相等？
3. 如果 `FileHandle` 继续使用派生的 `Clone`，fork 后会发生什么？请沿“子进程关闭”和“父进程继续读”两条路径说明。
4. `unlink` 时若仍有 fd 打开，立即释放数据块会造成哪些后果？
5. 为什么子进程关闭 fd 后，父进程的 fd 仍能读取？这对应什么引用计数变化？
6. 为什么创建 C 时复用了 A 的 inode 就能证明 A 被回收？这个证明依赖哪些分配器性质？
7. 如果一个文件被打开、unlink，然后进程执行 `exec`，fd 会怎样？Ch6 的实现是否保留它？
8. 为什么回收前要在文件系统锁内再读一次 `nlink`？如果不读，可能在哪两个操作的先后顺序下出错？
9. Ch6 没有 `dup`。如果要实现 `dup`，它应该增加 inode 的打开引用，还是只复制 fd 表项？请解释。
10. 断电后可能留下 `nlink=0` 但 inode/数据块尚未回收的孤儿；下一次启动应如何发现并修复？这需要什么工具或机制？

答案见 [solution.md](solution.md)。

## 8. 进阶挑战

- 实现 `dup`/`dup3`，区分“文件描述符”和“打开文件描述”两层引用；
- 实现 `O_CLOEXEC`，在 exec 时自动关闭指定 fd；
- 实现异步/延迟回收队列，由后台线程完成真实释放；
- 在 `fstat` 中引入“orphaned”运行时标志；
- 设计崩溃一致性实验：在 unlink/close 各阶段注入断电，启动时做 fsck 修复；
- 增加文件系统统计：打开句柄数、孤儿 inode 数、已回收 inode 数、空闲块数。

## 9. 与参考实验环境的关系

参考建议把 Lab04 定位为“打开文件生命周期 + 延迟回收”。本实现：

- 用 easy-fs 内部运行时表实现，不增加系统调用；
- 区分磁盘 `nlink` 与运行时 `open_count`；
- 处理 `fork` 继承、子进程关闭和父进程继续读取；
- 用 inode 编号复用做可自动断言的验收，而不是只依赖日志；
- 保留原有硬链接与文件测例，并让 Ch6 完整回归通过。

## 10. 常见错误与排查

| 现象 | 可能原因 | 排查方法 |
| --- | --- | --- |
| fork 后父进程读不到数据 | `FileHandle::clone` 没有增加打开引用，子进程关闭时提前回收 | 检查 `Clone` 是否手写 |
| inode 永远不复用 | 最后一个 close 没有调用回收 | 在 `release_open` 最后打印/断点 |
| `assert!(mutex_inner.locked)` 一类断言 | 对已经回收/解锁的资源再次释放 | 检查 `nlink` 与打开计数的时序 |
| 回归出现 inode 泄漏 | `unlink` 直接回收，或 close 后没有回收 | 运行 mass open/unlink 测例 |
| 测试误判复用 | 没有先创建 B 排除“垃圾 inode 已被回收” | 按参考测试的 A/B/C 顺序 |

## 11. AI 协作建议

- 让 AI 先画“unlink/close/fork 三个操作的时间线”，再写代码；
- 要求 AI 解释“为什么派生 Clone 不够”，并给出一个失败测试；
- 记录你如何用 `ino` 复用验证回收；
- 让 AI 检查 `Drop` 路径是否可能重复加锁；
- 对比 AI 的“全局打开表”与“按 inode 引用”方案，说明取舍。
