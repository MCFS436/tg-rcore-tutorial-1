//! 处理器管理模块
//!
//! 定义 `PROCESSOR` 全局变量和 `ProcManager` 进程管理器。
//!
//! ## 设计思路
//!
//! 进程管理分为两部分：
//! - `PROCESSOR`：封装 `PManager`，提供全局访问接口，管理当前运行的进程
//! - `ProcManager`：实现 `Manage` 和 `Schedule` trait，负责进程的存储和调度
//!
//! ## 调度算法
//!
//! 使用 **stride 调度算法**：
//! - 每个进程维护 `stride`（已经运行的“长度”）和 `pass`（每次调度后的增量）
//! - `pass = BIG_STRIDE / priority`，优先级越高，pass 越小，获得的 CPU 时间越多
//! - `fetch`：在就绪进程中选出 stride 最小者，并将其 stride 加上自己的 pass
//!
//! 测例规模很小，这里直接线性扫描就绪队列找最小值，简单且不易出错。
//!
//! 教程阅读建议：
//!
//! - 先看 `ProcManager`：理解“存储结构(BTreeMap) + 调度结构(VecDeque)”双结构搭配；
//! - 再看 `Manage` 与 `Schedule` trait：理解抽象层如何为后续替换调度算法留接口；
//! - 最后结合 `ch5/src/main.rs` 中对 `PROCESSOR` 的调用观察状态流转。

use crate::process::Process;
use alloc::collections::{BTreeMap, VecDeque};
use core::cell::UnsafeCell;
use tg_task_manage::{Manage, PManager, ProcId, Schedule};

/// stride 值过大时的重基准阈值。
///
/// 当某个进程的 stride 超过该值时，从所有进程中减去当前的最小 stride，
/// 使数值整体回落，从而避免 `usize` 溢出后发生错误的优先级反转。
const REBASE_THRESHOLD: usize = usize::MAX / 2;

/// 处理器全局管理器
///
/// 封装 `PManager<Process, ProcManager>`，通过 `UnsafeCell` 提供内部可变性。
/// 在单核环境下是安全的，因为不会出现并发访问。
pub struct Processor {
    inner: UnsafeCell<PManager<Process, ProcManager>>,
}

unsafe impl Sync for Processor {}

impl Processor {
    /// 创建新的处理器管理器（编译期常量初始化）
    pub const fn new() -> Self {
        Self {
            inner: UnsafeCell::new(PManager::new()),
        }
    }

    /// 获取内部 PManager 的可变引用
    #[inline]
    pub fn get_mut(&self) -> &mut PManager<Process, ProcManager> {
        unsafe { &mut (*self.inner.get()) }
    }
}

/// 全局处理器管理器实例
pub static PROCESSOR: Processor = Processor::new();

/// 进程管理器
///
/// 负责管理所有进程实体和调度队列：
/// - `tasks`：以 ProcId 为键的进程映射表，存储所有进程实体
/// - `ready_queue`：就绪队列，存储等待执行的进程 PID
///
/// 调度策略为 stride 调度：`fetch` 时选择 stride 最小的就绪进程，
/// 并把该进程的 stride 增加其对应的 pass。
pub struct ProcManager {
    /// 所有进程实体的映射表
    tasks: BTreeMap<ProcId, Process>,
    /// 就绪队列（stride 调度，fetch 时扫描取最小值）
    ready_queue: VecDeque<ProcId>,
}

impl ProcManager {
    /// 创建新的进程管理器
    pub fn new() -> Self {
        Self {
            tasks: BTreeMap::new(),
            ready_queue: VecDeque::new(),
        }
    }
}

/// 实现 Manage trait：进程实体的增删查
impl Manage<Process, ProcId> for ProcManager {
    /// 插入新进程到进程表
    #[inline]
    fn insert(&mut self, id: ProcId, task: Process) {
        self.tasks.insert(id, task);
    }

    /// 根据 PID 获取进程的可变引用
    #[inline]
    fn get_mut(&mut self, id: ProcId) -> Option<&mut Process> {
        self.tasks.get_mut(&id)
    }

    /// 从进程表中删除进程（回收资源）
    #[inline]
    fn delete(&mut self, id: ProcId) {
        self.tasks.remove(&id);
    }
}

/// 实现 Schedule trait：stride 调度
impl Schedule<ProcId> for ProcManager {
    /// 将进程加入就绪队列尾部
    ///
    /// stride 调度本身与入队顺序无关，这里仅把进程加入“可运行集合”。
    fn add(&mut self, id: ProcId) {
        self.ready_queue.push_back(id);
    }

    /// 从就绪队列中取出 stride 最小的进程，并累加其 stride
    ///
    /// 若存在多个 stride 相同的最小值，取就绪队列中靠前的一个，
    /// 这样既保证公平，也避免某些进程被长期饿死。
    fn fetch(&mut self) -> Option<ProcId> {
        // 线性扫描所有就绪进程，找到 stride 最小者的下标。
        let mut best: Option<(usize, usize, ProcId)> = None; // (stride, index, pid)
        for (index, &pid) in self.ready_queue.iter().enumerate() {
            let Some(task) = self.tasks.get(&pid) else {
                continue;
            };
            match best {
                // 严格小于才替换，因此相等时保留更靠前的进程。
                Some((best_stride, _, _)) if best_stride <= task.stride => {}
                _ => best = Some((task.stride, index, pid)),
            }
        }
        let (_, index, pid) = best?;
        // 选中的进程离开就绪队列，开始运行。
        self.ready_queue.remove(index);

        if let Some(task) = self.tasks.get_mut(&pid) {
            // 获得调度后，stride 累加自己的 pass。
            task.stride = task.stride.saturating_add(task.pass);
            #[cfg(feature = "stride-trace")]
            if task.priority != Process::DEFAULT_PRIORITY {
                tg_console::println!(
                    "[SCHED] pid={} priority={} stride={}",
                    pid.get_usize(),
                    task.priority,
                    task.stride
                );
            }
        }

        // 防止 stride 无限增长导致溢出：必要时整体减去最小 stride。
        let min_stride = self.tasks.values().map(|task| task.stride).min()?;
        if min_stride >= REBASE_THRESHOLD {
            for task in self.tasks.values_mut() {
                task.stride -= min_stride;
            }
        }

        Some(pid)
    }
}
