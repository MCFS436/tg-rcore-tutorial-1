# Lab05 统一资源账本、死锁检测与线程退出清理

> 基础章节：Ch8 线程与并发同步  
> 难度：挑战  
> 建议学时：8～10 学时  
> 形式：资源建模 → 统一检测 → 退出清理 → 用日志解释死锁

## 1. 实验背景

Ch8 已经实现了线程、互斥锁、信号量、条件变量，以及基于银行家算法安全性检查的
简单死锁检测。但在原始实现中：

- 互斥锁与信号量各维护一张独立的检测矩阵，跨类型的循环等待看不出来；
- 线程退出时只删除线程实体，不归还它仍持有的资源；
- 条件变量内部的“释放锁—重新获得锁”没有反映到资源矩阵；
- 检测拒绝请求时只返回 `-0xDEAD`，学生看不到“谁持有、谁等待”的关系。

本实验把这四点补上，并观察一个实际的混合资源死锁场景。

## 2. 你将掌握

| 理论概念 | 在本实验中的落点 | 可观察结果 |
| --- | --- | --- |
| 资源分配图 | 统一资源号、Allocation/Need 矩阵 | 拒绝请求时的快照 |
| 银行家算法安全性检查 | `request_would_deadlock`、`is_safe_with` | 不可安全序列时返回 `-0xDEAD` |
| 混合资源 | mutex 与 semaphore 共享同一矩阵 | “锁 + 信号量”环路也能被发现 |
| 资源所有权转移 | unlock/up 时的 `release` + `transfer` | 唤醒者直接获得资源 |
| 阻塞语义 | `-1` 表示阻塞后被唤醒并已获得资源 | 用户代码需要区分 `-1` 与 `-0xDEAD` |
| 线程退出清理 | `cleanup_thread` | 持锁线程退出后，其他线程可继续 |
| 条件变量细节 | `condvar_wait` 的锁转交记账 | 修复退出时“重复 unlock” |

## 3. 资源编码与接口

每个进程有 `mutex_list` 与 `semaphore_list`，两套编号都从 0 开始。为了放进
同一张矩阵，本实验把编号编码为：

```text
资源号 = (下标 << 1) | 类型位
类型位 0 = 互斥锁，1 = 信号量
```

因此 mutex#0 与 sem#0 的资源号分别是 0 与 1，不会冲突。

- `mutex_create(id)` → 容量 1 的资源；
- `semaphore_create(id, n)` → 容量 n 的资源；
- `lock`/`down` → 先做安全性检查，再 `record_grant` 或 `record_need`；
- `unlock`/`up` → `release`；若有等待者则 `transfer`；
- `enable_deadlock_detect(0/1)` 只控制是否拒绝请求，资源矩阵始终维护。

不接受新系统调用；复用 Ch8 已有的 `enable_deadlock_detect`。

## 4. 实验任务

1. 在 `DeadlockDetector` 中增加资源编码、按线程查询持有量、删除线程、快照等接口；
2. 把 `Process` 的 `mutex_detector` 与 `semaphore_detector` 合并为
   `resource_detector`；
3. 修改所有同步系统调用，使用统一资源号；
4. 实现 `Process::cleanup_thread(tid)`：
   - 遍历该线程的 Allocation；
   - 对每把锁调用 `unlock`，对每个信号量调用 `up`；
   - 更新 Available/Allocation/Need；
   - 记录唤醒线程，删除矩阵行；
5. 在退出路径中，先清理资源，再把被唤醒线程重新入队，最后删除当前线程；
6. 修复 `condvar_wait` 的锁转交记账（这是本实验最容易漏掉的一步）；
7. 在拒绝请求时输出资源快照，解释拒绝原因；
8. 设计至少一个混合资源环路，验证检测与恢复；
9. 保留原有 `ch8_exercise` 全部测例。

## 5. 源码地图

```
kernel/src/
├── deadlock.rs   统一资源编码、Available/Allocation/Need、安全性检查、快照
├── process.rs    Process::cleanup_thread、同步资源列表、统一 detector
└── main.rs       exit_current_thread、同步系统调用的资源记账、log_deadlock
```

推荐阅读顺序：

1. `deadlock.rs` 的 `request_would_deadlock` / `is_safe_with`：先理解“拿请求后的
   状态试跑安全序列”；
2. `record_grant` / `record_need` / `release` / `transfer`：理解矩阵如何跟随真实
   原语变化；
3. `process.rs` 的 `cleanup_thread`：为什么必须操作真实锁对象，而不只是清矩阵；
4. `main.rs` 的 `exit_current_thread`：先清理还是先删线程；
5. `condvar_wait`：为什么它需要单独的资源记账。

## 6. 实现提示

1. **统一资源号不能只看下标**。mutex#0 与 sem#0 下标相同，若不编码类型，
   第二类资源的 `set_resource` 会把第一类的矩阵覆盖掉。
2. **“available 足够”可以快路径放行，但不够时要做检查**。当前实现只在
   `available < amount` 时试跑安全性算法；这符合“能立即拿到就不需要等待”的
   直觉，但要清楚它并不是完整银行家算法。
3. **Need 的语义。** 本实现沿用 Ch8 课堂版：`Need` 更像“当前尚未满足的请求”，
   不是“线程声明的最大剩余需求”。因此它是保守的“安全性启发式”，不是完整的
   最大需求银行家算法。要升级，需要用户事先声明每个线程的最大需求。
4. **阻塞系统调用返回 -1。** `semaphore_down`/`mutex_lock` 在资源不足时返回 -1，
   主循环把线程标记阻塞；被唤醒后资源由 unlock/up 转交，用户看到的仍是 -1。
   用户代码必须把“-1 且非 -0xDEAD”理解为“睡过,现在已持有”。
5. **不要用容量为 0 的信号量做同步门。** 本实验一开始用容量 0 的 barrier
   信号量协调两个线程，结果银行家检查把“没有任何持有者、且 available=0 的
   等待”判为不可安全。参考测试改用用户态原子计数 + `sched_yield` 的自旋门，
   避免把同步设施混入被测资源图。
6. **线程退出清理顺序。** 先操作真实的 mutex/semaphore（让等待者真正拿到资源
   或锁），再更新检测矩阵，最后 `forget_thread`；全部完成后才删除线程实体。
7. **不要在 cleanup 里对 `Arc<dyn Mutex>` 做无限可变借用**。先 clone Arc，释放
   对 `mutex_list` 的借用，再调用 unlock 和更新 detector。
8. **`condvar_wait` 是隐藏的锁转移。** 如果 reacquire 失败，当前线程已把锁交给
   等待者并重新排队；若 detector 不记录，线程退出时就会对已经不在自己手里的
   锁再次 `unlock`，触发 `assert!(locked)`。
9. **记录资源快照时不要改变状态。** `snapshot()` 只读；日志不能成为检查逻辑的
   副作用。
10. **多次 unlock/up 的容错。** 现有实现用饱和减法容忍用户态多余释放；本实验
    可以保留，但要在文档里说明这不是健壮内核的最终语义。

## 7. 运行与验收

```bash
bash EduOS/lab05/apply.sh
bash EduOS/lab05/run.sh demo
bash EduOS/lab05/check.sh all
```

演示应包含：

```text
Lab05: unified resource ledger and thread-exit cleanup
[DEADLOCK] tid=4 requests mutex#0 x1, no safe sequence
[RES] tid=3 holds mutex#0 x1
[RES] tid=3 waits sem#0 x1
[RES] tid=4 holds sem#0 x1
[L5] mixed resource cycle rejected (mask=2), both threads recovered
[L5] worker 5 is exiting while holding mutex 1
[L5] thread exit released the mutex it still held
[L5] same-thread re-lock still rejected with -0xDEAD
Lab05 OK: mixed-resource detection, safe rejection and exit cleanup verified
```

回归应包含：

```text
Usertests: Test ch8_deadlock_mutex1 ... exited with code 0
Usertests: Test ch8_deadlock_sem1 ... exited with code 0
Usertests: Test ch8_deadlock_sem2 ... exited with code 0
ch8 Usertests passed!
```

## 8. 思考题

1. 为什么必须为 mutex 与 semaphore 设计不同的资源号？直接用列表下标会怎样？
2. 本实验的 `request_would_deadlock` 只在资源当前不足时才试跑安全性算法。这样做的依据是什么？有没有可能漏掉不安全请求？
3. 本实验的 `Need` 与标准银行家算法中的 `Need`（最大需求 - 已分配）有什么区别？缺少“最大需求声明”会带来什么后果？
4. “安全状态”是否等于“当前没有死锁”？它能否保证系统永远不会死锁？请说明安全、安全序列与不安全状态的关系。
5. 为什么线程退出时不能只清空矩阵行，而必须操作真实 mutex/semaphore？
6. 线程持锁退出且有人等待时，`cleanup_thread` 的 `release` 与 `transfer` 顺序是什么？如果只 `release` 不 `transfer`，等待者会怎样？
7. 为什么 `cleanup_thread` 要在归还全部资源之后再 `forget_thread`？如果先删线程行，可能丢失什么信息？
8. 为什么 `condvar_wait` 需要额外的资源记账？如果忽略，哪个测试/哪个断言会失败？
9. 为什么容量为 0 的 barrier 信号量会让银行家检查误报？你会怎样正确建模一个 barrier？
10. 阻塞后返回 -1 的设计给用户带来什么负担？如果改内核让用户看到 0，需要在何处修改（sepc、a0、线程状态）？两种设计各自的教学价值是什么？
11. 本实验的检测只覆盖 mutex/semaphore 两类资源。条件变量、信号、文件描述符、管道是否也可能产生等待环？如何纳入同一个资源图？
12. 如何用“等待图（wait-for graph）”检测真实的死锁？它和银行家安全性检查相比，在误报、漏报、开销上有什么不同？
13. 线程 A 持锁 M，线程 B 等待 M，线程 C 又等待 A 持有的信号量 S。请画出资源分配图，并判断系统是否安全。
14. 如果线程在等待资源时退出（而不是持有资源时退出），检测矩阵中需要清理哪些行？谁负责把它从等待队列中移除？

答案见 [solution.md](solution.md)。

## 9. 进阶挑战

- 引入“最大需求”声明，实现标准银行家算法并比较与当前启发式的差异；
- 用等待图检测真实环路，并与银行家算法在同一测试上比较误报；
- 设计资源关系图输出（DOT/HTML），把线程、锁、信号量画成图；
- 实现死锁恢复：选择受害线程、释放其资源、回滚状态；
- 实现优先级继承或优先级天花板，解决优先级反转；
- 实现 robust mutex：持有者退出后，下一个获取者知道锁是“被遗弃”的；
- 把文件描述符/管道/信号等待纳入资源图；
- 对 condvar 进行更真实的阻塞/唤醒建模，替换当前教学简化实现。

## 10. 与参考实验环境的关系

参考建议的 Lab05 重点是“混合资源 + 线程退出清理 + 资源关系输出”。本实现：

- 用统一资源号把 mutex/sem 合并到一张矩阵；
- 用 `cleanup_thread` 在删除线程前归还真实资源并唤醒等待者；
- 用 `snapshot`/`log_deadlock` 输出拒绝时的资源关系；
- 额外修复了 condvar 的锁转交记账，这是原 Ch8 与参考建议都容易忽略的边界；
- 通过用户态自旋门避免 barrier 干扰检测，给出了可复现的混合死锁测试；
- 保留了“教学简化版 Need”的定位，没有声称实现完整银行家算法。

## 11. 常见错误与排查

| 现象 | 可能原因 | 排查方法 |
| --- | --- | --- |
| 线程退出后等待者永久阻塞 | 退出路径没有 cleanup，或先删线程 | 看 `exit_current_thread` 的调用顺序 |
| `assert!(mutex_inner.locked)` | detector 与真实锁状态不同步，如 condvar/重复 unlock | 打印快照，检查 Allocation |
| 混合资源环路没有被拒绝 | 仍按 mutex/sem 分开检测，或资源号冲突 | 检查 `mutex_resource`/`semaphore_resource` |
| barrier 一启动就报死锁 | 容量 0 且没有持有者，Need 无法满足 | 用用户态门或预分配容量 |
| 线程恢复后用户断言失败 | 把阻塞返回的 -1 当成失败 | 明确 -1 表示“已阻塞后被唤醒并持有” |
| 唤醒后锁被重复释放 | transfer 后用户又做了一次 unlock，或 cleanup 误判 | 检查 `record_grant`/`release` 次数 |
| 死锁拒绝后状态被污染 | 在试检查时直接修改了矩阵 | `request_would_deadlock` 必须“只读 + 假设” |

## 12. AI 协作建议

- 先让 AI 画“资源号编码 + 矩阵布局”，再让它写代码；
- 要求 AI 给出一个最小混合死锁场景，并证明拒绝后可以恢复；
- 让 AI 逐个检查 `mutex_lock/unlock`、`semaphore_down/up` 的 grant/need/release/transfer 配对；
- 要求 AI 找出 `condvar_wait` 中的锁转移为什么没有记账；
- 记录你如何设计用户态门避免 barrier 干扰；
- 让 AI 比较“当前启发式”与真正银行家算法的差距，并说明你的结论证据。
