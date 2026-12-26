# Lab02 参考答案与思考题解答

## 一、实现结构

### 1. 两套区间信息

- `address_space.areas`：已经建立页表映射的范围；`translate` 和 `munmap`
  都可以以它为准判断“页是否存在”。
- `Process::vm_areas`：用户通过 `mmap` 预约的范围，包含尚未访问的懒分配页。

`mmap` 必须同时检查这两者，因为一个懒区域虽然没有 PTE，但已经属于用户
预约，后来的 `mmap` 不能覆盖它；`munmap` 的合法性则按 `vm_areas` 覆盖判断，
否则一个从未访问的懒区域永远无法被解除。

### 2. 缺页处理

`process.rs` 的 `handle_page_fault(addr, fault)`：

1. 把 `addr` 向下对齐为 VPN；
2. 在 `vm_areas` 中查找覆盖它的区域；找不到或不是 lazy 就拒绝；
3. 根据 `fault` 取需要的权限（R/W/X），检查该区域是否允许；
4. 如果 `address_space.areas` 已经覆盖该 VPN，说明是保护异常，拒绝；
5. 调用 `address_space.map(vpn..vpn + 1, &[], 0, area.flags)` 分配清零页；
6. 更新 `resident_pages`、`page_faults`、`allocated_pages` 并返回 true。

调度循环中的处理：

```text
LoadPageFault / StorePageFault / InstructionPageFault
    → 用 stval 取故障地址
    → handle_page_fault
        → true：continue，不移动 sepc，重新执行
        → false：回收当前进程（保留 sepc 便于日志）
```

### 3. `munmap`

1. 按页检查 `[start, end)` 是否被 `vm_areas` 连续覆盖，不满足返回 -1；
2. 在 `address_space.areas` 中找出实际映射的子区间，累加 `resident`；
3. 只对这些映射子区间调用 `AddressSpace::unmap`，避免冷页触发底层
   `unmap_track`/`deallocate` 的 PPN=0 路径；
4. 从 `vm_areas` 中删除/拆分被解除的预约范围；
5. `virtual_bytes -= 解除长度`，`resident_pages -= 实际驻留页数`；
6. `allocated_pages` 与 `page_faults` 保留，体现“累计值”。

### 4. 统计接口

`trace(3, 0, ptr)` 复制四个 `usize`：

```text
[virtual_bytes, resident_pages, page_faults, allocated_pages]
```

`trace(4, 0, 0)` 只有在 `vm_areas` 为空时才能重置，避免“统计被清零但虚拟内存
还映射着”的不一致状态。

## 二、思考题答案

### 1. 为什么 mmap 要检查未映射的懒区域？

因为 `areas` 只记录页表项，而懒区域的页表项可能全为空。若只看 `areas`，
第二次 `mmap` 可以覆盖第一次的预约区；等第一次的页被访问时，就会出现两个
VMA 重叠、统计归属不清、甚至把别人的映射当成自己的页来分配。`vm_areas`
正是“尚未映射的地址空间预约”的账本。

### 2. 为什么缺页后要重新执行？

RISC-V 缺页异常的 `sepc` 指向访问失败的指令。内核只是在页表里补上映射，
并没有完成用户那条 load/store；所以必须返回用户态并再次执行同一条指令。
如果错误地 `sepc += 4`，用户会跳过访问，程序语义直接丢失。

### 3. 读只读页时为什么不能随便映射成可写？

权限是用户和内核之间的契约。懒分配只解决“物理页还不存在”，不改变用户
要求的访问权限。把只读区域映射成可写会让 `mprotect`、代码段保护、COW
等机制全部失效。

### 4. 第二次写只读页走哪条路径？

第一次读触发的是“页不存在”，可以按只读权限分配并映射。第二次写时页已经
存在，`address_space.areas` 已覆盖该 VPN，`handle_page_fault` 应在第 4 步
拒绝；这是保护异常，不是缺页。即使不检查“已映射”，权限检查也会拒绝写，
但“已映射”检查能避免重复分配和误判。

### 5. `munmap` 冷页时统计怎么变？

- `virtual_bytes` 减少解除长度；
- `resident_pages` 不变，因为没有实际映射页；
- `page_faults` 不变；
- `allocated_pages` 不变。

演示中 `virtual` 从 `104857600` 降到 `104853504`，`resident` 保持 2。

### 6. 为什么 `allocated_pages` 不减少？

- `resident_pages` 回答“现在占了多少物理内存”；
- `allocated_pages` 回答“自重置以来一共分配过多少页”，用于衡量分配频率、
  缺页成本与回收效率。

如果两者都随 `munmap` 减少，就无法判断“这个进程曾经分配过多少页”，也无法
把分配次数与缺页次数分开比较。更进一步的实验可以增加 `reclaimed_pages`
累计值。

### 7. 直接用整段 `unmap` 会怎样？

本仓库 Ch4 的 vendored `AddressSpace::unmap` 对范围内每个 VPN 都执行：

```text
取出 PTE 的 ppn
→ unmap_track(ppn)
→ 若引用计数归零，deallocate(pte, 1)
```

冷页的 PTE 无效，`ppn` 为 0；`Sv39Manager::p_to_v(0)` 会构造空指针，随后
`NonNull::new_unchecked` 触发运行时非空检查panic（本实验实际观察到
`unsafe precondition(s) violated: NonNull::new_unchecked requires that the pointer is non-null`）。

两种修复方式：

1. 在调用前用 `address_space.areas` 找出映射子区间，只 unmap 这些区间；
2. 修改 vendored VM，让 `unmap` 先判断 PTE 是否有效（或让 `p_to_v`
   处理 PPN=0）。

本实现采用方式 1，保持公共 VM 不变，便于学生把注意力放在“预约区间 vs
实际映射”的区别上。

### 8. `sfence.vma` 的作用

`unmap` 写零 PTE 后需要刷新 TLB，否则 CPU 可能继续使用旧的地址翻译。
本仓库的 `AddressSpace::unmap` 结尾执行 `sfence.vma`。单处理器、随后立刻
返回用户态的情况下，通常很难观察到缺失它的错误；但一旦存在 ASID、多核、
或者同一地址被重新映射，旧 TLB 项就可能指向已回收的物理页，导致读到错误
数据或释放后的内存。

### 9. 如何按单个匿名区域统计？

给 `VmArea` 增加 `resident_pages: usize`，缺页成功时同时增加区域计数；
`munmap` 时按解除的子范围减少。由于一次 FAULT 只对应一个 VPN，按区域
累加很简单；如果多个 VMA 重叠，就必须禁止这种设计或增加拆分逻辑。当前
实现禁止重叠，因此可以做 per-area 统计。

### 10. 多核同时缺页？

两个 CPU 可能同时发现同一 VPN 的 PTE 不存在，各自分配一个物理页并尝试写入
同一个 PTE，导致：

- 两个物理页只留下一个映射，另一个泄漏；
- 统计重复计数；
- 若一个 CPU 在写页表时另一个在读，可能出现页表项撕裂。

标准做法是给地址空间或 PTE 级别加锁（很多教学内核用**按页的锁**或 pte lock），
在下锁前重新检查 PTE；必要时使用原子 CMOS 或页表项的自旋锁。单处理器内核
也必须在中断/抢占间保证临界区，而本实验假设“缺页处理期间不会被其他线程
修改同一地址空间”。

## 三、实测数据

`check.sh all` 输出：

```text
Lab02 demo 通过
Lab02 regression 通过
```

演示核心序列（100 MiB 预约）：

```text
[DEMAND] after mmap: virtual=104857600 resident=0 faults=0
[VM] demand page at 0x30001000 (store)
[VM] demand page at 0x30800000 (store)
[DEMAND] after 2 touches: virtual=104857600 resident=2 faults=2
[VM] demand page at 0x40000000 (load)
[DEMAND] after unmapping a cold page: virtual=104853504 resident=2
[DEMAND] after munmap all: virtual=0 resident=0 faults=3 allocated=3
```

结论：

- 100 MiB 虚拟预约只产生 2 页实际驻留，验证了按需分配；
- 解除一个冷页只减少虚拟计数，验证了“预约”和“驻留”分离；
- 全部解除后驻留归零，但累计缺页 3 次、累计分配 3 页仍被保留；
- 立即映射 2 页后 `allocated_pages` 从 3 增至 5，说明立即映射也计入累计分配。

## 四、限制与后续

- 统计只覆盖 mmap 区域，不包含 ELF、栈、堆的驻留页；
- 单处理器、无并发缺页保护；
- 未实现按页锁、COW、swap、文件映射；
- 缺页处理没有性能计数（只统计次数，不统计周期）；
- `munmap` 拆分 VMA 时没有合并相邻区域，长期运行会产生碎片化的 VMA 列表。

这些限制是后续“页表锁 / COW / swap / VMA 合并”实验的自然入口。
