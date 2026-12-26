#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use core::ptr::{read_volatile, write_volatile};
use user_lib::{mmap, munmap, trace, trace_read, trace_write, SyscallId};

// 教学目标：
// 1. 100 MiB 只预约、不立即分配物理页；
// 2. 第一次读写才触发缺页并统计；
// 3. 只读区域拒绝写、munmap 回收驻留页；
// 4. 虚拟字节数与驻留页数必须分开统计。

const LAZY: usize = 1;
const PAGE: usize = 4096;

fn mmap_flags(addr: usize, len: usize, prot: usize, flags: usize) -> isize {
    unsafe {
        user_lib::native::syscall6(
            SyscallId::MMAP,
            addr,
            len,
            prot,
            flags,
            0,
            0,
        )
    }
}

fn stats() -> [usize; 4] {
    let mut s = [0usize; 4];
    assert_eq!(trace(3, 0, s.as_mut_ptr() as usize), 0);
    s
}

fn reset_stats() {
    assert_eq!(trace(4, 0, 0), 0);
}

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    println!("Lab02: demand paging and reservation tracking");

    let base: usize = 0x3000_0000;
    let len: usize = 100 * 1024 * 1024;
    reset_stats();

    // 1) 预约 100 MiB，不产生物理页，也不产生缺页。
    assert_eq!(mmap_flags(base, len, 3, LAZY), 0);
    let s = stats();
    assert_eq!(s[0], len);
    assert_eq!(s[1], 0);
    assert_eq!(s[2], 0);
    assert_eq!(s[3], 0);
    println!("[DEMAND] after mmap: virtual={} resident={} faults={}", s[0], s[1], s[2]);

    // 预约区不能被后来者覆盖；立即映射同样要拒绝。
    assert_eq!(mmap_flags(base + 0x1000, PAGE, 3, LAZY), -1);
    assert_eq!(mmap(base + 0x2000, PAGE, 3), -1);
    // 尚未访问的页翻译失败，但不会触发缺页。
    assert_eq!(trace_read(base as *const u8), None);

    // 2) 第一次访问第 2 页和 2 MiB 处，各自触发一次缺页。
    let p1 = base + PAGE;
    let p2 = base + 0x80_0000;
    unsafe {
        write_volatile(p1 as *mut u8, 0xA5);
        assert_eq!(read_volatile(p1 as *const u8), 0xA5);
        write_volatile(p2 as *mut u8, 0x11);
        assert_eq!(read_volatile(p2 as *const u8), 0x11);
    }
    // 对已经驻留的页再次写入，不应新增缺页。
    unsafe { write_volatile(p1 as *mut u8, 0x5A) };
    let s = stats();
    assert_eq!(s[0], len);
    assert_eq!(s[1], 2);
    assert_eq!(s[2], 2);
    assert_eq!(s[3], 2);
    println!("[DEMAND] after 2 touches: virtual={} resident={} faults={}", s[0], s[1], s[2]);

    // 远端页仍未访问，翻译失败且不增加缺页。
    assert_eq!(trace_read((base + len - PAGE) as *const u8), None);
    assert_eq!(stats()[2], 2);

    // 3) 只读懒分配：第一次读触发缺页，随后写权限检查必须失败。
    let ro: usize = 0x4000_0000;
    assert_eq!(mmap_flags(ro, PAGE, 1, LAZY), 0);
    let _ = unsafe { read_volatile(ro as *const u8) };
    let s = stats();
    assert_eq!(s[0], len + PAGE);
    assert_eq!(s[1], 3);
    assert_eq!(s[2], 3);
    assert_eq!(trace_write(ro as *const u8, 0), -1);

    // 解除只读页，虚拟字节与驻留页都要减少。
    assert_eq!(munmap(ro, PAGE), 0);
    let s = stats();
    assert_eq!(s[0], len);
    assert_eq!(s[1], 2);
    assert_eq!(s[3], 3);

    // 4) 解除一个从未驻留的页：虚拟字节减少，驻留页不变。
    assert_eq!(munmap(base, PAGE), 0);
    let s = stats();
    assert_eq!(s[0], len - PAGE);
    assert_eq!(s[1], 2);
    println!("[DEMAND] after unmapping a cold page: virtual={} resident={}", s[0], s[1]);

    // 解除剩余预约区，驻留页全部回收；页故障与累计分配数保留。
    assert_eq!(munmap(base + PAGE, len - PAGE), 0);
    let s = stats();
    assert_eq!(s[0], 0);
    assert_eq!(s[1], 0);
    assert_eq!(s[2], 3);
    assert_eq!(s[3], 3);
    println!("[DEMAND] after munmap all: virtual={} resident={} faults={} allocated={}", s[0], s[1], s[2], s[3]);

    // 5) 同一地址可以立即映射，立即映射计入驻留页和累计分配页。
    assert_eq!(mmap(base, 2 * PAGE, 3), 0);
    let s = stats();
    assert_eq!(s[0], 2 * PAGE);
    assert_eq!(s[1], 2);
    assert_eq!(s[2], 3);
    assert_eq!(s[3], 5);
    assert_eq!(munmap(base, 2 * PAGE), 0);
    assert_eq!(stats()[0], 0);
    assert_eq!(stats()[1], 0);

    println!("Lab02 OK: lazy reservation, demand faults, restoration and reclamation verified");
    0
}
