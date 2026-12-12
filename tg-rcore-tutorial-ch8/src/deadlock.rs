//! 死锁检测模块
//!
//! 本章练习要求在 `mutex_lock` 与 `semaphore_down` 上加入死锁检测：
//! 当一次资源请求可能使系统进入死锁（不安全状态）时，拒绝该请求并返回
//! `-0xDEAD`。
//!
//! ## 算法：银行家算法的安全性检查
//!
//! 对同一类同步原语（互斥锁或信号量）维护三个数据结构：
//!
//! - `Available`：每类资源的当前可用数量；
//! - `Allocation`：每个线程已持有的各类资源数量；
//! - `Need`：每个线程仍在等待的各类资源数量。
//!
//! 检查一次新请求是否安全时，先假设该请求对应的资源量已记入 `Need`，
//! 然后运行安全性算法：
//!
//! 1. `Work = Available`，所有线程 `Finish[i] = false`；
//! 2. 找到满足 `Finish[i] == false && Need[i] <= Work` 的线程；
//! 3. 若找到，令 `Work += Allocation[i]`、`Finish[i] = true`，回到步骤 2；
//! 4. 若所有线程都能完成，则状态安全；否则不安全（存在死锁风险）。
//!
//! 注意：本模块按“mutex 与 semaphore 分别检测”的简化约定实现，
//! 二者共享同一套算法，但各自维护独立的资源编号空间与矩阵。
//!
//! 教程阅读建议：
//!
//! - 先看 `request_would_deadlock`：一次请求如何在不改动真实状态的前提下做安全性判定；
//! - 再看 `is_safe_with`：`Work/Finish` 两个向量如何推进；
//! - 最后看 `record_grant/record_need/release/transfer`：内核如何维护分配矩阵。

use alloc::{collections::BTreeMap, vec::Vec};
use tg_task_manage::ThreadId;

/// 单类同步原语（mutex 或 semaphore）的死锁检测器。
///
/// 资源以 `usize` 编号（与 `Process` 中 `mutex_list` / `semaphore_list`
/// 的下标一致），每个线程对应矩阵中的一行。
pub struct DeadlockDetector {
    /// Available 向量：第 `j` 类资源的当前可用数量。
    available: Vec<usize>,
    /// Allocation 矩阵：线程 -> 各行已持有的资源数量。
    allocation: BTreeMap<ThreadId, Vec<usize>>,
    /// Need 矩阵：线程 -> 各行仍在等待的资源数量。
    need: BTreeMap<ThreadId, Vec<usize>>,
}

impl DeadlockDetector {
    /// 创建一个空的检测器（没有任何资源与线程）。
    pub const fn new() -> Self {
        Self {
            available: Vec::new(),
            allocation: BTreeMap::new(),
            need: BTreeMap::new(),
        }
    }

    /// 注册（或重置）编号为 `res` 的资源，初始可用数量为 `capacity`。
    ///
    /// 创建 mutex / semaphore 时调用。资源编号是数组下标，因此若编号
    /// 超出当前长度需要先扩容；复用编号时还要清空旧的分配与需求。
    pub fn set_resource(&mut self, res: usize, capacity: usize) {
        if res >= self.available.len() {
            self.available.resize(res + 1, 0);
            for row in self.allocation.values_mut() {
                row.resize(res + 1, 0);
            }
            for row in self.need.values_mut() {
                row.resize(res + 1, 0);
            }
        }
        self.available[res] = capacity;
        for row in self.allocation.values_mut() {
            if let Some(slot) = row.get_mut(res) {
                *slot = 0;
            }
        }
        for row in self.need.values_mut() {
            if let Some(slot) = row.get_mut(res) {
                *slot = 0;
            }
        }
    }

    /// 判断线程 `tid` 申请 `amount` 个编号为 `res` 的资源后是否会死锁。
    ///
    /// 该函数只做只读的安全性检查，不会修改 `Available/Allocation/Need`。
    /// 返回 `true` 表示应拒绝本次请求（返回 `-0xDEAD`），`false` 表示可以
    /// 继续尝试获取资源（可能成功，也可能安全地阻塞等待）。
    pub fn request_would_deadlock(&self, tid: ThreadId, res: usize, amount: usize) -> bool {
        // 资源编号未知时无法建立矩阵行，保守地拒绝，避免越界。
        if res >= self.available.len() {
            return true;
        }
        // 若当前可用量足够，本次请求不会让线程进入等待，直接放行。
        if self.available[res] >= amount {
            return false;
        }
        // 否则线程将阻塞，其 Need 增加 amount，在此假设下检查安全性。
        !self.is_safe_with(Some((tid, res, amount)))
    }

    /// 记录一次成功的资源获取：`Available -= 1`，`Allocation[tid][res] += 1`。
    pub fn record_grant(&mut self, tid: ThreadId, res: usize) {
        if res >= self.available.len() {
            self.set_resource(res, 0);
        }
        self.available[res] = self.available[res].saturating_sub(1);
        let row = Self::row(&mut self.allocation, tid, self.available.len());
        row[res] += 1;
    }

    /// 记录一次会阻塞的资源请求：`Need[tid][res] += 1`。
    ///
    /// 此时资源的真实计数已经不足，`Available` 保持不变（为 0）。
    pub fn record_need(&mut self, tid: ThreadId, res: usize) {
        if res >= self.available.len() {
            self.set_resource(res, 0);
        }
        let row = Self::row(&mut self.need, tid, self.available.len());
        row[res] += 1;
    }

    /// 线程 `tid` 释放一个编号为 `res` 的资源：`Allocation -= 1`、`Available += 1`。
    ///
    /// 使用饱和减法以容忍用户态多余的 `up/unlock`（内核不会因此下溢）。
    pub fn release(&mut self, tid: ThreadId, res: usize) {
        if res >= self.available.len() {
            return;
        }
        let row = Self::row(&mut self.allocation, tid, self.available.len());
        row[res] = row[res].saturating_sub(1);
        self.available[res] += 1;
    }

    /// 把刚释放的资源直接转交给被唤醒的线程。
    ///
    /// 对应 mutex 的“锁转交”和 semaphore 唤醒等待者：被唤醒线程的
    /// `Need -= 1`、`Allocation += 1`，而该资源不会真正回到 `Available`。
    pub fn transfer(&mut self, tid: ThreadId, res: usize) {
        if res >= self.available.len() {
            return;
        }
        let len = self.available.len();
        let need_row = Self::row(&mut self.need, tid, len);
        need_row[res] = need_row[res].saturating_sub(1);
        let alloc_row = Self::row(&mut self.allocation, tid, len);
        alloc_row[res] += 1;
        self.available[res] = self.available[res].saturating_sub(1);
    }

    /// 取得线程对应的矩阵行，必要时创建并扩容。
    fn row<'a>(
        map: &'a mut BTreeMap<ThreadId, Vec<usize>>,
        tid: ThreadId,
        len: usize,
    ) -> &'a mut Vec<usize> {
        let row = map.entry(tid).or_insert_with(|| vec![0; len]);
        if row.len() < len {
            row.resize(len, 0);
        }
        row
    }

    /// 在“假设存在一次请求”的前提下执行安全性检查。
    ///
    /// `request` 为 `Some((tid, res, amount))` 表示额外假设线程 `tid` 对
    /// 资源 `res` 的 `Need` 增加 `amount`；为 `None` 时检查当前真实状态。
    fn is_safe_with(&self, request: Option<(ThreadId, usize, usize)>) -> bool {
        let m = self.available.len();
        // Work 向量初值为 Available。
        let mut work = self.available.clone();
        // Finish 向量：只统计出现在 Allocation 或 Need 中的线程。
        let mut tids: Vec<ThreadId> =
            self.allocation.keys().chain(self.need.keys()).copied().collect();
        if let Some((tid, _, _)) = request {
            if !tids.contains(&tid) {
                tids.push(tid);
            }
        }
        tids.sort_unstable();
        tids.dedup();
        let mut finish = vec![false; tids.len()];

        // 反复寻找 Need[i] <= Work 的线程，直到无法推进。
        loop {
            let mut progressed = false;
            for (i, tid) in tids.iter().enumerate() {
                if finish[i] {
                    continue;
                }
                let need = self.need.get(tid);
                let can_finish = (0..m).all(|j| {
                    let required = need.map_or(0, |row| row.get(j).copied().unwrap_or(0))
                        + match request {
                            Some((req_tid, req_res, amount))
                                if req_tid == *tid && req_res == j =>
                            {
                                amount
                            }
                            _ => 0,
                        };
                    required <= work[j]
                });
                if can_finish {
                    if let Some(row) = self.allocation.get(tid) {
                        for (j, w) in work.iter_mut().enumerate() {
                            *w += row.get(j).copied().unwrap_or(0);
                        }
                    }
                    finish[i] = true;
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        // Finish 全为 true 才表示系统安全。
        finish.iter().all(|done| *done)
    }
}
