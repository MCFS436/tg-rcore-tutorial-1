#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use user_lib::{
    enable_deadlock_detect, exit, gettid, mutex_create, mutex_lock, mutex_unlock,
    sched_yield, semaphore_create, semaphore_down, semaphore_up, thread_create, waittid,
};

// 教学目标：
// 1. 互斥锁与信号量使用同一张资源账本，能发现跨类型的循环等待；
// 2. 线程退出时归还它仍持有的资源，并唤醒等待者；
// 3. 拒绝不安全请求时，输出持有/等待关系，解释“为什么拒绝”。

static M_ID: AtomicUsize = AtomicUsize::new(0);
static S_ID: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicUsize = AtomicUsize::new(0);
static GO: AtomicUsize = AtomicUsize::new(0);
static REJECTED: AtomicI32 = AtomicI32::new(0);

fn m() -> usize {
    M_ID.load(Ordering::Relaxed)
}
fn s() -> usize {
    S_ID.load(Ordering::Relaxed)
}
/// 持有互斥锁，再等待信号量。
fn mixed_t1(_arg: usize) {
    assert_eq!(mutex_lock(m()), 0);
    READY.fetch_add(1, Ordering::Relaxed);
    while GO.load(Ordering::Relaxed) == 0 {
        sched_yield();
    }

    let result = semaphore_down(s());
    if result == -0xDEAD {
        REJECTED.fetch_or(1, Ordering::Relaxed);
    } else {
        // -1 表示本次请求曾阻塞，被唤醒后资源已转交；不是失败。
        assert!(result == 0 || result == -1);
        semaphore_up(s());
    }
    // 故意不在退出前解锁：M 应由线程退出清理归还。
    exit(0);
}

/// 持有信号量，再等待互斥锁，与 t1 构成相反顺序。
fn mixed_t2(_arg: usize) {
    assert_eq!(semaphore_down(s()), 0);
    READY.fetch_add(1, Ordering::Relaxed);
    while GO.load(Ordering::Relaxed) == 0 {
        sched_yield();
    }

    let result = mutex_lock(m());
    if result == -0xDEAD {
        REJECTED.fetch_or(2, Ordering::Relaxed);
    } else {
        // 阻塞后由 wakeup 转交锁时，系统调用返回 -1；此时已经持有锁。
        assert!(result == 0 || result == -1);
        mutex_unlock(m());
    }
    semaphore_up(s());
    exit(0);
}

/// 先创建互斥锁 0 与信号量 0，故意让二者在各自列表中的下标相同，
/// 验证统一资源编码不会把不同种类的资源混为一谈。
fn mixed_resource_test() {
    REJECTED.store(0, Ordering::Relaxed);
    let mutex_id = mutex_create(true) as usize;
    let sem_id = semaphore_create(1) as usize;
    assert_eq!(mutex_id, 0);
    assert_eq!(sem_id, 0);

    M_ID.store(mutex_id, Ordering::Relaxed);
    S_ID.store(sem_id, Ordering::Relaxed);
    READY.store(0, Ordering::Relaxed);
    GO.store(0, Ordering::Relaxed);

    let t1 = thread_create(mixed_t1 as *const () as usize, 0) as usize;
    let t2 = thread_create(mixed_t2 as *const () as usize, 0) as usize;

    // 用用户态计数 + sched_yield 做“出发门”，避免把同步用的信号量也
    // 塞进 Banker 资源模型，从而让被测的混合死锁场景更干净。
    while READY.load(Ordering::Relaxed) < 2 {
        sched_yield();
    }
    GO.store(1, Ordering::Relaxed);

    assert_eq!(waittid(t1), 0, "t1 should recover after the other side releases");
    assert_eq!(waittid(t2), 0, "t2 should recover after rejecting");
    assert_ne!(
        REJECTED.load(Ordering::Relaxed),
        0,
        "mixed mutex+semaphore cycle must be rejected"
    );
    println!(
        "[L5] mixed resource cycle rejected (mask={}), both threads recovered",
        REJECTED.load(Ordering::Relaxed)
    );
}

/// 获取一把锁后直接退出，不调用 unlock。
fn cleanup_worker(_arg: usize) {
    assert_eq!(mutex_lock(m()), 0);
    let tid = gettid();
    println!("[L5] worker {} is exiting while holding mutex {}", tid, m());
    exit(0);
}

fn thread_exit_cleanup_test() {
    let mutex_id = mutex_create(true) as usize;
    M_ID.store(mutex_id, Ordering::Relaxed);
    let tid = thread_create(cleanup_worker as *const () as usize, 0) as usize;
    assert_eq!(waittid(tid), 0);

    // 如果 worker 退出时没有归还锁，这里会永久阻塞。
    assert_eq!(mutex_lock(mutex_id), 0);
    assert_eq!(mutex_unlock(mutex_id), 0);
    println!("[L5] thread exit released the mutex it still held");
}

fn relock_test() {
    let mutex_id = mutex_create(true) as usize;
    M_ID.store(mutex_id, Ordering::Relaxed);
    assert_eq!(mutex_lock(mutex_id), 0);
    assert_eq!(mutex_lock(mutex_id), -0xDEAD);
    assert_eq!(mutex_unlock(mutex_id), 0);
    println!("[L5] same-thread re-lock still rejected with -0xDEAD");
}

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    println!("Lab05: unified resource ledger and thread-exit cleanup");
    assert_eq!(enable_deadlock_detect(true), 0);

    mixed_resource_test();
    thread_exit_cleanup_test();
    relock_test();

    println!("Lab05 OK: mixed-resource detection, safe rejection and exit cleanup verified");
    0
}
