//! # 第四章：地址空间
//!
//! 本章在第三章基础上，为用户进程提供独立的 Sv39 地址空间。

#![no_std]
#![no_main]
#![cfg_attr(target_arch = "riscv64", deny(warnings, missing_docs))]
#![cfg_attr(not(target_arch = "riscv64"), allow(dead_code, unused_imports))]
#![allow(incomplete_features)]

mod process;

#[macro_use]
extern crate tg_console;
extern crate alloc;

use crate::{
    impls::{Sv39Manager, SyscallContext},
    process::Process,
};
use alloc::{alloc::alloc, vec::Vec};
use core::{alloc::Layout, cell::UnsafeCell};
use impls::Console;
use riscv::register::*;
#[cfg(not(target_arch = "riscv64"))]
use stub::Sv39;
use tg_console::log;
use tg_kernel_context::{foreign::MultislotPortal, LocalContext};
#[cfg(target_arch = "riscv64")]
use tg_kernel_vm::page_table::Sv39;
use tg_kernel_vm::{
    page_table::{MmuMeta, VAddr, VmFlags, VmMeta, PPN, VPN},
    AddressSpace,
};
use tg_sbi;
use tg_syscall::Caller;
use xmas_elf::ElfFile;

#[cfg(target_arch = "riscv64")]
const fn build_flags(s: &str) -> VmFlags<Sv39> {
    VmFlags::build_from_str(s)
}

#[cfg(target_arch = "riscv64")]
fn parse_flags(s: &str) -> Result<VmFlags<Sv39>, ()> {
    s.parse()
}

#[cfg(not(target_arch = "riscv64"))]
use stub::{build_flags, parse_flags};

#[cfg(target_arch = "riscv64")]
core::arch::global_asm!(include_str!(env!("APP_ASM")));

#[cfg(target_arch = "riscv64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.entry")]
unsafe extern "C" fn _start() -> ! {
    const STACK_SIZE: usize = 6 * 4096;
    #[unsafe(link_section = ".boot.stack")]
    static mut STACK: [u8; STACK_SIZE] = [0u8; STACK_SIZE];
    core::arch::naked_asm!(
        "la sp, {stack} + {stack_size}",
        "j {main}",
        stack = sym STACK,
        stack_size = const STACK_SIZE,
        main = sym rust_main,
    );
}

const MEMORY: usize = 24 << 20;
const PROTAL_TRANSIT: VPN<Sv39> = VPN::MAX;

struct ProcessList(UnsafeCell<Vec<Process>>);
unsafe impl Sync for ProcessList {}
impl ProcessList {
    const fn new() -> Self { Self(UnsafeCell::new(Vec::new())) }
    unsafe fn get_mut(&self) -> &mut Vec<Process> { unsafe { &mut *self.0.get() } }
}
static PROCESSES: ProcessList = ProcessList::new();

/// 系统调用计数缓冲区（对 trace 仍保持兼容）。
const SYS_CALL_COUNT: usize = 512;
struct TraceBuf(UnsafeCell<[u16; SYS_CALL_COUNT]>);
unsafe impl Sync for TraceBuf {}
static TRACE_BUF: TraceBuf = TraceBuf(UnsafeCell::new([0u16; SYS_CALL_COUNT]));

/// 内核主函数。
extern "C" fn rust_main() -> ! {
    let layout = tg_linker::KernelLayout::locate();
    unsafe { layout.zero_bss() };
    tg_console::init_console(&Console);
    tg_console::set_log_level(option_env!("LOG"));
    tg_console::test_log();

    tg_kernel_alloc::init(layout.start() as _);
    unsafe {
        tg_kernel_alloc::transfer(core::slice::from_raw_parts_mut(
            layout.end() as _,
            MEMORY - layout.len(),
        ))
    };

    let portal_size = MultislotPortal::calculate_size(1);
    let portal_layout = Layout::from_size_align(portal_size, 1 << Sv39::PAGE_BITS).unwrap();
    let portal_ptr = unsafe { alloc(portal_layout) };
    assert!(portal_layout.size() < 1 << Sv39::PAGE_BITS);

    let mut ks = kernel_space(layout, MEMORY, portal_ptr as _);
    let portal_idx = PROTAL_TRANSIT.index_in(Sv39::MAX_LEVEL);
    for (i, elf) in tg_linker::AppMeta::locate().iter().enumerate() {
        let base = elf.as_ptr() as usize;
        log::info!("detect app[{i}]: {base:#x}..{:#x}", base + elf.len());
        if let Some(process) = Process::new(ElfFile::new(elf).unwrap()) {
            process.address_space.root()[portal_idx] = ks.root()[portal_idx];
            unsafe { PROCESSES.get_mut().push(process) };
        }
    }

    const PAGE: Layout = unsafe {
        Layout::from_size_align_unchecked(2 << Sv39::PAGE_BITS, 1 << Sv39::PAGE_BITS)
    };
    let stack = unsafe { alloc(PAGE) };
    ks.map_extern(
        VPN::new((1 << 26) - 2)..VPN::new(1 << 26),
        PPN::new(stack as usize >> Sv39::PAGE_BITS),
        build_flags("_WRV"),
    );

    let mut scheduling = LocalContext::thread(schedule as *const () as _, false);
    *scheduling.sp_mut() = 1 << 38;
    unsafe { scheduling.execute() };
    log::error!("stval = {:#x}", stval::read());
    panic!("trap from scheduling thread: {:?}", scause::read().cause());
}

/// 调度函数。
extern "C" fn schedule() -> ! {
    let portal = unsafe { MultislotPortal::init_transit(PROTAL_TRANSIT.base().val(), 1) };
    tg_syscall::init_io(&SyscallContext);
    tg_syscall::init_process(&SyscallContext);
    tg_syscall::init_scheduling(&SyscallContext);
    tg_syscall::init_clock(&SyscallContext);
    tg_syscall::init_trace(&SyscallContext);
    tg_syscall::init_memory(&SyscallContext);

    unsafe { (*TRACE_BUF.0.get()).fill(0) };
    while !unsafe { PROCESSES.get_mut().is_empty() } {
        let ctx = unsafe { &mut PROCESSES.get_mut()[0].context };
        unsafe { ctx.execute(portal, ()) };

        match scause::read().cause() {
            scause::Trap::Exception(scause::Exception::UserEnvCall) => {
                use tg_syscall::{SyscallId as Id, SyscallResult as Ret};
                let ctx = &mut ctx.context;
                let id: Id = ctx.a(7).into();
                let args = [ctx.a(0), ctx.a(1), ctx.a(2), ctx.a(3), ctx.a(4), ctx.a(5)];
                if id.0 < SYS_CALL_COUNT {
                    unsafe { (*TRACE_BUF.0.get())[id.0] = (*TRACE_BUF.0.get())[id.0].saturating_add(1) };
                }
                match tg_syscall::handle(Caller { entity: 0, flow: 0 }, id, args) {
                    Ret::Done(ret) => match id {
                        Id::EXIT => { unsafe { (*TRACE_BUF.0.get()).fill(0); PROCESSES.get_mut().remove(0) }; }
                        _ => {
                            *ctx.a_mut(0) = ret as _;
                            ctx.move_next();
                        }
                    },
                    Ret::Unsupported(_) => {
                        log::info!("unsupported syscall id = {id:?}");
                        unsafe { (*TRACE_BUF.0.get()).fill(0); PROCESSES.get_mut().remove(0) };
                    }
                }
            }
            e => {
                log::error!(
                    "unsupported trap = {e:?}, stval = {:#x}, sepc = {:#x}",
                    stval::read(),
                    ctx.context.pc()
                );
                unsafe { (*TRACE_BUF.0.get()).fill(0); PROCESSES.get_mut().remove(0) };
            }
        }
    }
    tg_sbi::shutdown(false)
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    log::error!("{info}");
    tg_sbi::shutdown(true)
}

fn kernel_space(
    layout: tg_linker::KernelLayout,
    memory: usize,
    portal: usize,
) -> AddressSpace<Sv39, Sv39Manager> {
    let mut space = AddressSpace::<Sv39, Sv39Manager>::new();
    for region in layout.iter() {
        log::info!("{region}");
        use tg_linker::KernelRegionTitle::*;
        let flags = match region.title {
            Text => "X_RV",
            Rodata => "__RV",
            Data | Boot => "_WRV",
        };
        let s = VAddr::<Sv39>::new(region.range.start);
        let e = VAddr::<Sv39>::new(region.range.end);
        space.map_extern(s.floor()..e.ceil(), PPN::new(s.floor().val()), build_flags(flags));
    }

    log::info!("(heap) ---> {:#10x}..{:#10x}", layout.end(), layout.start() + memory);
    let s = VAddr::<Sv39>::new(layout.end());
    let e = VAddr::<Sv39>::new(layout.start() + memory);
    space.map_extern(s.floor()..e.ceil(), PPN::new(s.floor().val()), build_flags("_WRV"));
    space.map_extern(
        PROTAL_TRANSIT..PROTAL_TRANSIT + 1,
        PPN::new(portal >> Sv39::PAGE_BITS),
        build_flags("__G_XWRV"),
    );
    println!();
    unsafe { riscv::register::satp::set(riscv::register::satp::Mode::Sv39, 0, space.root_ppn().val()) };
    space
}

mod impls {
    use crate::{build_flags, Sv39, TRACE_BUF, SYS_CALL_COUNT, PROCESSES};
    use alloc::{alloc::alloc_zeroed, collections::BTreeMap, string::String};
    use core::{alloc::Layout, ptr::NonNull};
    use tg_kernel_vm::{
        page_table::{MmuMeta, Pte, VAddr, VmFlags, PPN},
        PageManager,
    };
    use tg_syscall::*;

    /// Sv39 页表管理器。
    pub struct Sv39Manager {
        root: NonNull<Pte<Sv39>>,
        ref_counts: BTreeMap<usize, usize>,
    }

    impl Sv39Manager {
        const OWNED: VmFlags<Sv39> = unsafe { VmFlags::from_raw(1 << 8) };

        fn page_alloc<T>(count: usize) -> *mut T {
            unsafe {
                alloc_zeroed(Layout::from_size_align_unchecked(
                    count << Sv39::PAGE_BITS,
                    1 << Sv39::PAGE_BITS,
                ))
            }.cast()
        }

        fn p_to_v<T>(&self, ppn: PPN<Sv39>) -> NonNull<T> {
            let ptr = (ppn.val() << Sv39::PAGE_BITS) as *mut T;
            unsafe { NonNull::new_unchecked(ptr) }
        }
    }

    impl PageManager<Sv39> for Sv39Manager {
        fn new_root() -> Self {
            Self {
                root: NonNull::new(Self::page_alloc(1)).unwrap(),
                ref_counts: BTreeMap::new(),
            }
        }
        fn root_ptr(&self) -> NonNull<Pte<Sv39>> { self.root }
        fn root_ppn(&self) -> PPN<Sv39> {
            PPN::new(self.root.as_ptr() as usize >> Sv39::PAGE_BITS)
        }
        fn p_to_v<T>(&self, ppn: PPN<Sv39>) -> NonNull<T> {
            let ptr = (ppn.val() << Sv39::PAGE_BITS) as *mut T;
            unsafe { NonNull::new_unchecked(ptr) }
        }
        fn v_to_p<T>(&self, ptr: NonNull<T>) -> PPN<Sv39> {
            PPN::new(VAddr::<Sv39>::new(ptr.as_ptr() as _).floor().val())
        }
        fn check_owned(&self, pte: Pte<Sv39>) -> bool {
            pte.flags().contains(Self::OWNED)
        }
        fn allocate(&mut self, len: usize, flags: &mut VmFlags<Sv39>) -> NonNull<u8> {
            *flags |= Self::OWNED;
            NonNull::new(Self::page_alloc::<u8>(len)).unwrap()
        }
        fn deallocate(&mut self, pte: Pte<Sv39>, len: usize) -> usize {
            let ptr = self.p_to_v::<u8>(pte.ppn()).as_ptr();
            unsafe { alloc::alloc::dealloc(ptr, Layout::from_size_align_unchecked(len << Sv39::PAGE_BITS, 1 << Sv39::PAGE_BITS)) };
            len
        }
        fn drop_root(&mut self) {
            unsafe { alloc::alloc::dealloc(self.root.as_ptr().cast(), Layout::from_size_align_unchecked(1 << Sv39::PAGE_BITS, 1 << Sv39::PAGE_BITS)) };
        }
        fn ref_count(&self, ppn: PPN<Sv39>) -> usize {
            *self.ref_counts.get(&ppn.val()).unwrap_or(&0)
        }
        fn map_track(&mut self, ppn: PPN<Sv39>) {
            *self.ref_counts.entry(ppn.val()).or_insert(0) += 1;
        }
        fn unmap_track(&mut self, ppn: PPN<Sv39>) -> bool {
            let remove = if let Some(count) = self.ref_counts.get_mut(&ppn.val()) {
                *count = count.saturating_sub(1);
                *count == 0
            } else { true };
            if remove { self.ref_counts.remove(&ppn.val()); }
            remove
        }
    }

    pub struct Console;
    impl tg_console::Console for Console {
        fn put_char(&self, c: u8) { tg_sbi::console_putchar(c); }
    }

    pub struct SyscallContext;

    impl IO for SyscallContext {
        fn write(&self, caller: Caller, fd: usize, buf: usize, count: usize) -> isize {
            match fd {
                STDOUT | STDDEBUG => {
                    const READABLE: VmFlags<Sv39> = build_flags("U_RV");
                    if let Some(ptr) = unsafe { PROCESSES.get_mut() }.get_mut(caller.entity)
                        .and_then(|p| p.address_space.translate::<u8>(VAddr::new(buf), READABLE))
                    {
                        print!("{}", unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr.as_ptr(), count)) });
                        count as isize
                    } else { -1 }
                }
                _ => -1,
            }
        }
    }

    impl Process for SyscallContext {
        fn exit(&self, _caller: Caller, _status: usize) -> isize { 0 }
        fn sbrk(&self, caller: Caller, size: i32) -> isize {
            unsafe { PROCESSES.get_mut() }.get_mut(caller.entity)
                .and_then(|p| p.change_program_brk(size as isize))
                .map_or(-1, |old| old as isize)
        }
    }

    impl Scheduling for SyscallContext {
        fn sched_yield(&self, _caller: Caller) -> isize { 0 }
    }

    impl Clock for SyscallContext {
        fn clock_gettime(&self, caller: Caller, clock_id: ClockId, tp: usize) -> isize {
            const WRITABLE: VmFlags<Sv39> = build_flags("U_WRV");
            match clock_id {
                ClockId::CLOCK_MONOTONIC => {
                    if let Some(mut ptr) = unsafe { PROCESSES.get_mut() }.get_mut(caller.entity)
                        .and_then(|p| p.address_space.translate::<TimeSpec>(VAddr::new(tp), WRITABLE))
                    {
                        let time = riscv::register::time::read() * 10000 / 125;
                        unsafe { *ptr.as_mut() = TimeSpec { tv_sec: time / 1_000_000_000, tv_nsec: time % 1_000_000_000 } };
                        0
                    } else { -1 }
                }
                _ => -1,
            }
        }
    }

    impl Trace for SyscallContext {
        fn trace(&self, caller: Caller, request: usize, id: usize, data: usize) -> isize {
            let process = match unsafe { PROCESSES.get_mut() }.get_mut(caller.entity) {
                Some(p) => p,
                None => return -1,
            };
            match request {
                0 => {
                    const READABLE: VmFlags<Sv39> = build_flags("URV");
                    if let Some(ptr) = process.address_space.translate::<u8>(VAddr::new(id), READABLE) {
                        unsafe { *ptr.as_ptr() as isize }
                    } else { -1 }
                }
                1 => {
                    const WRITABLE: VmFlags<Sv39> = build_flags("UWV");
                    if let Some(mut ptr) = process.address_space.translate::<u8>(VAddr::new(id), WRITABLE) {
                        unsafe { *ptr.as_mut() = data as u8 };
                        0
                    } else { -1 }
                }
                2 => {
                    if id >= SYS_CALL_COUNT { return -1; }
                    unsafe { (*TRACE_BUF.0.get())[id] as isize }
                }
                _ => -1,
            }
        }
    }

    impl Memory for SyscallContext {
        fn mmap(&self, caller: Caller, addr: usize, len: usize, prot: i32, _flags: i32, _fd: i32, _offset: usize) -> isize {
            if addr == 0 || (addr & (1 << Sv39::PAGE_BITS) - 1) != 0 || len == 0 { return -1; }
            if prot < 0 || prot & !0x7 != 0 || prot & 0x7 == 0 { return -1; }

            let page_size = 1usize << Sv39::PAGE_BITS;
            let start = VAddr::<Sv39>::new(addr).floor();
            let end_addr = match addr.checked_add(len) { Some(v) => v, None => return -1 };
            let end = VAddr::<Sv39>::new(end_addr).ceil();
            let process = match unsafe { PROCESSES.get_mut() }.get_mut(caller.entity) {
                Some(p) => p,
                None => return -1,
            };
            if process.address_space.areas.iter().any(|area| area.start < end && start < area.end) {
                return -1;
            }

            let mut flags = String::new();
            flags.push('U');
            if prot & 0x1 != 0 { flags.push('R'); } else { flags.push('_'); }
            if prot & 0x2 != 0 { flags.push('W'); } else { flags.push('_'); }
            if prot & 0x4 != 0 { flags.push('X'); } else { flags.push('_'); }
            flags.push('V');
            let flags = match flags.parse::<VmFlags<Sv39>>() { Ok(v) => v, Err(_) => return -1 };

            let count = (end.val() - start.val()) as usize;
            let size = count.checked_mul(page_size);
            if size.is_none() { return -1; }
            process.address_space.map(start..end, &[], 0, flags);
            0
        }

        fn munmap(&self, caller: Caller, addr: usize, len: usize) -> isize {
            if addr == 0 || (addr & (1 << Sv39::PAGE_BITS) - 1) != 0 || len == 0 { return -1; }
            let start = VAddr::<Sv39>::new(addr).floor();
            let end_addr = match addr.checked_add(len) { Some(v) => v, None => return -1 };
            let end = VAddr::<Sv39>::new(end_addr).ceil();
            let process = match unsafe { PROCESSES.get_mut() }.get_mut(caller.entity) {
                Some(p) => p,
                None => return -1,
            };

            let mut vpn = start;
            while vpn < end {
                if !process.address_space.areas.iter().any(|area| area.start <= vpn && vpn < area.end) {
                    return -1;
                }
                vpn = vpn + 1;
            }
            process.address_space.unmap(start..end);
            0
        }
    }

    #[cfg(not(target_arch = "riscv64"))]
    pub use super::*;
}

#[cfg(not(target_arch = "riscv64"))]
mod stub {
    use tg_kernel_vm::page_table::{MmuMeta, VmFlags};
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
    pub struct Sv39;
    impl MmuMeta for Sv39 {
        const P_ADDR_BITS: usize = 56;
        const PAGE_BITS: usize = 12;
        const LEVEL_BITS: &'static [usize] = &[9, 9, 9];
        const PPN_POS: usize = 10;
        fn is_leaf(value: usize) -> bool { value & 0b1110 != 0 }
    }
    pub const fn build_flags(_s: &str) -> VmFlags<Sv39> { unsafe { VmFlags::from_raw(0) } }
    pub fn parse_flags(_s: &str) -> Result<VmFlags<Sv39>, ()> { Ok(unsafe { VmFlags::from_raw(0) }) }
    #[unsafe(no_mangle)] pub extern "C" fn main() -> i32 { 0 }
    #[unsafe(no_mangle)] pub extern "C" fn __libc_start_main() -> i32 { 0 }
    #[unsafe(no_mangle)] pub extern "C" fn rust_eh_personality() {}
}