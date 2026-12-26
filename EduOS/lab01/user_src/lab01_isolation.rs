#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use user_lib::{trace, SyscallId};

// 教学目标：
// 第二个任务启动时，事件环应为空；计数和事件都属于当前 Process，
// 而不是上一个任务结束后留下的全局状态。
//
// 这个程序不打印任何内容，直到完成第一次查询，避免 write 系统调用抢先产生事件。

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    let before = trace(4, 0, 0);
    assert_eq!(before, 0);

    let msg = b"lab01: second task has its own ring\n";
    unsafe {
        user_lib::native::syscall3(
            SyscallId::WRITE,
            1,
            msg.as_ptr() as usize,
            msg.len(),
        );
    }

    let after = trace(4, 0, 0);
    assert_eq!(after, 1);

    let mut event = [0usize; 7];
    assert_eq!(trace(3, 0, event.as_mut_ptr() as usize), 0);
    assert_eq!(event[0], 1);
    assert_eq!(event[1], 1); // 本实验的第二个任务，pid 为 1
    assert_eq!(event[2], SyscallId::WRITE.0);

    println!("Lab01 isolation OK: new process starts with an empty event ring");
    0
}
