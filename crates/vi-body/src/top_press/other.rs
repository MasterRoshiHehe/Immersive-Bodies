//! What ogc-cloth tells about the clothes it moves: how a mesh was made, and in which size it is shown. It may be loaded
//! later than this, be an older one, or not be there at all.

/// Words before the points in what [`original`] gives: the box they lie in, from +0x60 of the header on.
pub const BOX: usize = 4;

type Original = unsafe extern "C" fn(u64, *mut u64, u32) -> u32;
type Size = unsafe extern "C" fn(u64) -> f32;

#[cfg(not(test))]
fn export(name: &std::ffi::CStr) -> Option<unsafe extern "system" fn() -> isize> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    unsafe {
        let host = GetModuleHandleA(c"ogc-cloth.asi".as_ptr().cast());
        if host.is_null() { None } else { GetProcAddress(host, name.as_ptr().cast()) }
    }
}

#[cfg(not(test))]
fn asks() -> (Option<Original>, Option<Size>) {
    static ASKS: std::sync::OnceLock<(Option<Original>, Option<Size>)> = std::sync::OnceLock::new();
    let find = || unsafe {
        (
            export(c"ogc_cloth_original").map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Original>(f)),
            export(c"ogc_cloth_size").map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Size>(f)),
        )
    };
    // It has both or, in an older one, none or the first: what was found once stays.
    ASKS.get().copied().unwrap_or_else(|| match find() {
        (None, None) => (None, None),
        found => *ASKS.get_or_init(|| found),
    })
}

#[cfg(test)]
use tests::asks;

/// The box and the points of a mesh as the game had them, when ogc-cloth holds others there. `points`: address of the
/// header of its points.
pub fn original(points: usize, count: usize) -> Option<Vec<u64>> {
    let ask = asks().0?;
    let mut out = vec![0u64; BOX + count];
    (unsafe { ask(points as u64, out.as_mut_ptr(), out.len() as u32) } as usize == out.len()).then_some(out)
}

/// The room a tight top leaves her skin as ogc-cloth draws it now: the number of the outfit, and then for each point x, y, z
/// as made and the room over it (metres), as bits. `false`: there is nothing to go by, or ogc-cloth is older.
#[cfg(not(test))]
pub fn wall(out: &mut Vec<u32>) -> bool {
    type Wall = unsafe extern "C" fn(*mut u32, u32) -> u32;
    static ASK: std::sync::OnceLock<Wall> = std::sync::OnceLock::new();
    let ask = ASK.get().copied().or_else(|| {
        let f = export(c"ogc_cloth_wall")?;
        Some(*ASK.get_or_init(|| unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Wall>(f) }))
    });
    let Some(ask) = ask else { return false };
    out.resize(1 + 4 * WALL_POINTS, 0);
    let n = unsafe { ask(out.as_mut_ptr(), out.len() as u32) } as usize;
    out.truncate(n);
    n > 4
}

#[cfg(test)]
pub fn wall(_: &mut Vec<u32>) -> bool {
    false
}

#[cfg(not(test))]
const WALL_POINTS: usize = 40_000;

/// Is there an ogc-cloth that says which meshes it holds?
pub fn is_there() -> bool {
    asks().0.is_some()
}

/// Does it know that her skin may lie deeper in the mesh than she is said to be (`skin::TopPress`)? An older one would take
/// that for her shape.
#[cfg(not(test))]
pub fn knows_tucked() -> bool {
    is_there() && export(c"ogc_cloth_knows_tucked").is_some()
}

#[cfg(test)]
pub fn knows_tucked() -> bool {
    true
}

/// The size in which this drawable is shown, 1 as made. `None`: nothing can show it in another one.
#[cfg(not(test))]
pub fn size(drawable: usize) -> Option<f32> {
    let size = unsafe { asks().1?(drawable as u64) };
    Some(if size.is_finite() { size.clamp(0.5, 1.3) } else { 1.0 })
}

#[cfg(test)]
pub use tests::size;

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// Sizes by drawable, and points as made by address.
    pub static SHOWN: Mutex<BTreeMap<usize, f32>> = Mutex::new(BTreeMap::new());
    pub static MADE: Mutex<BTreeMap<u64, Vec<u64>>> = Mutex::new(BTreeMap::new());

    unsafe extern "C" fn original(points: u64, out: *mut u64, words: u32) -> u32 {
        let made = MADE.lock().unwrap();
        let Some(was) = made.get(&points).filter(|w| w.len() <= words as usize) else { return 0 };
        unsafe { std::ptr::copy_nonoverlapping(was.as_ptr(), out, was.len()) };
        was.len() as u32
    }

    pub fn size(drawable: usize) -> Option<f32> {
        SHOWN.lock().unwrap().get(&drawable).copied()
    }

    pub fn asks() -> (Option<Original>, Option<Size>) {
        (Some(original), None)
    }
}
