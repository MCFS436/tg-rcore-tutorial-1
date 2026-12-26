#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use user_lib::{
    close, exit, fork, fstat, link, open, read, unlink, waitpid, write, OpenFlags, Stat,
};

// 教学目标：观察“目录项引用”和“打开引用”是两套生命周期。
// 通过 inode 号是否被下一个新文件复用，可以反推 inode 是否真正被回收。

const A: &str = "l4_a\0";
const B: &str = "l4_b\0";
const C: &str = "l4_c\0";
const D: &str = "l4_d\0";
const E: &str = "l4_e\0";
const X: &str = "l4_x\0";
const Y: &str = "l4_y\0";
const F: &str = "l4_f\0";

fn create(path: &str, data: &[u8]) -> usize {
    let fd = open(path, OpenFlags::CREATE | OpenFlags::WRONLY);
    assert!(fd >= 3, "open failed for expected new file");
    let fd = fd as usize;
    assert_eq!(write(fd, data), data.len() as isize);
    fd
}

fn stat_of(fd: usize) -> Stat {
    let mut st = Stat::new();
    assert_eq!(fstat(fd, &mut st), 0);
    st
}

#[unsafe(no_mangle)]
extern "C" fn main() -> i32 {
    // ---------- 1. unlink 后仍可通过旧 fd 读写 ----------
    let fd = create(A, b"AAAA");
    close(fd);

    let fd_a = open(A, OpenFlags::RDONLY);
    assert!(fd_a >= 3);
    let fd_a = fd_a as usize;
    let ino_a = stat_of(fd_a).ino;
    assert_eq!(stat_of(fd_a).nlink, 1);

    assert_eq!(unlink(A), 0);
    assert_eq!(open(A, OpenFlags::RDONLY), -1, "path must disappear");
    assert_eq!(stat_of(fd_a).nlink, 0, "orphaned inode still has an open fd");

    let mut buf = [0u8; 4];
    assert_eq!(read(fd_a, &mut buf), 4);
    assert_eq!(&buf, b"AAAA");
    println!("[L4] unlinked-but-open inode {} is still readable (nlink=0)", ino_a);

    // 此时创建 B：A 还没有回收，B 必须拿到另一个 inode。
    let fd_b = create(B, b"BBBB");
    let ino_b = stat_of(fd_b).ino;
    close(fd_b);
    assert_ne!(ino_b, ino_a, "A must not be reclaimed while fd_a is open");

    // 关闭 A 的最后一个引用，A 才被回收；随后创建 C 应复用 A 的 inode。
    assert_eq!(close(fd_a), 0);
    let fd_c = create(C, b"CCCC");
    let ino_c = stat_of(fd_c).ino;
    close(fd_c);
    assert_eq!(ino_c, ino_a, "C should reuse the reclaimed inode of A");
    println!("[L4] after last close, recreated file reused inode {} (B used {})", ino_c, ino_b);

    // ---------- 2. fork 继承 fd，子进程关闭不能提前回收 ----------
    let fd = create(D, b"DDDD");
    close(fd);
    let fd_d = open(D, OpenFlags::RDONLY);
    assert!(fd_d >= 3);
    let fd_d = fd_d as usize;
    let ino_d = stat_of(fd_d).ino;
    assert_eq!(unlink(D), 0);

    let pid = fork();
    assert!(pid >= 0);
    if pid == 0 {
        assert_eq!(close(fd_d), 0);
        exit(0);
    }
    let mut exit_code = 0i32;
    assert_eq!(waitpid(pid, &mut exit_code), pid);
    assert_eq!(exit_code, 0);

    // 子进程的 fd 副本已关闭，但父进程的 fd 仍然有效。
    let mut buf2 = [0u8; 4];
    assert_eq!(read(fd_d, &mut buf2), 4);
    assert_eq!(&buf2, b"DDDD");
    println!("[L4] child close did not reclaim inode {}; parent fd still reads", ino_d);
    assert_eq!(close(fd_d), 0);

    // 父进程最后一个 fd 关闭后，再创建 E 应复用 D 的 inode。
    let fd_e = create(E, b"EEEE");
    let ino_e = stat_of(fd_e).ino;
    close(fd_e);
    assert_eq!(ino_e, ino_d, "E should reuse D after the last inherited fd closed");
    println!("[L4] after parent close, recreated file reused inode {}", ino_e);

    // ---------- 3. 硬链接：目录项引用与打开引用同时生效 ----------
    let fd = create(X, b"XXXX");
    close(fd);
    assert_eq!(link(X, Y), 0);

    let fd_y = open(Y, OpenFlags::RDONLY);
    assert!(fd_y >= 3);
    let fd_y = fd_y as usize;
    let st_y = stat_of(fd_y);
    assert_eq!(st_y.nlink, 2);
    let ino_x = st_y.ino;

    assert_eq!(unlink(X), 0);
    assert_eq!(stat_of(fd_y).nlink, 1);
    assert_eq!(open(X, OpenFlags::RDONLY), -1);

    assert_eq!(unlink(Y), 0);
    assert_eq!(stat_of(fd_y).nlink, 0);
    let mut buf3 = [0u8; 4];
    assert_eq!(read(fd_y, &mut buf3), 4);
    assert_eq!(&buf3, b"XXXX");
    assert_eq!(close(fd_y), 0);

    let fd_f = create(F, b"FFFF");
    let ino_f = stat_of(fd_f).ino;
    close(fd_f);
    assert_eq!(ino_f, ino_x, "F should reuse the inode released by the last link close");
    println!("[L4] hardlink removal + last close reclaimed inode {}", ino_f);

    println!("Lab04 OK: open references delay inode reclamation across unlink and fork");
    0
}
