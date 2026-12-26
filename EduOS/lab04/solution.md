# Lab04 参考答案与思考题解答

## 一、实现结构

### 1. 运行时打开引用表

`vfs.rs` 增加：

```rust
static OPEN_FILES: Mutex<BTreeMap<u32, u16>> = Mutex::new(BTreeMap::new());
```

它只存在于内存，键是 inode 编号，值是该 inode 当前被多少个 `FileHandle`
持有。`Inode` 提供：

- `acquire_open()`：打开引用 +1；
- `release_open()`：打开引用 -1；归零时调用 `reclaim_if_unlinked()`；
- `reclaim_if_unlinked()`：若 `nlink == 0`，释放数据块、索引块和 inode。

### 2. FileHandle 的生命周期

原来的 `#[derive(Clone)]` 不够，因为派生克隆只复制 `Arc<Inode>`。本实现：

```text
FileHandle::new     → inode.acquire_open() + 1
FileHandle::clone   → inode.acquire_open() + 1
FileHandle::drop    → inode.release_open() - 1，必要时回收
```

`FileHandle::new` 对应一次 `open`；`clone` 对应 `fork` 复制 fd 表或未来的
`dup`。`FileHandle::empty` 没有 inode，不会触碰打开引用表。

### 3. unlink 的延迟回收

```text
删除目录项
→ nlink -= 1
→ if nlink == 0 && open_count == 0
     释放数据块 + 释放 inode
   else if nlink == 0
     保留 inode，等待最后一个 close
```

`reclaim_if_unlinked` 在文件系统锁内再次读取 `nlink`，避免重复释放。

### 4. 测试设计

测试文件 `lab04_filelife` 用三个黑盒证据：

1. `unlink` 后 `open(path)` 失败，但旧 fd 仍能读出原内容；
2. 旧 fd 打开期间创建 B，B 的 `ino` 不等于 A；关闭 A 后创建 C，C 的 `ino`
   等于 A；
3. `fork` 后子进程关闭 fd，父进程仍能读；父进程关闭后创建的新文件复用
   D 的 inode；硬链接场景同样验证。

这里依赖 easy-fs 的 inode 位图“从低位找第一个空闲位”的分配策略。测试同时
创建 B 作为对照，排除“C 只是碰巧拿到相同编号但 A 没回收”的误判。

## 二、思考题答案

### 1. 为什么 open_count 不写入磁盘？

打开引用是“当前这台机器上现在有多少个句柄指向它”，重启后清零；磁盘只需要
保留“有多少个目录项指向它”的 `nlink`。把运行时引用写盘会让文件系统状态依赖
一次断电，且不同挂载实例会互相覆盖。

### 2. nlink 与 open_count 的区别

- `nlink`：持久化，表示目录项引用数；`linkat` +1，`unlinkat` -1。
- `open_count`：运行时，表示当前打开的句柄数；`open`/`fork`/`dup` 增加，
  `close`/进程退出减少。

不相等的情况：

- 一个文件有两个目录项（`nlink=2`）但只打开一次（`open_count=1`）；
- 文件已被 unlink（`nlink=0`）但还有进程打开（`open_count>0`）。

### 3. 派生 Clone 会怎样？

`fork` 复制 fd 表时若使用派生 Clone，子进程的 `FileHandle` 虽然也指向同一个
`Arc<Inode>`，但 `open_count` 没有增加。子进程关闭 fd 时，`open_count` 从 1
减到 0，触发回收；此时父进程的 fd 仍以为自己打开着文件，继续读就会访问已经
被释放的 inode/数据块。测试中会出现“父进程读取失败或读到垃圾”。

正确做法是手写 Clone，调用 `acquire_open`。

### 4. unlink 时立即释放数据块的后果

1. 旧 fd 的 `read_at` 会访问已释放的块；
2. 如果块很快被另一个文件复用，旧 fd 会读到别的文件的数据；
3. inode 位图/数据位图可能被重复分配；
4. 如果还有子进程持有 fd，问题会在任意时刻出现，极难定位。

### 5. 子进程关闭为什么父进程还能读？

`fork` 把父进程的 `FileHandle` clone 到子进程 fd 表，`open_count` 从 1 变 2。
子进程 `close` 后减到 1，只减少引用，不触发回收；父进程的 fd 仍然合法。
父进程 `close` 后再减到 0，才满足回收条件。

### 6. 为什么 inode 复用能证明回收？

easy-fs 的 inode 位图 `alloc` 从第 0 位开始寻找第一个 0 位。测试顺序：

```text
创建 A（拿 ino=x）
创建 B（拿 ino=y，x<y）
close A
创建 C
```

若 A 未回收，C 应拿到 y 之后的编号，不可能等于 x；若 A 已回收，x 是最低位
空闲，C 应拿到 x。测试同时检查 B 的编号，使这个推理在“分配器按最低空闲位”
这一公开策略下成立。

这个证明依赖分配器策略；如果换成随机分配/伙伴分配，就不能只看编号，需要
查询空闲 inode 数或引入统计接口。

### 7. exec 会怎样？

Ch6 的 `Process::exec` 只替换地址空间和主线程上下文，**保留 fd_table**。
因此被打开、unlinked 的文件在 exec 后仍由原 fd 持有；只有当新程序关闭它或
进程退出时才释放。这与 POSIX 的“fd 默认跨 exec 保留、O_CLOEXEC 才关闭”在
方向上一致，但 Ch6 没有实现 `O_CLOEXEC`。

### 8. 为什么回收前要在锁内重读 nlink？

可能存在两种顺序：

- unlink 先看到 open_count>0，选择不回收；随后 close 才回收；
- close 先看到 nlink>0，不回收；随后 unlink 发现 open_count=0，立即回收。

如果 `release_open` 在无锁状态下先读到 nlink=0，再准备回收，此时另一个操作
可能已经完成了回收；再释放一次会导致位图/数据块双重释放。锁内重读可以把
“检查 + 回收”变成同一临界区。

### 9. dup 应该增加什么引用？

POSIX 中 `dup` 让两个 fd 指向同一个**打开文件描述**（共享偏移和状态）。本实验
的 `FileHandle` 近似“打开文件描述”：
- 如果实现目标是共享偏移，应让两个 fd 共享同一个 `FileHandle`（例如 `Arc`），
  `open_count` 只对应一个打开文件描述，而不是每个 fd；
- 如果仿照当前 `fork` 的简化实现（直接 clone `FileHandle`，偏移各一份），
  则需要增加打开引用，并在 `Drop` 时减少。

本实验选择后者，并在报告中明确指出“Ch6 的 fork 复制 FileHandle/offset，不
完全等价于 POSIX 的共享 open file description”。更好的设计是把
“fd 表项 → 打开文件描述 → inode”做成三层引用。

### 10. 断电后的孤儿 inode

磁盘上可能出现 `nlink=0` 但 inode 位图仍置位、数据块未回收的状态。下一次
启动需要 `fsck` 类工具：

- 扫描目录树，统计每个 inode 的真实目录项引用；
- 与磁盘 `nlink` 对比；
- 对 `nlink=0` 且无人引用的 inode 回收数据块和 inode；
- 对 `nlink>0` 但目录项缺失的情况报告损坏（或按策略修复）。

这要求文件系统布局、位图和 inode 结构可被离线工具读取；easy-fs 的
`EasyFileSystem::open` 可以直接做这件事，但当前没有实现 `fsck`。

## 三、实测数据

`check.sh all` 输出：

```text
Lab04 demo 通过
Lab04 regression 通过
```

演示输出：

```text
[L4] unlinked-but-open inode 3 is still readable (nlink=0)
[L4] after last close, recreated file reused inode 3 (B used 4)
[L4] child close did not reclaim inode 5; parent fd still reads
[L4] after parent close, recreated file reused inode 5
[L4] hardlink removal + last close reclaimed inode 6
Lab04 OK: open references delay inode reclamation across unlink and fork
```

回归中 `ch6_file2`、`ch6_file3` 等原有硬链接/文件测例均退出码 0，最后输出
`ch6 Usertests passed!`。

## 四、已知限制

- `open_count` 使用 `BTreeMap` 全局表，单处理器下安全；多核需要锁/原子化；
- `fork` 复制 `FileHandle` 而不是共享打开文件描述，偏移语义与 POSIX 不同；
- 没有 `dup`、`O_CLOEXEC`、异步回收；
- 进程异常退出时依赖 `fd_table` 的 Drop 自动释放，未实现 robust file handle；
- 断电一致性未实现，需要 fsck；
- 没有统计接口，回收只能用 inode 编号复用和日志间接验证。

这些限制可以作为“VFS 打开文件抽象”“延迟回收线程”“fsck”三个后续实验。
