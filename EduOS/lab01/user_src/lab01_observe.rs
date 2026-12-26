#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use core::ptr::{read_volatile, write_volatile};
use user_lib::{mmap, munmap, trace, trace_read, trace_write, SyscallId};

// 教学目标：
// 1. 用 trace 的 0/1 请求验证非法用户地址不会让内核崩溃；
// 2. 用 mmap 构造跨页缓冲区，验证内核按页检查、按页复制；
// 3. 查询系统调用事件环，把“调用号—参数—返回值—耗时”串成可读轨迹。
//
// 事件布局（与内核 trace 请求 3 的约定一致）：
// [seq, pid, syscall_id, result, arg0, arg1, elapsed_ticks]

const EVENT_N: usize = 5;
const FIELDS: usize = 7;

fn raw_write(ptr: usize, len: usize) -> isize {
    // 直接使用系统调用，才能把非法地址传给内核；普通 write 包装会先构造切片。
    unsafe { user_lib::native::syscall3(SyscallId::WRITE, 1, ptr, len) }
}

fn name(id: usize) -> &'static str {
    match id {
        x if x == SyscallId::WRITE.0 => "write",
        x if x == SyscallId::MMAP.0 => "mmap",
        x if x == SyscallId::MUNMAP.0 => "munmap",
        x if x == SyscallId::TRACE.0 => "trace",
        _ => "other",
    }
}

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    println!("Lab01: safe usercopy + syscall event ring");

    // 清空事件环，接下来只观察一个短交互序列。
    assert_eq!(trace(5, 0, 0), 0);

    // 1) 一次普通输出，事件到 write。
    let hello = b"lab01: hello from a checked user buffer\n";
    assert_eq!(raw_write(hello.as_ptr() as usize, hello.len()), hello.len() as isize);

    // 2) 映射两页，为跨页访问做准备。
    let start: usize = 0x2000_0000;
    let len: usize = 8192;
    assert_eq!(mmap(start, len, 3), 0);

    // 3) 在页边界处放置六个字节，然后用它做一次跨页 write。
    //    首地址是 4096-3，因此 3 个字节在第一页、3 个字节在第二页。
    for i in 0..len {
        unsafe { write_volatile((start + i) as *mut u8, 0) };
    }
    let cross = b"XYZCBA\n";
    for (i, byte) in cross.iter().enumerate() {
        unsafe { write_volatile((start + 4093 + i) as *mut u8, *byte) };
    }
    assert_eq!(raw_write(start + 4093, cross.len()), cross.len() as isize);
    for (i, byte) in cross.iter().enumerate() {
        assert_eq!(trace_read((start + 4093 + i) as *const u8), Some(*byte));
    }

    // 4) 解除映射，事件到 munmap。
    assert_eq!(munmap(start, len), 0);
    assert_eq!(trace_read(start as *const u8), None);

    // 5) 非法地址必须被拒绝，且内核不能因此 panic。
    assert_eq!(raw_write(0x8020_0000, 8), -1);
    assert_eq!(trace_read(0x8020_0000usize as *const u8), None);
    assert_eq!(trace_write(0x8020_0000usize as *const u8, 0), -1);

    // 快照：trace 查询不进入事件环，所以在这段操作之后事件数应稳定为 5。
    let event_count = trace(4, 0, 0);
    assert_eq!(event_count, EVENT_N as isize);
    let mut snap = [[0usize; FIELDS]; EVENT_N];
    for i in 0..EVENT_N {
        assert_eq!(trace(3, i, snap[i].as_mut_ptr() as usize), 0);
    }

    println!("-- event snapshot (oldest first) --");
    for i in (0..EVENT_N).rev() {
        let e = snap[i];
        println!(
            "[EVENT] seq={} pid={} id={} ({}), ret={}, arg0={:#x}, arg1={:#x}, elapsed_ticks={}",
            e[0],
            e[1],
            e[2],
            name(e[2]),
            e[3] as isize,
            e[4],
            e[5],
            e[6]
        );
    }

    println!(
        "-- syscall counts -- write={}, trace={}, exit={} (the last trace query counts itself)",
        trace(2, SyscallId::WRITE.0, 0),
        trace(2, SyscallId::TRACE.0, 0),
        trace(2, SyscallId::EXIT.0, 0)
    );

    assert!(trace_read(start as *const u8).is_none());
    println!("Lab01 OK: bad user pointers rejected, cross-page copy and event ring verified");
    0
}
