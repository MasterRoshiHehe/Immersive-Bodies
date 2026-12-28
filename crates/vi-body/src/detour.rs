//! Self-contained x86-64 inline detour pool with safe cross-DLL `0xE9` / `FF 25` chaining.
//!
//! When `vi_body.dll` loads from `<larp_root>\mods\vi_body.dll` after `bin\bbc_mods.dll`
//! (e.g., VISF or BBC Mods), functions already hooked by VISF (`crSkeleton::PoseAndUpdateFused`,
//! `crSkeleton::Update`, `camManager::PropagateFrame`, `scrThread::UpdateAll`, `CTheText`)
//! start with `0xE9 <rel32>` or `FF 25 00 00 00 00 <abs64>`.
//! `detour_or_chain` cleanly chains our hook in front of the existing detour and returns the
//! previous hook target in `original`, so calling `original(...)` runs VISF first and lets
//! `vi_body` compose multiplicatively right after VISF finishes!

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, FlushInstructionCache, GetThreadContext,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

const JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
const JUMP_LEN: usize = JUMP.len() + 8;
const MAX_DISPLACED: usize = 20;
const SLOT: usize = (JUMP_LEN + MAX_DISPLACED + JUMP_LEN).next_multiple_of(16);
const PAGE: usize = 0x1000;
const REACH: usize = 0x6000_0000;

static PAGES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

fn alloc_near(target: usize) -> Result<usize, String> {
    const GRANULE: usize = 0x1_0000;
    let above = target.next_multiple_of(GRANULE);
    for k in 0..(1usize << 14) {
        for hint in [
            target.checked_sub(GRANULE + k * GRANULE),
            Some(above + k * GRANULE),
        ] {
            let Some(hint) = hint else { continue };
            let p = unsafe {
                VirtualAlloc(
                    hint as *const c_void,
                    PAGE,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            };
            if !p.is_null() {
                return Ok(p as usize);
            }
        }
    }
    Err(format!("no free executable page near {target:#x}"))
}

fn alloc_slot(target: usize) -> Result<(usize, usize), String> {
    let mut pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let serves = |&(page, used): &(usize, usize)| page.abs_diff(target) <= REACH && used + SLOT <= PAGE;
    let index = match pages.iter().position(serves) {
        Some(i) => i,
        None => {
            let page = alloc_near(target)?;
            pages.push((page, 0));
            pages.len() - 1
        }
    };
    let (page, used) = pages[index];
    pages[index].1 = used + SLOT;
    Ok((page, page + used))
}

/// The other threads of the process, stopped. They go on when this is dropped.
struct Stopped {
    threads: Vec<HANDLE>,
    /// How many of them, from the start, are stopped.
    count: usize,
}

impl Drop for Stopped {
    fn drop(&mut self) {
        for &t in self.threads.iter().take(self.count) {
            unsafe { ResumeThread(t) };
        }
        for &t in &self.threads {
            unsafe { CloseHandle(t) };
        }
    }
}

#[repr(C, align(16))]
struct Registers(CONTEXT);

/// Stops the other threads while none of them is inside `target + 1 .. target + len`.
/// `None` when one of them stayed there. Nothing may allocate or log while the result lives:
/// a stopped thread may hold the lock for it.
fn stop_others(target: usize, len: usize) -> Option<Stopped> {
    const TRIES: u32 = 50;
    let (pid, me) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    for _ in 0..TRIES {
        let mut threads: Vec<HANDLE> = Vec::with_capacity(256);
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut e: THREADENTRY32 = std::mem::zeroed();
            e.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snap, &mut e) != 0;
            while more {
                if e.th32OwnerProcessID == pid && e.th32ThreadID != me {
                    let rights = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION;
                    let t = OpenThread(rights, 0, e.th32ThreadID);
                    if !t.is_null() {
                        threads.push(t);
                    }
                }
                more = Thread32Next(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        let mut stopped = Stopped { threads, count: 0 };
        let mut clear = true;
        for i in 0..stopped.threads.len() {
            let t = stopped.threads[i];
            stopped.count = i + 1;
            unsafe {
                if SuspendThread(t) == u32::MAX {
                    // It ended meanwhile. Resuming it does nothing.
                    continue;
                }
                let mut regs: Registers = std::mem::zeroed();
                regs.0.ContextFlags = CONTEXT_CONTROL_AMD64;
                // Also makes sure that the thread has really stopped.
                if GetThreadContext(t, &mut regs.0) != 0 {
                    clear &= !(target + 1..target + len).contains(&(regs.0.Rip as usize));
                }
            }
        }
        if clear {
            return Some(stopped);
        }
        drop(stopped);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    None
}

/// Runs `write`, which changes code at `target .. target + len`. When VISE started the mod the game may be running
/// that code, so its threads are stopped first. BBC Mods starts it before the game's first instruction.
fn patch_code<R>(target: usize, len: usize, write: impl FnOnce() -> R) -> Result<R, String> {
    if !crate::vise_host::is_active() {
        return Ok(write());
    }
    let stopped = stop_others(target, len).ok_or_else(|| format!("{target:#x} is in use by another thread"))?;
    let done = write();
    drop(stopped);
    Ok(done)
}

/// Places a 5-byte `jmp rel32` detour at `target`, OR safely chains onto an existing `E9 rel32`
/// or `FF 25 00 00 00 00 abs64` detour already installed by `bbc_mods.dll` / VISF.
///
/// # Safety
/// Must be called on the main thread during `bbc_mod_init` before the Xbox title executes its entry point,
/// or with `vise_host` active, which stops the game's threads for each write.
pub unsafe fn detour_or_chain(
    target: usize,
    displaced: &[u8],
    rip_relative: &[usize],
    hook: usize,
    original: &AtomicUsize,
) -> Result<&'static str, String> {
    let len = displaced.len();
    if !(5..=MAX_DISPLACED).contains(&len) {
        return Err(format!("invalid detour length {len}"));
    }
    if let Some(&at) = rip_relative.iter().find(|&&at| at + 4 > len) {
        return Err(format!("rip_relative offset {at} out of bounds"));
    }

    let cur = unsafe { std::slice::from_raw_parts(target as *const u8, len) };

    // Case 1: Already hooked with a 5-byte `E9 rel32` (standard `larp_loader` / VISF / BBC Mods).
    if cur[0] == 0xE9 {
        let old_rel = i32::from_le_bytes([cur[1], cur[2], cur[3], cur[4]]);
        let prev_dest = (target + 5).wrapping_add_signed(old_rel as isize);
        let (page, relay) = alloc_slot(target)?;
        let mut stub = [0u8; JUMP_LEN];
        stub[0..6].copy_from_slice(&JUMP);
        stub[6..14].copy_from_slice(&(hook as u64).to_le_bytes());
        let new_rel = i32::try_from(relay as i64 - (target + 5) as i64)
            .map_err(|_| format!("relay {relay:#x} out of rel32 reach"))?;
        unsafe {
            let mut old = 0u32;
            if VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err(format!("VirtualProtect(relay {page:#x}) failed"));
            }
            std::ptr::copy_nonoverlapping(stub.as_ptr(), relay as *mut u8, stub.len());
            VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old);
            FlushInstructionCache(GetCurrentProcess(), relay as *const _, stub.len());

            original.store(prev_dest, Ordering::Release);

            if VirtualProtect(target as *const _, 5, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err(format!("VirtualProtect(chain E9 {target:#x}) failed"));
            }
            let written = patch_code(target, 5, || {
                std::ptr::copy_nonoverlapping(new_rel.to_le_bytes().as_ptr(), (target + 1) as *mut u8, 4);
            });
            VirtualProtect(target as *const _, 5, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), target as *const _, 5);
            written?;
        }
        return Ok("chained-e9");
    }

    // Case 2: Already hooked with a 14-byte `FF 25 00 00 00 00 <abs64>`.
    if len >= 14 && cur[0..6] == JUMP {
        let prev_dest = u64::from_le_bytes(cur[6..14].try_into().unwrap()) as usize;
        original.store(prev_dest, Ordering::Release);
        unsafe {
            let mut old = 0u32;
            if VirtualProtect((target + 6) as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err(format!("VirtualProtect(chain FF25 {target:#x}) failed"));
            }
            let written = patch_code(target, 14, || {
                std::ptr::copy_nonoverlapping((hook as u64).to_le_bytes().as_ptr(), (target + 6) as *mut u8, 8);
            });
            VirtualProtect((target + 6) as *const _, 8, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), target as *const _, 14);
            written?;
        }
        return Ok("chained-ff25");
    }

    // Case 3: Pristine the Xbox title prologue -> verify exact entry bytes before placing fresh detour.
    if cur != displaced {
        return Err(format!(
            "entry bytes differ at {target:#x} (got {:02x?})",
            &cur[..cur.len().min(8)]
        ));
    }

    let (page, relay) = alloc_slot(target)?;
    let copy = relay + JUMP_LEN;

    let mut code = Vec::with_capacity(SLOT);
    code.extend_from_slice(&JUMP);
    code.extend_from_slice(&(hook as u64).to_le_bytes());
    code.extend_from_slice(displaced);
    for &at in rip_relative {
        let field = JUMP_LEN + at;
        let old = i32::from_le_bytes(code[field..field + 4].try_into().unwrap());
        let aimed = (target + at + 4).wrapping_add_signed(old as isize);
        let new = i32::try_from(aimed as i64 - (copy + at + 4) as i64)
            .map_err(|_| format!("RIP target {aimed:#x} out of rel32 reach"))?;
        code[field..field + 4].copy_from_slice(&new.to_le_bytes());
    }
    code.extend_from_slice(&JUMP);
    code.extend_from_slice(&((target + len) as u64).to_le_bytes());
    let jump = i32::try_from(relay as i64 - (target + 5) as i64)
        .map_err(|_| format!("relay {relay:#x} out of rel32 reach"))?;

    unsafe {
        let mut old = 0u32;
        if VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(relay {page:#x}) failed"));
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), relay as *mut u8, code.len());
        VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), relay as *const _, code.len());
        original.store(copy, Ordering::Release);

        if VirtualProtect(target as *const _, len, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(target {target:#x}) failed"));
        }
        let written = patch_code(target, len, || {
            let entry = std::slice::from_raw_parts_mut(target as *mut u8, len);
            entry[0] = 0xE9;
            entry[1..5].copy_from_slice(&jump.to_le_bytes());
            entry[5..].fill(0xCC);
        });
        VirtualProtect(target as *const _, len, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), target as *const _, len);
        written?;
    }
    Ok("fresh")
}

/// Sends the `call rel32` at `at` to `hook` instead of `expected`; `original` gets `expected`.
/// Fails when the call no longer goes there (another build of the game, or another mod's patch).
///
/// # Safety
/// As for [`detour_or_chain`]; `hook` must take the arguments of `expected`.
pub unsafe fn redirect_call(
    at: usize,
    expected: usize,
    hook: usize,
    original: &AtomicUsize,
) -> Result<(), String> {
    let cur = unsafe { std::slice::from_raw_parts(at as *const u8, 5) };
    let aim = i32::from_le_bytes([cur[1], cur[2], cur[3], cur[4]]);
    if cur[0] != 0xE8 || (at + 5).wrapping_add_signed(aim as isize) != expected {
        return Err(format!("no call to {expected:#x} at {at:#x} (got {cur:02x?})"));
    }
    let (page, relay) = alloc_slot(at)?;
    let new = i32::try_from(relay as i64 - (at + 5) as i64)
        .map_err(|_| format!("relay {relay:#x} out of rel32 reach"))?;
    let mut stub = [0u8; JUMP_LEN];
    stub[0..6].copy_from_slice(&JUMP);
    stub[6..14].copy_from_slice(&(hook as u64).to_le_bytes());
    unsafe {
        let mut old = 0u32;
        if VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(relay {page:#x}) failed"));
        }
        std::ptr::copy_nonoverlapping(stub.as_ptr(), relay as *mut u8, stub.len());
        VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), relay as *const _, stub.len());

        original.store(expected, Ordering::Release);

        if VirtualProtect(at as *const _, 5, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect(call {at:#x}) failed"));
        }
        let written = patch_code(at, 5, || {
            std::ptr::copy_nonoverlapping(new.to_le_bytes().as_ptr(), (at + 1) as *mut u8, 4);
        });
        VirtualProtect(at as *const _, 5, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 5);
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn other_threads_stand_still_and_go_on() {
        static STOP: AtomicBool = AtomicBool::new(false);
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let busy = std::thread::spawn(|| {
            while !STOP.load(Ordering::Relaxed) {
                COUNT.fetch_add(1, Ordering::Relaxed);
            }
        });
        while COUNT.load(Ordering::Relaxed) == 0 {
            std::hint::spin_loop();
        }
        let stopped = stop_others(0x1000, 5);
        let ok = stopped.is_some();
        let a = COUNT.load(Ordering::Relaxed);
        for _ in 0..2_000_000 {
            std::hint::spin_loop();
        }
        let b = COUNT.load(Ordering::Relaxed);
        drop(stopped);
        while ok && COUNT.load(Ordering::Relaxed) == b {
            std::hint::spin_loop();
        }
        STOP.store(true, Ordering::Relaxed);
        busy.join().unwrap();
        assert!(ok);
        assert_eq!(a, b);
    }

    #[test]
    fn a_call_is_redirected_once_and_only_when_it_goes_where_expected() {
        extern "win64" fn ours() -> u32 {
            2
        }
        // caller: sub rsp,28h; call +7; add rsp,28h; ret. callee at 0x10: mov eax,1; ret.
        let mut code = [0xCCu8; 0x16];
        code[..14].copy_from_slice(&[0x48, 0x83, 0xEC, 0x28, 0xE8, 7, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
        code[0x10..].copy_from_slice(&[0xB8, 1, 0, 0, 0, 0xC3]);
        let page = alloc_near(alloc_near as *const () as usize).unwrap();
        let original = AtomicUsize::new(0);
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
            let mut old = 0u32;
            assert!(VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old) != 0);
            let run: extern "win64" fn() -> u32 = std::mem::transmute(page);
            assert_eq!(run(), 1);
            let hook = ours as *const () as usize;
            assert!(redirect_call(page + 4, page + 0x11, hook, &original).is_err());
            assert_eq!(run(), 1);
            redirect_call(page + 4, page + 0x10, hook, &original).unwrap();
            assert_eq!(run(), 2);
            assert_eq!(original.load(Ordering::Acquire), page + 0x10);
            assert!(redirect_call(page + 4, page + 0x10, hook, &original).is_err());
        }
    }
}
