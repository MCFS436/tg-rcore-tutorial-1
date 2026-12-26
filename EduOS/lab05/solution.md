# Lab05 参考答案与思考题解答

## 一、实现结构

### 1. 统一资源编码

`deadlock.rs` 提供：

```rust
mutex_resource(id)     = id << 1          // 偶数
semaphore_resource(id) = (id << 1) | 1    // 奇数
resource_index(res)    = res >> 1
resource_is_semaphore(res) = res & 1 != 0
```

`Process` 只保留一个 `resource_detector`。创建 mutex 时登记容量 1，创建
semaphore 时登记容量 `res_count`；所有 grant/need/release/transfer 都用编码后
的资源号。

### 2. 线程退出清理

`Process::cleanup_thread(tid)`：

1. 从 detector 取出该线程当前的全部 Allocation；
2. 对每个 mutex 调用 Real `Arc<dyn Mutex>::unlock()`；
3. 对每个 semaphore 调用 Real `Arc<Semaphore>::up()`；
4. 每次真实释放后同步 `release`；若有线程被唤醒，则 `transfer` 并记录 TID；
5. 归还完毕后再 `forget_thread`（删除 Allocation 与 Need 两行）；
6. 返回被唤醒线程列表。

主循环中的公共退出入口 `exit_current_thread`：

```text
取当前线程 TID 与进程 PID
→ cleanup_thread
→ 把被唤醒线程逐个 re_enque
→ make_current_exited（真正删除线程实体）
```

### 3. 条件变量的锁转交

Ch8 的 `condvar.wait_with_mutex` 是教学简化版：它会先 unlock，再尝试 lock，
如果遇到等待者就立即返回 `(false, Some(waiter))`。在 `condvar_wait` 中：

- `flag == true`：没有等待者，当前线程重新拿到锁，detector 不变；
- `flag == false`：锁被转交给 waiter，当前线程进入 mutex 等待队列。此时执行

```text
release(tid, mutex_res)          // 当前线程不再持有
transfer(waiter, mutex_res)      // waiter 获得锁
record_need(tid, mutex_res)      // 当前线程在等待这把锁
```

没有这段记账，线程退出时会将已经转交的锁再 unlock 一次，触发
`assert!(mutex_inner.locked)`。本实现完整回归中曾实际观察到该断言，
因此它不是一个假想问题。

### 4. 拒绝时的资源快照

`DeadlockDetector::snapshot()` 返回每个线程的已持有/正在等待资源（只保留非零项）。
`log_deadlock` 把它打印为：

```text
[DEADLOCK] tid=4 requests mutex#0 x1, no safe sequence
[RES] tid=3 holds mutex#0 x1
[RES] tid=3 waits sem#0 x1
[RES] tid=4 holds sem#0 x1
```

学生可以从这四行直接还原出环路：3 持锁等信号量，4 持信号量等锁。

## 二、思考题答案

### 1. 为什么需要资源类型编码？

mutex#0 与 sem#0 的列表下标都是 0。如果直接使用下标，`set_resource(0, ...)`
会把另一类资源在矩阵中的列覆盖，导致 Available/Allocation 互相污染。编码后
mutex#0=0、sem#0=1，虽然下标相同，资源号仍然唯一。

### 2. 只在 available 不足时检查，会不会漏？

如果 `available >= amount`，本次请求可以立即授予，不会新增等待边，因此不会
立刻制造新的环路。这个快路径是合理的。

但从**完整银行家算法**的角度，它不是完整检查：银行家算法关心“授予之后系统
是否仍存在安全序列”。即使当前可用量足够，授予也可能消耗掉别的线程完成所需
的资源，使状态变为不安全。因此本实现只能说明“不会因为本次阻塞新增死锁”，
不能说明“授予后仍是安全状态”。要补全，需要在所有请求上做安全性检查，并要求
线程事先声明最大需求。

### 3. Need 的语义差异

- 标准银行家算法的 `Need = Max - Allocation`，表示“线程还最多需要多少”，
  线程必须事先声明 `Max`；
- 本实现的 `Need` 主要记录“当前因为资源不足而挂起的请求”。因此它更接近
  “阻塞请求表”，而不是完整最大需求矩阵。

后果：

- 只能检查已出现的等待，无法系统性地预判未来可能出现的组合；
- 对“先拿一部分、以后还可能拿更多”的线程，缺少最大需求信息；
- 但实现简单、对教学中的固定测例足够，并且能发现常见的循环等待。

### 4. 安全状态与死锁

- 安全状态：存在一个线程完成顺序，使所有线程最终都能完成；
- 安全序列：这个完成顺序；
- 不安全状态：不存在安全序列，但当前不一定是死锁；
- 死锁：存在一组线程互相等待，永远无法推进。

因此：安全 ⇒ 当前不死锁；不安全 ⇒ 可能未来死锁，也可能只是资源暂时紧张。
死锁是当前已经发生的环，安全性检查是事前避免进入可能产生环的状态。

### 5. 为什么不能只清矩阵？

矩阵只是记录；真正决定线程能否继续的是 mutex 内部的 `locked`/wait_queue、
semaphore 的 count/wait_queue。如果只清零矩阵：

- 等待者不会收到 wakeup，仍然永久阻塞；
- 互斥锁仍然 locked，资源实际不可用；
- 后续的 grant/need/release 记账会与真实对象脱节；
- 可能出现“账面上已经释放，真实对象还锁着”。

所以必须操作真实对象，并把结果同步回矩阵。

### 6. release 与 transfer 的顺序

`cleanup_thread` 中每释放一个资源：

```text
调用真实 unlock/up
→ release(tid, res)：Allocation[tid]--，Available++
→ 若返回唤醒线程 w，则 transfer(w, res)：Need[w]--，Allocation[w]++，Available--
```

如果只 release 不 transfer：

- Available 被加回，等待者却仍在 mutex/sem 内部等待队列中；
- 等待者的 Need 没有清除，之后即使被误唤醒，矩阵也会认为它仍然缺资源；
- 可能出现“资源可用但没人拿到”和“可用量重复增加”的不一致。

### 7. 为什么先 release 再 forget？

`forget_thread` 会删掉该线程的 Allocation 行；如果先删，就不知道它持有哪些
资源，无法逐个 unlock/up，也无法为每个资源做 transfer。正确顺序是：

```text
读出 Allocation → 逐个归还真实资源 → 更新矩阵 → 删除线程行
```

此外，Need 行也要删除，否则已退出的线程会继续参与安全性检查，造成“永远不会
完成”的假象。

### 8. condvar_wait 为什么需要记账？

因为它的语义包含一次“释放锁 + 可能把锁转交给等待者 + 当前线程重新排队”。
如果只更新真实锁对象而不更新矩阵：

- 当前线程退出时，detector 仍认为它持有锁，cleanup 会再次 unlock 一个
  已经转交的锁，触发断言；
- 等待者的 Need 没有变成 Allocation，后续安全性判断错误。

本实现中的 `test_condvar` 与线程退出清理同时出现时，确实触发了
`assert!(mutex_inner.locked)`，这是修复前后的关键差异。

### 9. 容量 0 的 barrier 为什么误报？

容量 0 的信号量，`Available=0` 且没有任何线程的 Allocation。若一个线程请求它，
`Need>0` 但 `Work=0`，银行家算法找不到任何可完成的线程，于是判定不安全。
从标准银行家模型看，这个资源没有任何持有者可以释放，确实“永远拿不到”；但
从教学实验意图看，barrier 的“释放”由另一个线程通过 `up` 完成，不是通过持有者
归还。

正确建模方式：

- 把 barrier 当作容量 N 的资源，由协调者预先持有 N 个许可，再逐个释放；
- 把 barrier 的唤醒看作外部事件，而不是资源归还；
- 或像本实现一样，用用户态原子计数 + `sched_yield` 做门，不让它进入被测资源图。

### 10. 阻塞返回 -1 的负担？

Ch8 在资源不足时让系统调用返回 -1，主循环把线程标记 blocked；被唤醒后，
unlock/up 已经把资源转交给它，但它恢复时看到的 a0 仍是 -1。用户必须理解：

```text
result == -0xDEAD  → 检测到不安全，请求被拒绝
result == -1        → 本次曾阻塞，醒来后资源已持有
result == 0         → 立即获得
```

如果希望用户看到 0，可以在 unlock/up 完成资源转交时，把被唤醒线程上下文中
的 a0 改为 0（它已经越过 ecall，恢复时直接读到 0）；也可以在系统调用入口先
不推进 sepc，等资源可用后再按正常路径返回。前者需要内核知道“这次唤醒对应
哪个阻塞的系统调用”，后者需要重写系统调用入口的状态机。当前设计把阻塞语义
暴露给用户，适合教学时讨论“同一系统调用返回值可能来自哪两条路径”。

### 11. 其他可阻塞资源

条件变量等待信号；管道读写等待缓冲区；文件描述符读写等待设备/锁；信号相关
操作等待目标进程；wait/waittid 等待子实体。它们都可能形成等待关系。

要纳入统一资源图，需要：

- 把每类资源映射为统一资源号（类型位 + 下标）；
- 明确“持有者”和“等待者”；
- 处理“资源数量为多”与“释放者不一定持有”的语义；
- 决定外部事件（信号、设备完成）如何转化为资源状态变化。

这是从“同步原语检测”走向“系统级死锁分析”的关键一步。

### 12. 等待图 vs 银行家算法

- 等待图：线程 T 等待资源 R，而 R 被线程 U 持有，则画边 T→U；若出现环，
  对于**单实例资源**就是死锁。
- 银行家：检查是否存在安全序列，能发现“当前没环但未来可能进入不安全”的状态，
  但需要最大需求声明和更多计算。

比较：

| 维度 | 等待图 | 银行家安全性检查 |
| --- | --- | --- |
| 判定对象 | 当前已经形成的环 | 安全/不安全状态 |
| 误报 | 单实例下几乎不误报 | 可能保守：不安全 ≠ 已死锁 |
| 漏报 | 多实例资源需要推广成资源分配图 | 声明不完整时会漏/误判 |
| 开销 | 图中找环 | 安全序列搜索 |
| 恢复 | 找环后定位受害者 | 拒绝请求即可避免进入不安全 |

本实现没有用等待图，这是一个可扩展方向。

### 13. 资源分配图

线程 A 持有 M 与 S；线程 B 等待 M；线程 C 等待 S；A 不再等待任何资源。

```text
A --持有--> M <--等待-- B
A --持有--> S <--等待-- C
```

没有环：A 可以完成并释放 M、S，然后 B、C 可以依次完成。安全序列例如 A→B→C。
因此系统是安全的，当前没有死锁。

如果 A 还在等待 B 持有的某个资源（或 C 持有的资源），才会形成环，例如
A→B→A，此时不安全/已死锁。

### 14. 等待中退出的线程

它没有 Allocation，但可能有 Need，以及位于真实 mutex/semaphore 的 wait_queue 中。

清理需要：

1. 从矩阵中删除该线程的 Need 行（`forget_thread` 已做）；
2. 从真实等待队列中移除该 TID，否则以后 unlock/up 可能唤醒一个已删除的线程；
3. 若该 TID 已被旧资源唤醒但仍未运行，还要处理其“已转交资源”状态。

本实验的正常线程只会运行到 `exit`，不会在阻塞态退出，因此没有实现“从等待
队列移除”的 API；这是本实现明确的局限。真正的内核需要让 cleanup 能访问
mutex/semaphore 的等待队列，或在唤醒时惰性过滤已退出 TID。

## 三、实测记录

`check.sh all`：

```text
Lab05 demo 通过
Lab05 regression 通过
```

混合资源演示：

```text
[DEADLOCK] tid=4 requests mutex#0 x1, no safe sequence
[RES] tid=3 holds mutex#0 x1
[RES] tid=3 waits sem#0 x1
[RES] tid=4 holds sem#0 x1
[L5] mixed resource cycle rejected (mask=2), both threads recovered
```

退出清理演示：

```text
[L5] worker 5 is exiting while holding mutex 1
[L5] thread exit released the mutex it still held
```

既有测例：

```text
deadlock test mutex 1 OK!
deadlock test semaphore 1 OK!
deadlock test semaphore 2 OK!
ch8 Usertests passed!
```

## 四、已知限制

- `Need` 是“挂起的请求”而非完整最大剩余需求，未实现真正的最大需求银行家；
- 只在当前资源不足时检查，不能保证授予后的状态一定安全；
- 线程在等待态退出时，没有从真实等待队列移除 TID；
- 没有死锁恢复/抢占，只做拒绝；
- 未把 condvar、信号、管道、文件等待统一纳入资源图；
- 单处理器、无并发锁保护；多核需要原子/锁来保护矩阵与真实对象。

这些限制构成了后续“等待图、最大需求声明、死锁恢复、系统级资源图”的实验入口。
