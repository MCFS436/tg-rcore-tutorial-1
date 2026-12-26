# Lab02 基于缺页异常的按需分页

> 基础章节：Ch4 地址空间（Sv39）  
> 难度：较难  
> 建议学时：6～8 学时  
> 形式：设计内存区域 → 处理缺页 → 统计与回收

## 1. 实验背景

Ch4 的 `mmap` 一次就为整个长度分配物理页。假如程序在 `mmap` 中预约了 100 MiB，
实际只访问了 2 页，那么其余 99.99% 的物理页在进程结束前都不会被使用。

真实操作系统通常采用**按需分页（demand paging）**：`mmap` 只建立一个虚拟区域
（VMA），第一次访问某一页触发缺页异常，内核确认该访问合法后再分配一个清零的
物理页并建立映射。

本实验要求学生在已经理解 Sv39 页表的基础上，亲手补上这条“按需分配”路径，
并把 **虚拟预约量、实际驻留页、缺页次数、累计分配页数** 分开统计。

## 2. 你将掌握

| 理论概念 | 在本实验中的落点 | 可观察结果 |
| --- | --- | --- |
| 虚拟内存与物理内存分离 | `VmArea` 保存预约范围，页表只保存已映射页 | 100 MiB 预约、0 驻留 |
| 缺页异常 | `LoadPageFault`/`StorePageFault`/`InstructionPageFault` | 首次访问触发一次缺页 |
| `scause`/`stval`/`sepc` | 识别异常原因与故障地址；不推进 `sepc` | 处理完会重新执行同一条指令 |
| 页表权限 | lazy 区域保存 `VmFlags`，按读/写/执行检查 | 只读页写入被拒绝 |
| VMA 与映射的区别 | `vm_areas` vs `address_space.areas` | 未访问页可以被 `munmap` |
| 物理页回收 | `munmap` 只撤销实际映射并回收驻留页 | `resident` 降回 0 |
| 计数与性能 | `VmStats` 四元组 | 区分累计值与当前值 |

## 3. 接口约定

### 3.1 `mmap` 的 `flags`

原有 `mmap` 调用已经带有 `flags` 参数，但 Ch4 忽略它。本实验规定：

- `flags & 0x1 != 0`：懒分配（LAZY）；
- 其他位必须为 0，否则返回 -1；
- `prot` 仍使用最低 3 位：R/W/X，不能为 0，也不能有保留位。

### 3.2 `trace` 的统计请求

为了复用已有的观测入口，本实验把统计查询放在 `trace` 上：

| 请求 | 含义 |
| --- | --- |
| 3 | 把 `[virtual_bytes, resident_pages, page_faults, allocated_pages]` 复制到 `data` 指向的 `[usize; 4]` |
| 4 | 清空统计；仅当当前进程没有任何 mmap 区域时允许，否则返回 -1 |

统计字段：

- `virtual_bytes`：当前仍被 mmap 预约的虚拟字节数；
- `resident_pages`：当前真正驻留的物理页数（只统计 mmap 区域）；
- `page_faults`：成功处理的按需缺页次数；
- `allocated_pages`：自上次重置以来为 mmap 分配的物理页总数，包含立即映射。

注意 `resident_pages` 是“当前值”，`allocated_pages` 是“累计值”，二者在
`munmap` 之后会刻意不同。

## 4. 实验任务

1. 在 `Process` 中增加 `vm_areas: Vec<VmArea>` 与 `vm_stats: VmStats`；
2. 为 `mmap` 增加 LAZY 分支：只登记区域、不分配物理页；
3. 检查新区域不能与任何已映射区域或未访问的懒分配区域重叠；
4. 在调度循环中处理三种缺页异常；
5. 缺页处理必须验证：地址在懒分配区域内、访问类型符合权限、该页尚未映射；
6. 分配清零页、建立映射、更新统计，并让原指令重新执行；
7. `munmap` 要按“预约范围”判断合法性，而不是按页表项是否存在判断；
8. 解除映射时只撤销真正映射过的子区间，回收物理页并更新统计；
9. 保留立即映射与所有 Ch4 `exercise` 测例的行为。

## 5. 源码地图

```
kernel/src/
├── main.rs       schedule 的缺页分支；mmap/munmap；trace 3/4；IO 和时钟
├── process.rs    PageFault、VmArea、VmStats、handle_page_fault
└── usercopy.rs   把统计信息安全写回用户缓冲区
```

推荐阅读顺序：

1. `process.rs` 的 `handle_page_fault`：访问类型 → 区域查找 → 权限 → 已映射检查 → 映射；
2. `main.rs` 的三类 `PageFault` 分支：理解为什么处理后要 `continue` 而不是 `move_next`；
3. `mmap`：`address_space.areas` 与 `vm_areas` 两套“已占用”信息为什么要同时检查；
4. `munmap`：预约覆盖检查 → 统计驻留页 → 只撤销 mapped 子区间 → 拆分 VMA。

## 6. 实现提示

1. **不要直接把懒区域塞进 `address_space.areas`**。`areas` 表示“已经有页表映射的
   区间”，而 `VmArea` 表示“用户预约的区间”；二者语义不同。如果混在一起，
   `munmap` 回滚和 `mapped_pages` 统计都会失真。
2. **缺页处理成功时不要移动 `sepc`**。RISC-V 缺页异常保存的 `sepc` 指向出错指令，
   重新执行才能完成访问。Ch4 原来的 `handle_syscall` 才会 `move_next`。
3. **先判断“页是否已经存在”再映射**。写只读页、写已映射页都会产生
   `StorePageFault`，但它们是保护异常，不是懒分配缺页；此时再 `map` 会重复分配
   并触发 `assert!(!pte.is_valid())`。
4. **通过 `address_space.areas` 判断“是否已映射”**。每个成功映射的小区间都会被
   记录在这里；不要只看 `translate` 的某一种权限，因为权限错误和页不存在会
   返回同样的 `None`。
5. **`munmap` 的覆盖检查用 `vm_areas`，回收时用真实 PTE**。这两件事不要混。
6. **避免对未映射页调用底层 `AddressSpace::unmap`**。本仓库 Ch4 的 vendored
   `unmap` 对每个 VPN 都调用 `unmap_track`/`deallocate`，而后者会执行
   `NonNull::new_unchecked(ppn << 12)`；未映射页的 PPN 为 0，会触发非空指针
   断言。参考实现的做法是：先用 `address_space.areas` 找出实际映射的子区间，
   再对这些子区间调用 `unmap`。如果你愿意修改 vendored VM，也可以让 `unmap`
   先判断 PTE 是否有效。
7. **栈容量不足的典型症状是 `StorePageFault` 且 `stval` 恰好在栈映射起点之下**。
   本实验的格式化日志和缺页处理会加深调用栈；参考实现把调度器栈扩到 16 页。

## 7. 运行与验收

```bash
bash EduOS/lab02/apply.sh
bash EduOS/lab02/run.sh demo
bash EduOS/lab02/check.sh all
```

演示应包含：

```text
Lab02: demand paging and reservation tracking
[DEMAND] after mmap: virtual=104857600 resident=0 faults=0
[DEMAND] after 2 touches: virtual=104857600 resident=2 faults=2
[DEMAND] after unmapping a cold page: virtual=104853504 resident=2
[DEMAND] after munmap all: virtual=0 resident=0 faults=3 allocated=3
Lab02 OK: lazy reservation, demand faults, restoration and reclamation verified
```

内核在缺页成功时还会输出：

```text
[VM] demand page at 0x30001000 (store)
[VM] demand page at 0x40000000 (load)
```

回归应包含：

```text
Test 04_1 OK!
Test 04_5 ummap OK!
Test trace_1 OK!
```

## 8. 思考题

1. 为什么 `mmap` 必须检查与 `vm_areas` 的重叠，即使懒区域还没有任何 PTE？
2. 为什么缺页处理成功后要重新执行原指令？如果错误地调用 `move_next` 会发生什么？
3. 为什么不能把“读取只读页”作为懒分配缺页直接映射成可写页？
4. 进程先对只读懒页执行读（合法），再执行写（非法）。第二次异常应该走“缺页分配”还是“保护检查”？为什么？
5. `munmap` 一个从未访问的懒页时，`virtual_bytes` 和 `resident_pages` 分别如何变化？
6. `allocated_pages` 为什么在 `munmap` 后不减少？它和 `resident_pages` 分别能回答什么问题？
7. 如果直接用底层的整段 `AddressSpace::unmap` 解除一个含冷页的懒区域，会发生什么？为什么？
8. `sfence.vma` 在 `munmap` 后起什么作用？如果删掉它，在什么情况下会观察到错误？
9. 你会怎样统计“某一个匿名区域”的驻留页，而不是整个进程的驻留页？需要增加什么数据结构？
10. 本实验的缺页处理发生在单处理器、内核不可抢占的假设下。多核时，两个 CPU 同时访问同一懒页会产生什么问题？如何避免？

答案见 [solution.md](solution.md)。

## 9. 进阶挑战

- 在 VMA 中增加 per-area 的 `resident_pages`，支持针对单个 mmap 的统计；
- 支持 `MAP_POPULATE`（立即分配）与 LAZY 两种策略并比较耗时；
- 统计缺页处理路径的时钟周期，绘制“访问页数—缺页次数”曲线；
- 实现只读懒页的 COW（先映射只读，写时复制）；
- 实现 swap：把驻留页换出，缺页时换入；
- 实现文件映射，缺页时从 easy-fs/inode 读入；
- 支持在页表中设置 Guard 页，并在缺页处理中区分越界与非法权限。

## 10. 与参考实验环境的关系

参考建议提出“为 mmap 增加延迟分配选项、记录内存统计、处理非法访问”。本实现：

- 用 `flags` 位显式区分 eager/lazy，保持原 `mmap` 接口兼容；
- 用 `VmStats` 四元组把“虚拟预约量”和“实际驻留量”分开；
- 用进程级 `vm_areas` 记录未映射的预约区，解决后续 mmap 的重叠判断；
- 用 `trace` 3/4 暴露统计，不需要修改共享 syscall 接口；
- 发现并绕过了 vendored VM 对冷页 `unmap` 的真实边界，提供了可讨论的 bug 案例。

## 11. AI 协作建议

- 让 AI 先解释 `scause` 三类缺页与 `sepc` 的关系，再让它给实现；
- 要求 AI 推导“为什么先检查页是否存在”；
- 记录你如何发现 `munmap` 冷页导致的 `NonNull::new_unchecked` 断言；
- 让 AI 检查你的实现是否存在“一次缺页分配了多页”或“重复映射”；
- 对比 AI 的 Banker/统计方案与本实验的最小实现，说明取舍。
