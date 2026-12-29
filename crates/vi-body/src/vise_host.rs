//! Running without the BBC Mods loader: `vi_body.dll` renamed to `vi_body.asi` in the `plugins` folder of VISE.
//!
//! VISE calls the ViceHook export `ViceHookOnLoad` of such a plugin from a worker thread, when the game may already be
//! running. BBC Mods calls `bbc_mod_init` before the first instruction of the game. So here, unlike there, every hook is
//! written while the other threads are stopped (see `detour`), and the module is pinned because hooks cannot be undone.
//!
//! Not available this way: what `bbc_mods.dll` itself provides (Pause Menu > Mod Settings and its wardrobe component).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleA,
    GetModuleFileNameW, GetModuleHandleExW, GetProcAddress,
};

use crate::rva;
use crate::wardrobe_studio::read_safe;

/// PE time stamp of the 1.0.2.1 game program, as `getGameVersion` gives it.
const GAME_BUILD: u32 = 1_794_606_036;
const WAIT_STEP: Duration = Duration::from_millis(250);
const WAIT_STEPS: u32 = 1_200;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TLS_INDEX_AT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// The slot of the game's thread block. Hooks only call this when the game is running, so the answer is final by then.
pub(crate) fn tls_index() -> Option<u32> {
    static SLOT: OnceLock<Option<u32>> = OnceLock::new();
    let at = TLS_INDEX_AT.load(Ordering::Acquire);
    if at == 0 {
        return None;
    }
    let base = rva::BASE.load(Ordering::Acquire);
    (*SLOT.get_or_init(|| {
        let slot = redirected_slot(base);
        tracing::info!("vi_body [vise]: game thread block is TLS slot {slot:?} (None: not redirected by the runner)");
        slot
    }))
    .or_else(|| unsafe { rva::rd::<u32>(at) })
}

/// `mov rax, gs:[0x58]`
const TLS_LOAD: [u8; 9] = [0x65, 0x48, 0x8B, 0x04, 0x25, 0x58, 0, 0, 0];
const SCAN_BYTES: usize = 0x100_0000;
const SCAN_CHUNK: usize = 0x1_0000;

/// Vodka loads the game as a library but leaves its `_tls_index` at 0. It replaces each TLS load of the game with
/// `call thunk; nop dword [rax+0]`, and the thunk adds the offset of the real slot:
/// `mov rax, gs:[0x58]; lea rax, [rax + slot * 8]; ret`. Take the slot from the first such thunk.
fn redirected_slot(base: usize) -> Option<u32> {
    let mut plain = 0;
    let mut start = base + 0x1000;
    let end = start + SCAN_BYTES;
    while start < end {
        // Chunks overlap by the length of a load, so none is missed at a border.
        if let Some(code) = read_safe::<[u8; SCAN_CHUNK]>(start) {
            for (i, w) in code.windows(TLS_LOAD.len()).enumerate() {
                if w == TLS_LOAD {
                    plain += 1;
                    if plain == 8 {
                        return None;
                    }
                } else if let Some(thunk) = redirect_target(w, start + i)
                    && let Some(slot) = read_safe::<[u8; 17]>(thunk).as_ref().and_then(thunk_slot)
                {
                    return Some(slot);
                }
            }
        }
        start += SCAN_CHUNK - (TLS_LOAD.len() - 1);
    }
    None
}

fn redirect_target(load: &[u8], at: usize) -> Option<usize> {
    match *load {
        [0xE8, a, b, c, d, 0x0F, 0x1F, 0x40, 0x00] => {
            at.checked_add_signed(5 + i32::from_le_bytes([a, b, c, d]) as isize)
        }
        _ => None,
    }
}

fn thunk_slot(thunk: &[u8; 17]) -> Option<u32> {
    let offset = u32::from_le_bytes([thunk[12], thunk[13], thunk[14], thunk[15]]);
    (thunk[..9] == TLS_LOAD
        && thunk[9..12] == [0x48, 0x8D, 0x80]
        && thunk[16] == 0xC3
        && offset % 8 == 0
        && offset / 8 < 0x80)
        .then_some(offset / 8)
}

fn find_tls_index(base: usize) -> Option<usize> {
    unsafe {
        let pe = base + rva::rd::<u32>(base + 0x3C)? as usize;
        if rva::rd::<u32>(pe)? != 0x4550 {
            return None;
        }
        let size = rva::rd::<u32>(pe + 0x50)? as usize;
        let dir = rva::rd::<u32>(pe + 24 + 112 + 9 * 8)? as usize;
        if dir == 0 || dir + 24 > size {
            return None;
        }
        let at = rva::rd::<usize>(base + dir + 16)?;
        (at >= base && at + 4 <= base + size).then_some(at)
    }
}

fn game() -> Option<(usize, u32)> {
    let host = unsafe { GetModuleHandleA(b"ViceHook.dll\0".as_ptr()) };
    if host.is_null() {
        return None;
    }
    unsafe {
        let base: extern "C" fn() -> usize =
            std::mem::transmute(GetProcAddress(host, b"getGameBase\0".as_ptr())?);
        let version: extern "C" fn() -> u32 =
            std::mem::transmute(GetProcAddress(host, b"getGameVersion\0".as_ptr())?);
        match base() {
            0 => None,
            b => Some((b, version())),
        }
    }
}

fn start(base: usize, version: u32) {
    if version != GAME_BUILD {
        crate::init_logging();
        tracing::warn!("vi_body [vise]: not game build 1.0.2.1 ({version}), nothing is changed");
        return;
    }
    let Some(at) = find_tls_index(base) else {
        crate::init_logging();
        tracing::warn!("vi_body [vise]: the game's TLS directory was not found, nothing is changed");
        return;
    };
    TLS_INDEX_AT.store(at, Ordering::Release);
    ACTIVE.store(true, Ordering::Release);
    let slot = redirected_slot(base).or_else(|| unsafe { rva::rd::<u32>(at) });
    crate::bbc_mod_init(base, slot.unwrap_or(u32::MAX));
    tracing::info!("vi_body [vise]: started by VISE, without the BBC Mods loader");
}

/// Our own module, which also stays loaded from now on.
pub(crate) fn own_module() -> Option<HMODULE> {
    let mut m: HMODULE = std::ptr::null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            ViceHookOnLoad as *const () as *const u16,
            &mut m,
        );
    }
    (!m.is_null()).then_some(m)
}

/// The body mod hooks the same places of the game. It may be loaded after this one, so its file counts too.
fn body_mod_beside(me: HMODULE) -> bool {
    const NAME: &str = "vi_body.asi";
    if !unsafe { GetModuleHandleA(b"vi_body.asi\0".as_ptr()) }.is_null() {
        return true;
    }
    let mut path = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(me, path.as_mut_ptr(), path.len() as u32) } as usize;
    let path = std::path::PathBuf::from(String::from_utf16_lossy(&path[..n.min(path.len())]));
    path.parent().is_some_and(|folder| folder.join(NAME).is_file())
}

/// Called by VISE once the plugin is loaded, outside the loader lock.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C" fn ViceHookOnLoad() {
    // The BBC Mods loader has its own copy of the mod: two of them must not run.
    for other in [b"bbc_mods.dll\0".as_slice(), b"vi_body.dll\0".as_slice()] {
        if !unsafe { GetModuleHandleA(other.as_ptr()) }.is_null() {
            return;
        }
    }
    let Some(me) = own_module() else { return };
    if crate::ALONE && body_mod_beside(me) {
        crate::init_logging();
        tracing::info!("vi_body [vise]: vi_body.asi is installed and brings these pages and more, so nothing is done here");
        return;
    }
    if let Some((base, version)) = game() {
        return start(base, version);
    }
    let _ = std::thread::Builder::new().name("vi_body start".into()).spawn(|| {
        for _ in 0..WAIT_STEPS {
            std::thread::sleep(WAIT_STEP);
            if let Some((base, version)) = game() {
                return start(base, version);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thunk(offset: u32) -> [u8; 17] {
        let mut t = [0; 17];
        t[..9].copy_from_slice(&TLS_LOAD);
        t[9..12].copy_from_slice(&[0x48, 0x8D, 0x80]);
        t[12..16].copy_from_slice(&offset.to_le_bytes());
        t[16] = 0xC3;
        t
    }

    #[test]
    fn slot_comes_from_the_runner_thunk() {
        assert_eq!(thunk_slot(&thunk(20 * 8)), Some(20));
        assert_eq!(thunk_slot(&thunk(20 * 8 + 1)), None);
        assert_eq!(thunk_slot(&thunk(0x80 * 8)), None);
        let mut bad = thunk(8);
        bad[16] = 0x90;
        assert_eq!(thunk_slot(&bad), None);
    }

    #[test]
    fn scan_finds_a_redirected_load_across_a_chunk_border() {
        for at in [0x1000, 0x1000 + SCAN_CHUNK - 4, 0x1000 + SCAN_CHUNK * 2 + 77] {
            let mut image = vec![0u8; 0x1000 + SCAN_BYTES + SCAN_CHUNK];
            image[0x10..0x21].copy_from_slice(&thunk(20 * 8));
            image[at] = 0xE8;
            image[at + 1..at + 5].copy_from_slice(&(0x10 - (at as i32 + 5)).to_le_bytes());
            image[at + 5..at + 9].copy_from_slice(&[0x0F, 0x1F, 0x40, 0x00]);
            assert_eq!(redirected_slot(image.as_ptr() as usize), Some(20), "at {at:#x}");
        }
    }

    #[test]
    fn untouched_loads_mean_no_redirect() {
        let mut image = vec![0u8; 0x1000 + SCAN_BYTES + SCAN_CHUNK];
        for i in 0..8 {
            image[0x2000 + i * 32..0x2009 + i * 32].copy_from_slice(&TLS_LOAD);
        }
        assert_eq!(redirected_slot(image.as_ptr() as usize), None);
    }
}
