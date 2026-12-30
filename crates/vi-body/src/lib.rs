//! `vi_body.dll` — Native CBBE / BodySlide Runtime Plugin for an Xbox title (LARP + VISF + BBC Mods).
//!
//! Loaded automatically by `xinput1_4.dll` from `<larp_root>\mods\vi_body.dll` right before the game's
//! entry point executes. Safely chains onto VISF & BBC Mods hooks with zero conflicts.
//!
//! Native in-game UI (Keyboard, Mouse, Xbox & DualSense — zero toast hacks):
//! 1. **Safehouse Wardrobe → `Body Studio` tab** (`wardrobe_studio.rs`): live body sliders & preset
//!    browser directly alongside the game's real rendered 3D player model and native Wardrobe camera.
//! 2. **Pause Menu → `Mod Settings` → `Body Studio`** (`mod_settings.rs`): 4 tabs of native Rockstar
//!    sliders & toggles for all 4 characters (`Mandy`, `Vicky`, `Lucia`, `Jason`) from anywhere.

#![cfg_attr(feature = "standalone", allow(dead_code, unused_imports))]

#[cfg_attr(feature = "standalone", path = "alone/accessory_guard.rs")]
mod accessory_guard;
#[cfg(not(feature = "standalone"))]
mod arm_bend;
mod arm_cross;
#[cfg(not(feature = "standalone"))]
mod arm_room;
#[cfg(not(feature = "standalone"))]
mod arm_side;
mod live_preview;
mod body_details;
mod bones;
mod char_catalog;
mod char_mix;
mod char_people;
mod chest_fit;
#[cfg_attr(feature = "standalone", path = "alone/cloth_marks.rs")]
mod cloth_marks;
mod detour;
mod face_bones;
mod face_lips;
mod face_mesh;
mod female_skin_table;
mod hair_growth;
mod hair_makeup;
#[cfg(not(feature = "standalone"))]
mod hand_contact;
#[cfg(not(feature = "standalone"))]
mod breast_inner;
#[cfg(not(feature = "standalone"))]
mod breast_meet;
#[cfg(not(feature = "standalone"))]
mod soft_points;
#[cfg_attr(feature = "standalone", path = "alone/physics_presets.rs")]
mod physics_presets;
#[cfg_attr(feature = "standalone", path = "alone/jiggle.rs")]
mod jiggle;
#[cfg_attr(feature = "standalone", path = "alone/layers.rs")]
mod layers;
#[cfg_attr(feature = "standalone", path = "alone/mod_settings.rs")]
mod mod_settings;
mod morphs;
mod obody_naked;
mod obody_target;
#[cfg_attr(feature = "standalone", path = "alone/obody_ui.rs")]
mod obody_ui;
mod gym;
mod outfitters;
#[cfg(not(feature = "standalone"))]
mod pose_dump;
mod runner_callback;
#[cfg_attr(feature = "standalone", path = "alone/saved_look.rs")]
mod saved_look;
#[cfg_attr(feature = "standalone", path = "alone/skin_room.rs")]
mod skin_room;
#[cfg_attr(feature = "standalone", path = "alone/open_chest.rs")]
mod open_chest;
mod rva;
mod sdk;
mod state;
#[cfg_attr(feature = "standalone", path = "alone/underwear.rs")]
mod underwear;
#[cfg(not(feature = "standalone"))]
mod underwear_keep;
mod vise_host;
mod wardrobe_cam;
mod wardrobe_naked;
mod wardrobe_studio;
#[cfg_attr(feature = "standalone", path = "alone/workout.rs")]
mod workout;
#[cfg(not(feature = "standalone"))]
mod game_script;
#[cfg_attr(feature = "standalone", path = "alone/breast_support.rs")]
mod breast_support;
#[cfg_attr(feature = "standalone", path = "alone/bridge.rs")]
mod bridge;
mod cost;
#[cfg_attr(feature = "standalone", path = "alone/sag_shape.rs")]
mod sag_shape;
#[cfg_attr(feature = "standalone", path = "alone/garment_fixes.rs")]
mod garment_fixes;
#[cfg(not(feature = "standalone"))]
mod sun_exposure;
#[cfg_attr(feature = "standalone", path = "alone/tan.rs")]
mod tan;
mod tan_data;
#[cfg(not(feature = "standalone"))]
mod tan_select;
#[cfg_attr(feature = "standalone", path = "alone/top_press.rs")]
mod top_press;
#[cfg_attr(feature = "standalone", path = "alone/stay_bare.rs")]
mod stay_bare;
#[cfg_attr(feature = "standalone", path = "alone/tattoo_topless.rs")]
mod tattoo_topless;

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::time::Instant;

use body_core::{BodyDetails, BodyPreset, CharacterSlot, LipSculpt};

/// RaceMenu on its own (`--features standalone`): face, looks and body shape of the character you play, in a folder of
/// its own. What belongs to clothes, body physics, other people and nudity is replaced by the empty modules in `alone`.
pub(crate) const ALONE: bool = cfg!(feature = "standalone");

struct ShowerOutfitGuard {
    slot: Option<CharacterSlot>,
    last_clothed: Vec<wardrobe_naked::WornPiece>,
    pre_shower: Vec<wardrobe_naked::WornPiece>,
    restore_until_ms: u64,
}

static SHOWER_OUTFIT_GUARD: Mutex<ShowerOutfitGuard> = Mutex::new(ShowerOutfitGuard {
    slot: None,
    last_clothed: Vec::new(),
    pre_shower: Vec::new(),
    restore_until_ms: 0,
});

fn reset_shower_outfit_guard(clear_last_clothed: bool) {
    if let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() {
        g.pre_shower.clear();
        g.restore_until_ms = 0;
        if clear_last_clothed {
            g.slot = None;
            g.last_clothed.clear();
        }
    }
}

fn has_active_shower_outfit_restore(slot: CharacterSlot, now_ms: u64) -> bool {
    let Ok(mut g) = SHOWER_OUTFIT_GUARD.try_lock() else {
        return false;
    };
    if g.slot != Some(slot) || g.pre_shower.is_empty() {
        return false;
    }
    if g.restore_until_ms != 0 && now_ms >= g.restore_until_ms {
        g.pre_shower.clear();
        g.restore_until_ms = 0;
        return false;
    }
    g.restore_until_ms != 0 && now_ms < g.restore_until_ms
}

fn record_clothed_outfit_for_shower(slot: CharacterSlot, cur_worn: &[wardrobe_naked::WornPiece]) {
    if ALONE {
        return; // What is worn after a shower is the game's own business then.
    }
    let clothes: Vec<wardrobe_naked::WornPiece> = cur_worn
        .iter()
        .copied()
        .filter(|p| p.item != 0 && wardrobe_naked::FULL_NAKED_STRIP.contains(&p.slot))
        .collect();
    if clothes.is_empty() {
        return;
    }
    if let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() {
        g.slot = Some(slot);
        g.last_clothed = clothes;
    }
}

/// Whether the chosen face may be put on now. A lead without clothes may be in the shower, where the game works on
/// the look in steps: there only a face that is gone, once the game is done, and not over and over.
fn may_put_face_on(bare: bool, lost: bool, tries: u8, since_native_ms: u64) -> bool {
    !bare || (lost && tries < 5 && since_native_ms >= 1_000)
}

fn begin_shower_outfit_guard(slot: CharacterSlot) {
    if let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() {
        if g.slot == Some(slot) && !g.last_clothed.is_empty() {
            // Always snapshot the latest pre-shower clothed outfit (never reuse a stale
            // snapshot from an earlier shower if the player changed outfits in between).
            g.pre_shower = g.last_clothed.clone();
            g.restore_until_ms = 0;
            let list: Vec<String> = g
                .pre_shower
                .iter()
                .map(|p| format!("{:#010x}:{:#010x}", p.slot, p.item))
                .collect();
            tracing::info!(
                "vi_body [shower]: snapshotted {} pre-shower outfit piece(s) for {}: [{}]",
                g.pre_shower.len(),
                slot.display_name(),
                list.join(", ")
            );
        }
    }
}

/// A mod that puts its own remembered look on after a load (Load Where Saved) does so within this time.
const AFTER_LOAD_MS: u64 = 30_000;

/// Whether the clothes of the save went because another mod put a look without any on, remembered while a preview had
/// them off. The save itself has the outfit, and nobody is in a shower that soon.
fn is_undressed_by_load(bare: bool, in_shower: bool, since_load: Option<u64>, was_dressed: bool) -> bool {
    bare && !in_shower && was_dressed && since_load.is_some_and(|ms| ms < AFTER_LOAD_MS)
}

fn was_dressed(slot: CharacterSlot) -> bool {
    SHOWER_OUTFIT_GUARD.lock().is_ok_and(|g| g.slot == Some(slot) && !g.last_clothed.is_empty())
}

fn arm_post_shower_outfit_restore(slot: CharacterSlot, now_ms: u64) {
    if let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() {
        if g.slot == Some(slot) && !g.pre_shower.is_empty() {
            g.restore_until_ms = now_ms.saturating_add(25_000);
        }
    }
}

/// Computes atomic `Step`s to restore the player's exact pre-shower outfit if the game's shower
/// script fell back to the protagonist's default outfit (e.g., because the pre-shower outfit was
/// a `DYNAMIC_OUTFIT_XX` or cross-character pin). Never touches hair, makeup, face, or skin tone.
fn build_shower_outfit_restore_steps_inner(
    pre_shower: &[wardrobe_naked::WornPiece],
    cur_worn: &[wardrobe_naked::WornPiece],
    item_exists_fn: impl Fn(u32) -> bool,
) -> Vec<wardrobe_naked::Step> {
    if pre_shower.is_empty() || cur_worn.is_empty() {
        return Vec::new();
    }
    let matches_want = |p: &wardrobe_naked::WornPiece, want: &wardrobe_naked::WornPiece| {
        p.slot == want.slot
            && p.item == want.item
            && (want.variant == 0
                || p.variant == want.variant
                || (p.variant == 0 && want.variant == wardrobe_naked::BASE_VARIANT))
    };
    let all_present = pre_shower
        .iter()
        .all(|want| cur_worn.iter().any(|p| matches_want(p, want)));
    let extra_garments = cur_worn.iter().any(|p| {
        p.item != 0
            && wardrobe_naked::FULL_NAKED_STRIP.contains(&p.slot)
            && !pre_shower.iter().any(|w| matches_want(p, w))
    });
    if all_present && !extra_garments {
        return Vec::new();
    }
    let mut steps = Vec::new();
    for p in cur_worn {
        if p.item != 0
            && wardrobe_naked::FULL_NAKED_STRIP.contains(&p.slot)
            && !pre_shower.iter().any(|w| matches_want(p, w))
        {
            if !steps
                .iter()
                .any(|s: &wardrobe_naked::Step| s.item == p.item && !s.add)
            {
                steps.push(wardrobe_naked::Step {
                    item: p.item,
                    variant: if p.variant != 0 {
                        p.variant
                    } else {
                        wardrobe_naked::BASE_VARIANT
                    },
                    add: false,
                });
            }
        }
    }
    for want in pre_shower {
        if want.item == 0 || !item_exists_fn(want.item) {
            continue;
        }
        let already = cur_worn.iter().any(|p| matches_want(p, want));
        if !already
            && !steps
                .iter()
                .any(|s: &wardrobe_naked::Step| s.item == want.item && s.add)
        {
            steps.push(wardrobe_naked::Step {
                item: want.item,
                variant: if want.variant != 0 {
                    want.variant
                } else {
                    wardrobe_naked::BASE_VARIANT
                },
                add: true,
            });
        }
    }
    steps
}

fn take_post_shower_outfit_restore_steps(
    slot: CharacterSlot,
    cur_worn: &[wardrobe_naked::WornPiece],
    now_ms: u64,
) -> Vec<wardrobe_naked::Step> {
    let pre = {
        let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() else {
            return Vec::new();
        };
        if g.slot != Some(slot) || g.pre_shower.is_empty() {
            return Vec::new();
        }
        if now_ms >= g.restore_until_ms {
            g.pre_shower.clear();
            g.restore_until_ms = 0;
            return Vec::new();
        }
        g.pre_shower.clone()
    };
    // Immersive Showers' "Put On Towel": she left the shower in a towel, her clothes do not go back on over it.
    if wardrobe_naked::wears_towel(cur_worn) {
        tracing::info!("vi_body [shower]: {} left in a towel, it stays", slot.display_name());
        reset_shower_outfit_guard(false);
        return Vec::new();
    }
    // The game's own default clothes are no saved outfit. One of those was chosen, and stays.
    let is_as_before = build_shower_outfit_restore_steps_inner(&pre, cur_worn, |_| true).is_empty();
    if !is_as_before && wardrobe_studio::wears_saved_outfit(slot, cur_worn) {
        tracing::info!("vi_body [shower]: {} put another saved outfit on, it stays", slot.display_name());
        reset_shower_outfit_guard(false);
        return Vec::new();
    }
    let steps = build_shower_outfit_restore_steps_inner(
        &pre,
        cur_worn,
        wardrobe_naked::item_def_exists,
    );
    if !steps.is_empty() {
        // Extend window cleanly if the game fires a delayed post-shower default-outfit snap.
        if let Ok(mut g) = SHOWER_OUTFIT_GUARD.lock() {
            if g.slot == Some(slot) && !g.pre_shower.is_empty() {
                g.restore_until_ms = g.restore_until_ms.max(now_ms.saturating_add(12_000));
            }
        }
        let desc: Vec<String> = steps
            .iter()
            .map(|s| {
                format!(
                    "{}{:#010x}:{:#010x}",
                    if s.add { "+" } else { "-" },
                    s.item,
                    s.variant
                )
            })
            .collect();
        tracing::info!(
            "vi_body [shower]: restoring pre-shower outfit ({} step(s)) for {}: [{}]",
            steps.len(),
            slot.display_name(),
            desc.join(", ")
        );
    }
    steps
}

/// Immersive Showers' "Put On Towel" with its animation: from leaving the shower until the towel goes on, it says on
/// every tick that bare is what she should be (`vi_body_chosen_bare`). Her clothes of before the shower stay off then.
fn drop_restore_when_bare_is_meant(slot: CharacterSlot, bare_is_meant: bool, now_ms: u64) {
    if bare_is_meant && has_active_shower_outfit_restore(slot, now_ms) {
        tracing::info!("vi_body [shower]: {} is meant to be bare for now, nothing goes back on", slot.display_name());
        reset_shower_outfit_guard(false);
    }
}

fn steps_signature(steps: &[wardrobe_naked::Step]) -> u64 {
    let mut sig: u64 = 0xCBF2_9CE4_8422_2325;
    for s in steps {
        sig ^= ((s.item as u64) << 32) | ((s.variant as u64) << 1) | (s.add as u64);
        sig = sig.wrapping_mul(0x0000_0100_0000_01B3);
    }
    sig
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AppliedPedState {
    applied_gen: u64,
    morphed: bool,
    tier: u32,
    details_bits: u64,
    facepaint_bits: u32,
    appearance_bits: u32,
    first_seen_ms: u64,
    last_skintone_sync_ms: u64,
    last_bodyhair_sync_ms: u64,
    last_groom_sync_ms: u64,
    last_mix_sync_ms: u64,
    last_composer_submit_ms: u64,
    hair_pending_stream: bool,
    hair_last_check_ms: u64,
    hair_outfit_sig: u64,
    hair_retry_count: u8,
    persist_mods_outfit_sig: u64,
    persist_mods_drift_sig: u64,
    persist_mods_retry_count: u8,
    persist_mods_initial_synced: bool,
    in_native_shower: bool,
    reload_settled_logged: bool,
    /// How often the chosen face was put back since it was last in place.
    face_tries: u8,
    /// The game put its own stored look on. The hair, brows and make-up come back after the face.
    look_was_reset: bool,
    /// Dynamic tan shown on this ped (`tan::dyn_bits`), u64::MAX before first sight.
    dyn_tan_bits: u64,
}

impl AppliedPedState {
    /// Track writes to the expression and rig channels independently of face and bone edits.
    /// Keep a partial write pending until both components are ready or the game restores them.
    fn sync_shape(
        &mut self,
        generation: u64,
        shape: Option<&BodyPreset>,
        apply: impl FnOnce(&BodyPreset) -> (bool, bool),
        restore: impl FnOnce() -> bool,
    ) {
        if let Some(preset) = shape {
            if self.morphed && self.applied_gen == generation {
                return;
            }
            let (expr, rig) = apply(preset);
            self.morphed |= expr || rig;
            self.applied_gen = if expr && rig { generation } else { u64::MAX };
        } else if self.morphed && restore() {
            self.morphed = false;
            self.applied_gen = generation;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PedComposerDelta {
    tier_changed: bool,
    skin_changed: bool,
    hair_changed: bool,
    app_changed: bool,
}

/// Evaluates whether a story ped's tracked `tier` / `BodyDetails` require a clothing-composer
/// refresh, separating render-hook properties (`tier`, `skin_overlay_sig`, `appearance_sig`,
/// `eyebrow_color`) from piece-level 3D body-hair changes (`pubic_hair_*`, `armpit_hair_*`,
/// `chest/arm/leg/full_body_hair_removed`).
///
/// On first sight (`next.tier == u32::MAX` or `next.details_bits == u64::MAX`), the ped's own
/// native spawn compose already ran with our render-hook globals (populated in `bbc_mod_init`
/// before any ped spawns). Seeding render-hook signatures immediately prevents firing a redundant
/// `DYNAMIC_OUTFIT_XX` clothing request on freshly spawned freeroam, companion, or Safehouse
/// Wardrobe preview peds, while keeping any non-default piece-level body-hair change pending
/// until `allow_composer` permits applying it.
fn evaluate_ped_composer_delta(
    next: &mut AppliedPedState,
    want_tier: u32,
    want_details: BodyDetails,
    in_wardrobe: bool,
) -> PedComposerDelta {
    let tier_changed = if next.tier == u32::MAX {
        next.tier = want_tier;
        false
    } else {
        next.tier != want_tier
    };

    let (skin_changed, hair_changed, app_changed) = if next.details_bits == u64::MAX {
        if in_wardrobe {
            // Inside Safehouse Wardrobe, never auto-trigger `put_pieces_atomic` on a freshly
            // spawned preview ped (not even when tabbing through Body Studio without editing).
            next.details_bits = want_details.pack_u64();
            next.facepaint_bits = want_details.pack_facepaint_u32();
            next.appearance_bits = want_details.pack_appearance_u32();
            (false, false, false)
        } else {
            let mut seeded = want_details;
            seeded.pubic_hair_style = body_core::PubicHairStyle::Default;
            seeded.pubic_hair_color = body_core::HairColorChoice::MatchHead;
            seeded.armpit_hair_style = body_core::ArmpitHairStyle::Default;
            seeded.armpit_hair_color = body_core::HairColorChoice::MatchHead;
            seeded.chest_hair_removed = false;
            seeded.arm_hair_removed = false;
            seeded.leg_hair_removed = false;
            seeded.full_body_hair_removed = false;
            next.details_bits = seeded.pack_u64();
            next.facepaint_bits = seeded.pack_facepaint_u32();
            next.appearance_bits = seeded.pack_appearance_u32();
            (false, seeded.body_hair_sig() != want_details.body_hair_sig(), false)
        }
    } else {
        let prev_d = BodyDetails::unpack_all(
            next.details_bits,
            if next.facepaint_bits == u32::MAX {
                0
            } else {
                next.facepaint_bits
            },
            if next.appearance_bits == u32::MAX {
                0
            } else {
                next.appearance_bits
            },
        );
        (
            prev_d.skin_overlay_sig() != want_details.skin_overlay_sig(),
            prev_d.body_hair_sig() != want_details.body_hair_sig(),
            prev_d.appearance_sig() != want_details.appearance_sig(),
        )
    };

    PedComposerDelta {
        tier_changed,
        skin_changed,
        hair_changed,
        app_changed,
    }
}

/// Decides whether the Safehouse Wardrobe exit shutdown window (`08d17348` exit commit,
/// `CInventory` sync, `SARC0015` autosave, and `wardrobe_preview_ped` despawn) is still active.
///
/// While this returns `true`, `vi_body` MUST NOT call `put_pieces_atomic` on `player_ped` or
/// `wardrobe_preview_ped`, because an out-of-band `DYNAMIC_OUTFIT_XX` request mid-exit races
/// `08d17348`'s outfit/accessory commit and drops newly equipped Wardrobe accessories.
#[inline]
fn is_wardrobe_exit_settling(
    in_wardrobe: bool,
    exit_locked: bool,
    shop_menu_active: bool,
    preview_ped_alive: bool,
    last_active_ms: u64,
    last_native_req_ms: u64,
    now_ms: u64,
) -> bool {
    if in_wardrobe || !exit_locked {
        return false;
    }
    if shop_menu_active || preview_ped_alive {
        return true;
    }
    if last_active_ms != 0 && now_ms.saturating_sub(last_active_ms) < 1500 {
        return true;
    }
    last_native_req_ms != 0 && now_ms.saturating_sub(last_native_req_ms) < 600
}

/// Decides whether live slider/detail/eye/tier/body-hair delta refreshes (`tier_changed`,
/// `skin_changed`, `hair_changed`, `app_changed`) may submit a clothing-composer request.
///
/// - Inside Safehouse Wardrobe (`in_wardrobe == true`): NEVER touches `player_ped` (`is_player == true`),
///   because calling `put_pieces_atomic` on `player_ped` while Wardrobe is open submits an out-of-band
///   `DYNAMIC_OUTFIT_XX` request (`0x1427782F0`) that desyncs Wardrobe's `ShopController` / `CInventory`
///   and locks `Save Outfit` (`"Current outfit can't be saved"`). Live edits run strictly on the
///   onscreen Wardrobe preview clone ped (`!is_player && player_slot == Some(slot)`) while on the
///   `Body Studio` tab, and flush onto `player_ped` in one clean atomic request once Wardrobe closes.
/// - While Wardrobe exit is still settling (`wardrobe_exiting == true`): returns `false` for all peds
///   so `08d17348` finishes committing clothes/accessories and despawning `preview_ped` undisturbed.
/// - Outside Wardrobe (`!in_wardrobe && !wardrobe_exiting`): `true` for settled `player_ped` and
///   companion story peds (`slot != player_slot`), never stray/dying same-protagonist preview clones.
#[inline]
fn should_allow_live_edit_composer(
    in_wardrobe: bool,
    wardrobe_exiting: bool,
    on_body_tab: bool,
    is_player: bool,
    player_slot: Option<CharacterSlot>,
    slot: CharacterSlot,
    eligible: bool,
    ped_settled: bool,
) -> bool {
    if in_wardrobe {
        on_body_tab && !is_player && player_slot == Some(slot)
    } else if wardrobe_exiting {
        false
    } else if !is_player && player_slot == Some(slot) {
        false
    } else {
        eligible && ped_settled
    }
}

/// Decides whether strictly `IsBodySlot == 1` persistence (`SLOT_SKINTONE`, male body-hair
/// removal, pubic/armpit hair drift, and active Safehouse Wardrobe grooming protection) may run.
///
/// - Inside Safehouse Wardrobe (`in_wardrobe == true`): runs ONLY on the onscreen Wardrobe preview
///   clone ped (`!is_player && player_slot == Some(slot)`), keeping `player_ped` 100% untouched by
///   `put_pieces_atomic` so native `CInventory` ownership checks and `Save Outfit` always succeed
///   while Skin Tone, Hair, Beard, Makeup, Brows, Lashes, Nails, Teeth, and Body Hair never revert
///   onscreen while browsing or equipping clothes.
/// - While Wardrobe exit is still settling (`wardrobe_exiting == true`): returns `false` so
///   `08d17348` completes its exit outfit/accessory commit & autosave cleanly first.
/// - Outside Wardrobe (`!in_wardrobe && !wardrobe_exiting`): runs on settled `player_ped` and
///   companion story peds (`slot != player_slot`), never stray/dying same-protagonist preview clones.
#[inline]
fn should_allow_body_slot_persist(
    in_wardrobe: bool,
    wardrobe_exiting: bool,
    is_player: bool,
    player_slot: Option<CharacterSlot>,
    slot: CharacterSlot,
    eligible: bool,
    ped_settled: bool,
    native_req_settled: bool,
) -> bool {
    if !ped_settled || !native_req_settled {
        return false;
    }
    if in_wardrobe {
        !is_player && player_slot == Some(slot)
    } else if wardrobe_exiting {
        false
    } else if !is_player && player_slot == Some(slot) {
        false
    } else {
        eligible
    }
}

/// The Lucia to treat as the played one while somebody else is played: the nearest, as the game may keep copies of her.
fn companion_of(player_slot: Option<CharacterSlot>, player: rva::Vec3, lucias: impl Iterator<Item = (usize, rva::Vec3)>) -> Option<usize> {
    if player_slot.is_none() || player_slot == Some(CharacterSlot::Lucia) {
        return None;
    }
    let far = |p: rva::Vec3| (p.x - player.x).powi(2) + (p.y - player.y).powi(2) + (p.z - player.z).powi(2);
    lucias.min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(ped, _)| ped)
}

/// Logs a concise one-line summary of non-body worn pieces (`!is_body_slot`) on `ped` at key
/// Wardrobe & save-reload boundaries so accessory persistence is provable from `vi-body.log`.
fn log_player_non_body_pieces(stage: &'static str, ped: usize, slot: CharacterSlot) {
    let worn = wardrobe_naked::worn_pieces(ped);
    let non_body: Vec<String> = worn
        .iter()
        .filter(|p| p.item != 0 && !wardrobe_naked::is_body_slot(p.slot))
        .map(|p| format!("{:#010x}:{:#010x}", p.slot, p.item))
        .collect();
    tracing::info!(
        "vi_body [wardrobe_trace]: stage={stage} slot={} ped={ped:#x} total={} non_body={} [{}]",
        slot.display_name(),
        worn.len(),
        non_body.len(),
        non_body.join(", ")
    );
}

/// Worn pieces for a clip report, body parts included. `labels` looks up shop names (script thread only).
#[cfg(not(feature = "standalone"))]
fn report_pieces(worn: &[wardrobe_naked::WornPiece], labels: bool) -> Vec<garment_fixes::ReportPiece> {
    worn.iter()
        .filter(|p| p.item != 0)
        .map(|p| {
            let body_slot = wardrobe_naked::is_body_slot(p.slot);
            garment_fixes::ReportPiece {
                slot: p.slot,
                item: p.item,
                variant: p.variant,
                body_slot,
                label: if body_slot || !labels { None } else { hair_makeup::lookup_shop_meta_label(p.item) },
            }
        })
        .collect()
}

#[cfg(feature = "standalone")]
fn report_pieces(_: &[wardrobe_naked::WornPiece], _: bool) -> Vec<garment_fixes::ReportPiece> {
    Vec::new()
}

/// Answers clip-report.asi: what the player wears and how the body is shown (clip_report_state.json).
/// Script thread only (worn pieces, shop labels).
#[cfg(not(feature = "standalone"))]
fn answer_clip_report(root: &std::path::Path, nonce: &str) {
    let player = rva::local_player_ped();
    let slot = player.and_then(rva::identify_ped);
    let pieces = player.map(|pp| report_pieces(&wardrobe_naked::worn_pieces(pp), true)).unwrap_or_default();
    let workout = slot.map(|s| {
        serde_json::json!({ "settings": state::workout(s), "progress": state::workout_progress(s), "summary": state::workout_summary(s) })
    });
    let mut json = garment_fixes::report_json(nonce, slot, &pieces, &state::garment_refit(), workout);
    json["pose"] = player.and_then(rva::entity_skeleton).and_then(pose_dump::dump).unwrap_or(serde_json::Value::Null);
    json["jacket_front"] = format!("{:?}", cloth_marks::status()).into();
    // In the wardrobe the picture shows the stand-in, so her bones are needed too.
    let mut stand_in = None;
    rva::for_each_live_human_ped(|ped, _, _, _, _, story_slot| {
        if slot.is_some() && story_slot == slot && Some(ped) != player && stand_in.is_none() {
            stand_in = Some(ped);
        }
    });
    if let Some(ped) = stand_in {
        json["stand_in_pose"] = rva::entity_skeleton(ped).and_then(pose_dump::dump).unwrap_or(serde_json::Value::Null);
        json["stand_in_jacket_on_bones"] = cloth_marks::on_bones(ped).into();
    }
    match garment_fixes::write_report(root, &json) {
        Ok(()) => tracing::info!("vi_body [clip report]: answered {nonce}: {:?}, {} pieces", slot.map(|s| s.display_name()), pieces.len()),
        Err(e) => tracing::warn!("vi_body [clip report]: could not write {}: {e}", garment_fixes::STATE_FILE),
    }
}

static INIT_ONCE: Once = Once::new();
static CLOCK: OnceLock<Instant> = OnceLock::new();
static ORIG_SCR_UPDATE_ALL: AtomicUsize = AtomicUsize::new(0);

static LAST_HOT_RELOAD_MS: AtomicU64 = AtomicU64::new(0);
static LAST_PED_SCAN_MS: AtomicU64 = AtomicU64::new(0);
static LAST_APPLIED_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_PLAYER_PED: AtomicUsize = AtomicUsize::new(0);
static PREV_IN_WARDROBE: AtomicBool = AtomicBool::new(false);
static WARDROBE_EXIT_LOCKED: AtomicBool = AtomicBool::new(false);
static LAST_WARDROBE_ACTIVE_MS: AtomicU64 = AtomicU64::new(0);
static PREV_IN_TATTOO_PARLOR: AtomicBool = AtomicBool::new(false);
static PREV_IN_CLOTHING_STORE: AtomicBool = AtomicBool::new(false);
static PREV_IN_SALON: AtomicBool = AtomicBool::new(false);
static APPLIED_PEDS: OnceLock<Mutex<HashMap<(usize, u32), AppliedPedState>>> = OnceLock::new();

pub(crate) fn now_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn init_logging() {
    let log_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .map(|d| {
            if d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
                d.parent().map(PathBuf::from).unwrap_or(d)
            } else {
                d
            }
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join(if ALONE { "racemenu.log" } else { "vi-body.log" });
    if let Ok(file) = OpenOptions::new().create(true).write(true).truncate(true).open(&log_path) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_target(false)
            .with_writer(std::sync::Mutex::new(file))
            .try_init();
    }
}

/// Script-thread tick (`rage::scrThread::UpdateAll`, `0x03DE_C110`):
/// - Polls disk hot-reload every 200 ms (instant live sync from offline 3D BodySlide Studio).
/// - Drives smooth Left/Right slider scrubbing inside our native Wardrobe `"Body Studio"` tab.
/// - Scans live Mandy/Vicky/Lucia/Jason peds every 150 ms (or immediately on slider/preset change)
///   and applies native morphs + refreshes the lock-free bone-sculpt table for worker threads.
unsafe extern "system" fn hook_scr_update_all(ins_count: u32) {
    let orig = ORIG_SCR_UPDATE_ALL.load(Ordering::Acquire);
    if orig != 0 {
        let f: unsafe extern "system" fn(u32) = unsafe { std::mem::transmute(orig) };
        unsafe { f(ins_count) };
    }

    let now = now_ms();
    static PEOPLE: AtomicUsize = AtomicUsize::new(0);
    cost::tell(now, PEOPLE.load(Ordering::Relaxed));
    let _tick = cost::time(cost::Work::Tick);

    // 1. Poll external offline 3D Studio / Preset Installer / obody.json changes every 200 ms.
    let last_hr = LAST_HOT_RELOAD_MS.load(Ordering::Relaxed);
    if now.saturating_sub(last_hr) >= 200 {
        LAST_HOT_RELOAD_MS.store(now, Ordering::Relaxed);
        let _files = cost::time(cost::Work::Files);
        if state::poll_hot_reload() {
            hair_makeup::reload_all_persistent_body_mods();
            wardrobe_studio::refresh_all_labels(now);
            obody_ui::on_presets_hot_reloaded();
        }
        // Per-piece clothing fixes and clip reports (clip-report.asi): files of their own, polled here.
        let root = state::store_root();
        garment_fixes::poll_fixes(now, &root);
        breast_support::poll(now, &root);
        #[cfg(not(feature = "standalone"))]
        if let Some(nonce) = garment_fixes::new_request(&root) {
            answer_clip_report(&root, &nonce);
        }
    }

    // 2. Tick native Wardrobe Body Studio Left/Right scrubbing, native OBody NPC picker window,
    // and native accessory-preservation save-load capture.
    {
        let _menus = cost::time(cost::Work::Menus);
        wardrobe_studio::tick(now);
    }
    obody_ui::tick(now);
    workout::tick(now);
    face_mesh::tick(now, wardrobe_studio::race_menu::is_open());
    cloth_marks::tick(now);
    {
        let _skin = cost::time(cost::Work::Skin);
        top_press::skin::tick(now);
    }
    accessory_guard::tick(now);
    // Topless while tattoos are chosen.
    {
        let lucia = rva::local_player_ped().filter(|&p| rva::identify_ped(p) == Some(CharacterSlot::Lucia));
        let shop = hair_makeup::is_tattoo_parlor_catalog(wardrobe_studio::active_shop_catalog());
        tattoo_topless::tick(lucia, shop, wardrobe_studio::race_menu::on_tattoos(), now);
    }

    // 2b. Track Safehouse Wardrobe open/close transitions at 60 Hz on the script thread so
    // `WardrobeGroomGuard` snapshots the player's untouched pre-Wardrobe grooming pieces before
    // any clothing preview can revert them.
    let cur_in_wardrobe = wardrobe_studio::in_wardrobe();
    if cur_in_wardrobe {
        WARDROBE_EXIT_LOCKED.store(true, Ordering::Release);
        LAST_WARDROBE_ACTIVE_MS.store(now, Ordering::Release);
    }
    let prev_in_wardrobe = PREV_IN_WARDROBE.swap(cur_in_wardrobe, Ordering::AcqRel);
    if cur_in_wardrobe != prev_in_wardrobe {
        if cur_in_wardrobe {
            if let Some(pp) = rva::local_player_ped() {
                if let Some(pslot) = rva::identify_ped(pp) {
                    hair_makeup::on_wardrobe_opened(pslot);
                    wardrobe_studio::sync_naked_node_items_on_wardrobe_open(pslot);
                    log_player_non_body_pieces("wardrobe_open", pp, pslot);
                }
            }
        } else {
            LAST_WARDROBE_ACTIVE_MS.store(now, Ordering::Release);
            hair_makeup::on_wardrobe_closed(now);
        }
    }

    let cur_gen = state::generation();
    let dirty = LAST_APPLIED_GEN.swap(cur_gen, Ordering::AcqRel) != cur_gen;
    // In a menu a new piece has to look right from its first frame, so that the scan doesn't wait for its turn.
    let in_menu = cur_in_wardrobe || jiggle::at_once();
    let scan_due = now.saturating_sub(LAST_PED_SCAN_MS.load(Ordering::Relaxed)) >= 150
        || (in_menu && (breast_support::changed_clothes() || top_press::is_reading()));

    if dirty || scan_due {
        let _scan = cost::time(cost::Work::Scan);
        LAST_PED_SCAN_MS.store(now, Ordering::Relaxed);
        morphs::update_desired_tiers();
        body_details::update_desired_details();

        struct LivePedRow {
            ped: usize,
            handle: u32,
            model_key: u64,
            is_male: bool,
            story_slot: Option<CharacterSlot>,
            pos: rva::Vec3,
        }
        let mut live_peds: Vec<LivePedRow> = Vec::with_capacity(64);
        rva::for_each_live_human_ped(|ped, handle, pos, model_key, gender, story_slot| {
            let is_male = story_slot.map_or(gender.is_male(), CharacterSlot::is_male);
            live_peds.push(LivePedRow {
                ped,
                handle,
                model_key,
                is_male,
                story_slot,
                pos,
            });
        });

        PEOPLE.store(live_peds.len(), Ordering::Relaxed);

        let refit_cfg = state::garment_refit();
        let player = rva::local_player_ped();
        let player_slot = player.and_then(rva::identify_ped);
        let player_model = player.and_then(rva::ped_model_key64);
        let in_wardrobe = wardrobe_studio::in_wardrobe();
        let on_body_tab = wardrobe_studio::on_body_tab();
        if in_wardrobe {
            underwear::start_over();
            underwear::menu_open();
            reset_shower_outfit_guard(false);
            let last_req = obody_naked::last_native_req_apply_ms();
            if last_req != 0 && now.saturating_sub(last_req) >= 100 {
                if let Some(pslot) = player_slot {
                    wardrobe_studio::sync_naked_node_items_after_wardrobe_req(pslot, last_req);
                }
            }
        }
        let active_shop_cat = wardrobe_studio::active_shop_catalog();
        let cur_in_tattoo_parlor = hair_makeup::is_tattoo_parlor_catalog(active_shop_cat);
        let prev_in_tattoo_parlor =
            PREV_IN_TATTOO_PARLOR.swap(cur_in_tattoo_parlor, Ordering::AcqRel);
        if prev_in_tattoo_parlor && !cur_in_tattoo_parlor {
            if let Some(pslot) = player_slot {
                hair_makeup::resync_persistent_body_mods_from_ped(pslot);
            }
        }
        let cur_in_clothing_store = hair_makeup::is_clothing_store_catalog(active_shop_cat);
        if cur_in_clothing_store {
            underwear::menu_open();
            reset_shower_outfit_guard(false);
        }
        // Clothes that go on or off in our own menus are the player's doing: no shower, and nothing to put back.
        let our_menu_open = wardrobe_studio::our_menu_open();
        if our_menu_open {
            reset_shower_outfit_guard(true);
        }
        let prev_in_clothing_store =
            PREV_IN_CLOTHING_STORE.swap(cur_in_clothing_store, Ordering::AcqRel);
        if prev_in_clothing_store && !cur_in_clothing_store {
            if let Some(pslot) = player_slot {
                hair_makeup::adopt_store_earring_on_exit(pslot);
                if let Some(pp) = player {
                    let cur = wardrobe_naked::worn_pieces(pp);
                    if wardrobe_naked::has_any_garment_piece(&cur) {
                        record_clothed_outfit_for_shower(pslot, &cur);
                    }
                }
            }
        }
        let cur_in_salon = hair_makeup::is_salon_catalog(active_shop_cat);
        let prev_in_salon = PREV_IN_SALON.swap(cur_in_salon, Ordering::AcqRel);
        if !prev_in_salon && cur_in_salon {
            hair_makeup::remember_salon_hair(player_slot);
        }
        if prev_in_salon && !cur_in_salon {
            if let Some(pslot) = player_slot {
                hair_makeup::adopt_salon_grooming_on_exit(pslot);
            }
        }
        let cur_player_ptr = player.unwrap_or(0);
        if cur_player_ptr != 0 {
            let prev_player_ptr = LAST_PLAYER_PED.swap(cur_player_ptr, Ordering::AcqRel);
            if prev_player_ptr != 0 && cur_player_ptr != prev_player_ptr && !in_wardrobe {
                // Save-reload or protagonist swap spawned a fresh player ped: clear any prior
                // Wardrobe exit lock, drop transient in-session overrides, and reload persisted
                // Face Preset + Body Studio grooming, piercings/earrings, tattoos, and char mixes!
                WARDROBE_EXIT_LOCKED.store(false, Ordering::Release);
                LAST_WARDROBE_ACTIVE_MS.store(0, Ordering::Release);
                reset_shower_outfit_guard(true);
                underwear::start_over();
                workout::on_player_changed(now);
                char_mix::on_save_reloaded();
                if let Some(pslot) = player_slot {
                    log_player_non_body_pieces("ped_reload", cur_player_ptr, pslot);
                    hair_makeup::clear_live_skin_tone_override(pslot);
                    hair_makeup::reload_persistent_body_mods(pslot);
                }
            }
        }
        let preview_ped_alive = player.is_some()
            && player_slot.is_some_and(|pslot| {
                live_peds
                    .iter()
                    .any(|r| Some(r.ped) != player && r.story_slot == Some(pslot))
            });
        let shop_menu_active = rva::is_uiapp_active(rva::SHOP_MENU_APP_HASH);
        jiggle::show_at_once(shop_menu_active || in_wardrobe);
        if in_wardrobe || (WARDROBE_EXIT_LOCKED.load(Ordering::Acquire) && (shop_menu_active || preview_ped_alive)) {
            LAST_WARDROBE_ACTIVE_MS.store(now, Ordering::Release);
        }
        let wardrobe_exiting = if WARDROBE_EXIT_LOCKED.load(Ordering::Acquire) {
            let still_settling = is_wardrobe_exit_settling(
                in_wardrobe,
                true,
                shop_menu_active,
                preview_ped_alive,
                LAST_WARDROBE_ACTIVE_MS.load(Ordering::Acquire),
                obody_naked::last_native_req_apply_ms(),
                now,
            );
            if !in_wardrobe && !still_settling {
                WARDROBE_EXIT_LOCKED.store(false, Ordering::Release);
                if let (Some(pp), Some(pslot)) = (player, player_slot) {
                    log_player_non_body_pieces("wardrobe_exit_settled", pp, pslot);
                    let cur = wardrobe_naked::worn_pieces(pp);
                    if wardrobe_naked::has_any_garment_piece(&cur) {
                        record_clothed_outfit_for_shower(pslot, &cur);
                    }
                }
            }
            still_settling
        } else {
            false
        };
        let mut bone_entries: Vec<(usize, bool, BodyPreset, [f32; 6])> = Vec::new();
        let mut face_entries: Vec<(usize, usize, LipSculpt)> = Vec::new();
        let mut physics_skels: Vec<(usize, skin_room::Room)> = Vec::new();
        if player.is_none() {
            face_mesh::aim(None);
            cloth_marks::aim(None, Vec::new());
        }
        let mut shaped_faces: Vec<(usize, body_core::face_shape::FaceShape)> = Vec::new();
        // Who wears a jacket over a top: the player and her stand-in in the wardrobe.
        let mut in_jackets: Vec<(usize, bool)> = Vec::new();
        let mut live_keys: Vec<(usize, u32)> = Vec::with_capacity(live_peds.len());
        let applied_map = APPLIED_PEDS.get_or_init(|| Mutex::new(HashMap::new()));

        // Refresh lock-free tracked `CPedDrawHandler*` (`[ped + 0x28]`) and `var_comp_data*`
        // (`[draw_handler + 0x150]`) tables BEFORE any ped composer requests run so custom
        // `EyeColor` shader-group cloning (`hook_maybe_clone_sg`) and independent Chest/Arm Hair
        // GPU region masking (`hook_get_hair_cut_mask`) are ready immediately.
        let mut eye_handlers: Vec<(CharacterSlot, usize)> = Vec::new();
        let mut hair_comp_data: Vec<(CharacterSlot, usize)> = Vec::new();
        for row in &live_peds {
            if let Some(slot) = row.story_slot {
                let is_player = player == Some(row.ped);
                let eligible = is_player || player_slot == Some(slot) || state::apply_to_npcs();
                if eligible {
                    if let Some(dh) = unsafe { rva::rd::<usize>(row.ped + rva::ENT_DRAW_HANDLER_OFF) } {
                        if rva::is_valid_ptr(dh) {
                            if !eye_handlers.iter().any(|&(_, h)| h == dh) {
                                eye_handlers.push((slot, dh));
                            }
                            if let Some(vcd) = unsafe { rva::rd::<usize>(dh + rva::DRAW_HANDLER_VAR_COMP_OFF) } {
                                if rva::is_valid_ptr(vcd)
                                    && !hair_comp_data.iter().any(|&(_, p)| p == vcd)
                                {
                                    hair_comp_data.push((slot, vcd));
                                }
                            }
                        }
                    }
                }
            }
        }
        body_details::refresh_eye_tracked_handlers(&eye_handlers);
        body_details::refresh_hair_tracked_comp_data(&hair_comp_data);

        // Playing somebody else, Lucia beside him keeps everything her body has when she is played.
        let companion = player.and_then(rva::entity_world_pos).and_then(|at| {
            companion_of(player_slot, at, live_peds.iter().filter(|r| r.story_slot == Some(CharacterSlot::Lucia)).map(|r| (r.ped, r.pos)))
        });

        // Per-piece fixes: what the player and the wardrobe stand-in wear now. Nobody else.
        {
            let mut worn_lists: Vec<(usize, CharacterSlot, bool, Vec<(u32, u32)>)> = Vec::new();
            let mut stand_in = None;
            let mut shown = Vec::new();
            for row in &live_peds {
                let is_player = player == Some(row.ped);
                let is_preview = morphs::is_shop_preview(
                    shop_menu_active, player_slot, player_model, row.story_slot, row.model_key,
                );
                let is_companion = companion == Some(row.ped);
                if let (true, Some(slot)) = (is_player || is_preview || is_companion, row.story_slot) {
                    let pieces = wardrobe_naked::worn_pieces(row.ped);
                    if is_preview && !is_player && stand_in.is_none() {
                        stand_in = Some((slot, report_pieces(&pieces, false)));
                    }
                    let worn = pieces.iter().map(|p| (p.item, p.variant)).collect();
                    shown.push((row.ped, pieces));
                    worn_lists.push((row.ped, slot, is_player, worn));
                }
            }
            garment_fixes::remember_stand_in(stand_in);
            bridge::tick(now, shown.iter().map(|(ped, worn)| (*ped, worn.as_slice())));
            let fix_peds: Vec<garment_fixes::FixPed<'_>> = worn_lists
                .iter()
                .map(|(ped, slot, is_player, worn)| garment_fixes::FixPed { ped: *ped, slot: *slot, is_player: *is_player, worn })
                .collect();
            if garment_fixes::update_worn(&fix_peds) {
                state::bump_generation();
            }
        }

        // Dynamic tan (off unless mods/body_studio/tan.json says so): the played lead only, never in the
        // wardrobe, a shop or the first seconds after loading, when what she wears is not hers yet.
        if let (Some(pp), Some(pslot)) = (player, player_slot) {
            if tan::due(now) {
                // Bare skin counts: worn Naked, only body pieces are listed and nothing covers her.
                let settled = !in_wardrobe && !shop_menu_active && !underwear::just_loaded(now);
                let pieces = if settled { wardrobe_naked::worn_pieces(pp) } else { Vec::new() };
                let slots: Vec<u32> = pieces.iter().filter(|p| p.item != 0).map(|p| p.slot).collect();
                tan::tick(now, pslot, (settled && !pieces.is_empty()).then_some(slots.as_slice()));
            }
        }

        let mut ambient_logged = 0u32;
        // Everyone but herself: copies of her that the game keeps ready may share her skin.
        let people: Vec<usize> = live_peds.iter().filter(|row| row.story_slot != Some(CharacterSlot::Lucia)).map(|row| row.ped).collect();
        let is_her_stand_in = |row: &LivePedRow| {
            row.story_slot == Some(CharacterSlot::Lucia)
                && morphs::is_shop_preview(shop_menu_active, player_slot, player_model, row.story_slot, row.model_key)
                && player != Some(row.ped)
        };
        let has_stand_in = live_peds.iter().any(is_her_stand_in);
        for row in &live_peds {
            let key = (row.ped, row.handle);
            live_keys.push(key);

            let is_player = player == Some(row.ped);
            let is_preview = morphs::is_shop_preview(
                shop_menu_active, player_slot, player_model, row.story_slot, row.model_key,
            );
            let mut desired = state::effective_preset_for_ped(
                row.ped,
                row.handle,
                row.model_key,
                row.is_male,
                is_player || is_preview,
                row.story_slot,
            );
            // Body physics: only the adult woman you play, her stand-in in the wardrobe, and Lucia while you play Jason.
            let is_companion = companion == Some(row.ped);
            let mut reshape = false;
            if (is_player || is_preview || is_companion) && !row.is_male && row.story_slot == Some(CharacterSlot::Lucia) {
                let worn = wardrobe_naked::worn_pieces(row.ped);
                let slots: Vec<u32> = worn.iter().filter(|p| p.item != 0).map(|p| p.slot).collect();
                breast_support::remember_body(desired.as_ref());
                // Also while her body is edited: she looks the same in every menu as in play.
                let fit = breast_support::fit(&worn);
                fit.shape(&mut desired);
                let mut refit = state::garment_refit();
                if let Some(preset) = &desired {
                    open_chest::want(refit.skin_room && chest_fit::share(false, preset, &refit) > 0.0);
                    open_chest::open_up(&worn);
                }
                let mut room = skin_room::for_clothes(&slots, desired.as_ref(), &refit);
                let pairs: Vec<(u32, u32)> = worn.iter().filter(|p| p.item != 0).map(|p| (p.slot, p.item)).collect();
                let over_bra = cloth_marks::cloth_mod() && skin_room::open_over_bra(&pairs, desired.as_ref(), &refit);
                in_jackets.push((row.ped, room.layered || over_bra));
                // The shape for two layers is only right where both hang on the bones.
                if room.layered && !cloth_marks::on_bones(row.ped) {
                    refit.jacket_room = false;
                    room = skin_room::for_clothes(&slots, desired.as_ref(), &refit);
                }
                room.keep_size(cloth_marks::full_size(), &slots);
                room.support = breast_support::support(&worn);
                room.motion = fit.motion();
                let (sag, support) = room.sag(jiggle::config().sag);
                reshape = sag_shape::set(row.ped, sag_shape::hold(sag, support));
                reshape |= breast_support::is_new_for(row.ped, &fit);
                arm_room::breasts_are(breast_support::size(desired.as_ref()));
                top_press::wears_over(breast_support::outer(&worn));
                room.press = top_press::tick(row.ped, now, breast_support::tightness(&worn), jiggle::config().top_press, breast_support::size(desired.as_ref()), &people, !is_player || !has_stand_in);
                physics_skels.extend(rva::entity_skeleton(row.ped).map(|skel| (skel, room)));
            }

            let prev = applied_map.lock().ok().and_then(|m| m.get(&key).copied());
            let prev_st = prev.unwrap_or(AppliedPedState {
                applied_gen: u64::MAX,
                morphed: false,
                tier: u32::MAX,
                details_bits: u64::MAX,
                facepaint_bits: u32::MAX,
                appearance_bits: u32::MAX,
                first_seen_ms: now,
                last_skintone_sync_ms: 0,
                last_bodyhair_sync_ms: 0,
                last_groom_sync_ms: 0,
                last_mix_sync_ms: 0,
                last_composer_submit_ms: 0,
                hair_pending_stream: false,
                hair_last_check_ms: 0,
                hair_outfit_sig: 0,
                hair_retry_count: 0,
                persist_mods_outfit_sig: 0,
                persist_mods_drift_sig: 0,
                persist_mods_retry_count: 0,
                persist_mods_initial_synced: false,
                in_native_shower: false,
                reload_settled_logged: false,
                face_tries: 0,
                look_was_reset: false,
                dyn_tan_bits: u64::MAX,
            });
            let mut next = prev_st;
            if reshape {
                // Breast sag, the worn clothes' support or their own breast sliders changed: the shape must be written again.
                next.applied_gen = u64::MAX;
            }

            // Face, detail and bone-only edits must not zero the game's body shape.
            next.sync_shape(
                cur_gen,
                desired
                    .as_ref()
                    .filter(|p| morphs::has_shape_morphs(p, row.is_male) || sag_shape::get(row.ped).0 != 0.0),
                |preset| {
                    let (e_ok, r_ok) =
                        morphs::apply_morphs_to_ped_by_gender(row.ped, row.is_male, preset);
                    if dirty && (row.story_slot.is_some() || ambient_logged < 4) {
                        if row.story_slot.is_none() {
                            ambient_logged += 1;
                        }
                        tracing::info!(
                            "vi_body [apply]: slot={:?} model={:#018x} preset={:?} expr={e_ok} rig={r_ok}",
                            row.story_slot.map(|s| s.display_name()),
                            row.model_key,
                            preset.name
                        );
                    }
                    (e_ok, r_ok)
                },
                || {
                    let restored = morphs::restore_vanilla_bodyshape(row.ped, row.handle);
                    if restored && row.story_slot.is_some() {
                        tracing::info!("vi_body [restore]: native body writer called for {:?} ped={:#x}", row.story_slot, row.ped);
                    }
                    restored
                },
            );

            // Face shape: the character you play and the stand-in in the wardrobe, never people in the street.
            if (is_player || is_preview || is_companion) && row.story_slot.is_some() {
                let shape = desired.as_ref().map(|p| p.face_shape.clone()).unwrap_or_default();
                if is_player {
                    face_mesh::aim(Some((row.ped, &shape)));
                }
                shaped_faces.extend(rva::entity_skeleton(row.ped).map(|skel| (skel, shape)));
            }

            // Extra clothing room from per-piece fixes: only the player, the wardrobe stand-in and the companion.
            let extra = if is_player || is_preview || is_companion { garment_fixes::push_for_ped(row.ped) } else { [0.0; 6] };
            if is_player {
                if let Some(slot) = row.story_slot {
                    garment_fixes::remember_player(slot, desired.as_ref(), extra);
                }
            }
            if desired.is_none() && extra.iter().any(|v| v.abs() > 1e-6) {
                // No body preset (the game's own body): the worn pieces still get their room.
                let stock = BodyPreset::stock(
                    "Vanilla Stock",
                    if row.is_male { body_core::BodyGender::Male } else { body_core::BodyGender::Female },
                );
                if bones::needs_garment_refit_with(&stock, &refit_cfg, extra) {
                    if let Some(skel) = rva::entity_skeleton(row.ped) {
                        bone_entries.push((skel, row.is_male, stock, extra));
                    }
                }
            }
            if let Some(preset) = desired {
                let need_bones = !preset.bones.is_neutral() || bones::needs_garment_refit_with(&preset, &refit_cfg, extra);
                let need_lips = !preset.lips.is_neutral();
                if need_bones || need_lips {
                    if let Some(skel) = rva::entity_skeleton(row.ped) {
                        if need_bones {
                            bone_entries.push((skel, row.is_male, preset.clone(), extra));
                        }
                        if need_lips {
                            face_entries.push((row.ped, skel, preset.lips));
                        }
                    }
                }
            }

            // Story-slot skin normal tier, GPU skin overlays (Cellulite/Stretchmarks/Tanlines),
            // and 3D strand body hair (Pubic/Armpit) sync via native ped composer.
            if let Some(slot) = row.story_slot {
                let eligible = is_player || player_slot == Some(slot) || state::apply_to_npcs();
                let want_tier = if eligible {
                    morphs::desired_tier(slot)
                } else {
                    morphs::TIER_PASSTHROUGH
                };
                let want_details = if eligible {
                    body_details::desired_details(slot)
                } else {
                    BodyDetails::default()
                };
                let want_bits = want_details.pack_u64();
                let want_fp_bits = want_details.pack_facepaint_u32();
                let want_app_bits = want_details.pack_appearance_u32();

                let PedComposerDelta {
                    tier_changed,
                    skin_changed,
                    hair_changed,
                    app_changed,
                } = evaluate_ped_composer_delta(&mut next, want_tier, want_details, in_wardrobe);
                // Dynamic tan (tan.rs) is drawn by the same skin overlay hooks: a change needs the same refresh.
                let want_dyn_tan = if eligible { tan::dyn_bits(slot) } else { 0 };
                if next.dyn_tan_bits == u64::MAX {
                    next.dyn_tan_bits = want_dyn_tan;
                }
                let skin_changed = skin_changed || next.dyn_tan_bits != want_dyn_tan;

                if hair_changed {
                    next.hair_retry_count = 0;
                    next.hair_pending_stream = false;
                }

                let want_skintone = if eligible {
                    let st = hair_makeup::desired_skin_tone_piece(slot, &want_details);
                    hair_makeup::sync_user_skin_tone_for_slot(slot, st);
                    st
                } else {
                    None
                };
                // Give newly spawned / save-reloaded peds brief settle time so initial spawn
                // streaming completes before submitting `IsBodySlot == 1` persistence requests.
                // After any native `REQ_APPLY` (clothing hover/equip, Save Outfit, New Game intro
                // outfit swap), wait 150 ms so we never race the engine, then restore promptly!
                let skintone_settle_ms = if in_wardrobe { 350 } else { 1200 };
                let skintone_cooldown_ms = if in_wardrobe { 450 } else { 900 };
                let ped_settled = now.saturating_sub(next.first_seen_ms) >= skintone_settle_ms;
                let last_native_req = obody_naked::last_native_req_apply_ms();
                let native_req_settled =
                    last_native_req == 0 || now.saturating_sub(last_native_req) >= 150;
                let allow_live_edit = should_allow_live_edit_composer(
                    in_wardrobe,
                    wardrobe_exiting,
                    on_body_tab,
                    is_player,
                    player_slot,
                    slot,
                    eligible,
                    ped_settled,
                );
                let allow_bg_persist = should_allow_body_slot_persist(
                    in_wardrobe,
                    wardrobe_exiting,
                    is_player,
                    player_slot,
                    slot,
                    eligible,
                    ped_settled,
                    native_req_settled,
                );
                let need_stock_capture = is_player
                    && (!in_wardrobe || on_body_tab)
                    && hair_makeup::needs_stock_skin_tone(slot);
                let own_submit_settled = now.saturating_sub(next.last_composer_submit_ms) >= 450;
                let native_req_newer_than_submit =
                    last_native_req > next.last_composer_submit_ms && native_req_settled;
                let bg_composer_ready = own_submit_settled || native_req_newer_than_submit;
                let skintone_due = bg_composer_ready
                    && (now.saturating_sub(next.last_skintone_sync_ms) >= skintone_cooldown_ms
                        || (last_native_req > next.last_skintone_sync_ms && native_req_settled));
                let check_skintone = allow_bg_persist
                    && !char_mix::has_pending_mix_apply(now)
                    && want_skintone.is_some_and(|(st_item, _)| {
                        st_item != 0
                            && !hair_makeup::has_pending_skintone_apply(now)
                            && skintone_due
                    });
                let bodyhair_due = bg_composer_ready
                    && (now.saturating_sub(next.last_bodyhair_sync_ms) >= skintone_cooldown_ms
                        || (last_native_req > next.last_bodyhair_sync_ms && native_req_settled));
                let check_bodyhair = allow_bg_persist
                    && slot.is_male()
                    && (want_details.chest_hair_removed
                        || want_details.arm_hair_removed
                        || want_details.leg_hair_removed
                        || want_details.full_body_hair_removed)
                    && !hair_makeup::has_pending_bodyhair_apply()
                    && bodyhair_due;
                let groom_due = bg_composer_ready
                    && (now.saturating_sub(next.last_groom_sync_ms) >= 450
                        || (last_native_req > next.last_groom_sync_ms && native_req_settled));
                let shower_restore_active = is_player && has_active_shower_outfit_restore(slot, now);
                let persist_mods_due = next.in_native_shower
                    || (bg_composer_ready
                        && (shower_restore_active
                            || now.saturating_sub(next.last_groom_sync_ms) >= skintone_cooldown_ms
                            || (last_native_req > next.last_groom_sync_ms && native_req_settled)));
                let check_wardrobe_groom = in_wardrobe
                    && allow_bg_persist
                    && !hair_makeup::has_pending_groom_apply(now)
                    && groom_due;
                let check_post_wardrobe_sync = !in_wardrobe
                    && is_player
                    && allow_bg_persist
                    && hair_makeup::has_pending_post_wardrobe_sync(slot, now);
                let check_persistent_mods = !in_wardrobe
                    && state::is_enabled()
                    && allow_bg_persist
                    && !cur_in_tattoo_parlor
                    && !cur_in_salon
                    && !check_post_wardrobe_sync
                    && !hair_makeup::is_post_wardrobe_sync_queued(slot, now)
                    && !hair_makeup::has_pending_groom_apply(now)
                    && persist_mods_due
                    && (is_player || hair_makeup::has_persistent_body_mods(slot));
                let check_acc_reload_restore = is_player
                    && !in_wardrobe
                    && !wardrobe_exiting
                    && allow_bg_persist
                    && accessory_guard::has_pending_post_reload_restore(row.ped, now);
                if is_player
                    && in_wardrobe
                    && state::is_enabled()
                    && !tattoo_topless::undressed(row.ped)
                    && underwear::active(slot)
                    && now.saturating_sub(last_native_req) >= 400
                    && underwear::look_due(now)
                {
                    underwear::note_player_look(slot, &wardrobe_naked::worn_pieces(row.ped));
                }
                let check_underwear = (is_player || in_wardrobe)
                    && allow_bg_persist
                    && groom_due
                    && state::is_enabled()
                    && !cur_in_clothing_store
                    && !cur_in_tattoo_parlor
                    && !cur_in_salon
                    && !hair_makeup::has_pending_groom_apply(now)
                    && underwear::active(slot);
                let (
                    skintone_changed,
                    bodyhair_persist,
                    groom_restore_steps,
                    post_wardrobe_sync_active,
                    persistent_mods_active,
                    acc_reload_restore_active,
                    currently_in_native_shower,
                ) =
                    if need_stock_capture
                        || check_skintone
                        || check_bodyhair
                        || check_wardrobe_groom
                        || check_post_wardrobe_sync
                        || check_persistent_mods
                        || check_acc_reload_restore
                        || check_underwear
                    {
                        let cur_worn = wardrobe_naked::worn_pieces(row.ped);
                        // Clothes that this mod took off are no shower, and nothing may put a part of them on.
                        let for_tattoos = tattoo_topless::undressed(row.ped);
                        let stripped = obody_naked::is_stripped(row.ped) || for_tattoos;
                        // Detect when the game natively strips `player_ped` 100% naked for an in-world
                        // activity such as taking a Shower (NOT our Wardrobe "Naked" outfit).
                        // Stay 100% hands-off while showering so the game's shower script cleanly
                        // washes off makeup AND preserves the player's exact pre-shower outfit!
                        let bare_now = is_player
                            && !our_menu_open
                            && !in_wardrobe
                            && !wardrobe_exiting
                            && !wardrobe_naked::is_committed_naked()
                            && !stripped
                            && !cur_worn.is_empty()
                            && !underwear::bare_by_choice(slot, &cur_worn)
                            && !stay_bare::chosen_bare()
                            && !wardrobe_naked::wears_towel(&cur_worn)
                            && !wardrobe_naked::has_any_garment_piece(&cur_worn);
                        let undressed_by_load = is_undressed_by_load(
                            bare_now, next.in_native_shower, underwear::since_load(now), was_dressed(slot));
                        let in_shower_now = bare_now && !undressed_by_load;
                        if undressed_by_load && !has_active_shower_outfit_restore(slot, now) {
                            tracing::info!("vi_body [saved look]: another mod took the clothes off after the load, the saved outfit goes on again");
                            begin_shower_outfit_guard(slot);
                            arm_post_shower_outfit_restore(slot, now);
                        }
                        let just_entered_shower = in_shower_now && !next.in_native_shower;
                        let just_exited_shower = !in_shower_now && next.in_native_shower;
                        next.in_native_shower = in_shower_now;
                        if just_entered_shower {
                            begin_shower_outfit_guard(slot);
                        } else if just_exited_shower && tan::is_outside() {
                            // Nobody showers outdoors: the clothes were off for another reason, and these were chosen.
                            tracing::info!("vi_body [shower]: dressed outdoors, that was no shower");
                            reset_shower_outfit_guard(false);
                        } else if just_exited_shower {
                            arm_post_shower_outfit_restore(slot, now);
                        } else if is_player && underwear::just_loaded(now) {
                            // The default clothes a new ped is made with are not the player's.
                            reset_shower_outfit_guard(true);
                        } else if is_player
                            && !in_wardrobe
                            && !wardrobe_exiting
                            && !in_shower_now
                            && !has_active_shower_outfit_restore(slot, now)
                            && !for_tattoos
                            && wardrobe_naked::has_any_garment_piece(&cur_worn)
                        {
                            record_clothed_outfit_for_shower(slot, &cur_worn);
                        }
                        if in_shower_now {
                            (false, false, Vec::new(), false, false, false, true)
                        } else {
                            if is_player
                                && !in_wardrobe
                                && !wardrobe_exiting
                                && !next.reload_settled_logged
                                && now.saturating_sub(next.first_seen_ms) >= 2200
                                && (last_native_req == 0 || now.saturating_sub(last_native_req) >= 600)
                            {
                                next.reload_settled_logged = true;
                                log_player_non_body_pieces("ped_reload_settled", row.ped, slot);
                            }
                            if need_stock_capture {
                                hair_makeup::record_stock_skin_tone_if_unset(
                                    slot,
                                    &cur_worn,
                                    want_skintone.map(|(it, _)| it),
                                );
                            }
                            let st_chg = if check_skintone {
                                let st_item = want_skintone.map(|(it, _)| it).unwrap_or(0);
                                !cur_worn.iter().any(|p| {
                                    p.slot == body_details::SLOT_SKINTONE && p.item == st_item
                                }) && wardrobe_naked::item_def_exists(st_item)
                            } else {
                                false
                            };
                            let bh_chg = if check_bodyhair {
                                let need_strip_both_upper = want_details.chest_hair_removed
                                    && want_details.arm_hair_removed
                                    && cur_worn.iter().any(|p| {
                                        matches!(
                                            p.slot,
                                            body_details::SLOT_CHEST_HAIR
                                                | body_details::SLOT_CHEST_HAIR_COLOR
                                        )
                                    });
                                let need_arm_carrier = want_details.chest_hair_removed
                                    && !want_details.arm_hair_removed
                                    && !cur_worn.iter().any(|p| {
                                        p.slot == body_details::SLOT_CHEST_HAIR
                                            && p.item == body_details::ITEM_MR1_CHEST_HAIR_STOCK
                                    })
                                    && wardrobe_naked::item_def_exists(
                                        body_details::ITEM_MR1_CHEST_HAIR_STOCK,
                                    );
                                let need_strip_other = cur_worn.iter().any(|p| {
                                    (want_details.leg_hair_removed
                                        && matches!(
                                            p.slot,
                                            body_details::SLOT_LEG_HAIR
                                                | body_details::SLOT_LEG_HAIR_COLOR
                                        ))
                                        || (want_details.full_body_hair_removed
                                            && p.slot == body_details::SLOT_FULL_BODY_HAIR)
                                });
                                need_strip_both_upper || need_arm_carrier || need_strip_other
                            } else {
                                false
                            };
                            let (mut groom_steps, post_sync, persist_active) = if check_wardrobe_groom {
                                (
                                    hair_makeup::build_wardrobe_groom_restore_steps(slot, &cur_worn),
                                    false,
                                    false,
                                )
                            } else if check_post_wardrobe_sync {
                                let steps = hair_makeup::build_post_wardrobe_player_sync_steps(
                                    slot, &cur_worn, now,
                                );
                                let active = !steps.is_empty();
                                if !active {
                                    next.persist_mods_outfit_sig =
                                        hair_makeup::clothing_outfit_sig(&cur_worn);
                                    next.persist_mods_initial_synced = true;
                                    next.last_groom_sync_ms = now;
                                }
                                (steps, active, false)
                            } else if check_persistent_mods {
                                let cur_sig = hair_makeup::clothing_outfit_sig(&cur_worn);
                                let clothing_changed = just_exited_shower
                                    || (next.persist_mods_outfit_sig != 0
                                        && next.persist_mods_outfit_sig != cur_sig);
                                if !next.persist_mods_initial_synced && is_player && !cur_in_clothing_store {
                                    hair_makeup::observe_player_body_mods(slot, &cur_worn);
                                }
                                if clothing_changed {
                                    next.persist_mods_retry_count = 0;
                                    next.persist_mods_drift_sig = 0;
                                }
                                // Grooming (hair/makeup/nails) restores ONLY on initial post-reload
                                // sync so Salon, Mirror, and Shower edits are never fought.
                                // Tattoos & Piercings are checked on EVERY settled freeroam tick
                                // (regardless of `clothing_changed`) so the game's Stage 2 post-shower
                                // pass (`REQ_ATTACH mode=1`, which keeps clothes while wiping all
                                // `IsBodySlot == 1` tattoos/piercings) is caught immediately!
                                let restore_grooming = !next.persist_mods_initial_synced;
                                let raw_steps = if hair_makeup::has_persistent_body_mods(slot) {
                                    hair_makeup::build_persistent_body_mods_restore_steps(
                                        slot,
                                        &cur_worn,
                                        cur_in_clothing_store,
                                        clothing_changed,
                                        restore_grooming,
                                    )
                                } else {
                                    Vec::new()
                                };
                                let drift_sig = if raw_steps.is_empty() {
                                    0
                                } else {
                                    steps_signature(&raw_steps)
                                };
                                if drift_sig != 0 && drift_sig != next.persist_mods_drift_sig {
                                    next.persist_mods_drift_sig = drift_sig;
                                    next.persist_mods_retry_count = 0;
                                }
                                let steps = if next.persist_mods_retry_count < 4 {
                                    raw_steps
                                } else {
                                    Vec::new()
                                };
                                if steps.is_empty() {
                                    next.persist_mods_outfit_sig = cur_sig;
                                    next.persist_mods_initial_synced = true;
                                    if drift_sig == 0 {
                                        next.persist_mods_drift_sig = 0;
                                        next.persist_mods_retry_count = 0;
                                    }
                                    // What came with the game's own head is no choice of the player.
                                    if is_player
                                        && !clothing_changed
                                        && !next.look_was_reset
                                        && !char_mix::has_lost_face(slot, &cur_worn)
                                        && now.saturating_sub(next.last_groom_sync_ms) >= 600
                                    {
                                        let _ = hair_makeup::adopt_native_freeroam_changes(
                                            slot,
                                            &cur_worn,
                                            cur_in_clothing_store,
                                        );
                                    }
                                    next.last_groom_sync_ms = now;
                                    (Vec::new(), false, false)
                                } else {
                                    if next.persist_mods_outfit_sig == 0 {
                                        next.persist_mods_outfit_sig = cur_sig;
                                    }
                                    (steps, false, true)
                                }
                            } else {
                                (Vec::new(), false, false)
                            };
                            let acc_reload_active = if check_acc_reload_restore {
                                let acc_steps = accessory_guard::build_post_reload_restore_steps(
                                    row.ped, &cur_worn, now,
                                );
                                let active = !acc_steps.is_empty();
                                for s in acc_steps {
                                    if !groom_steps.iter().any(|g| g.item == s.item && g.add == s.add) {
                                        groom_steps.push(s);
                                    }
                                }
                                active
                            } else {
                                false
                            };
                            if is_player {
                                let bare_is_meant = stay_bare::chosen_bare() && !stay_bare::stripping(now);
                                drop_restore_when_bare_is_meant(slot, bare_is_meant, now);
                                stay_bare::note_worn(wardrobe_naked::has_any_garment_piece(&cur_worn), now);
                            }
                            // She left a wash: what the game puts on comes off, and nothing of before goes back on.
                            if is_player
                                && stay_bare::stripping(now)
                                && !our_menu_open
                                && !in_wardrobe
                                && !wardrobe_exiting
                                && !cur_in_clothing_store
                            {
                                reset_shower_outfit_guard(false);
                                for s in stay_bare::strip_steps(&cur_worn) {
                                    if !groom_steps.iter().any(|g| g.item == s.item && g.add == s.add) {
                                        groom_steps.push(s);
                                    }
                                }
                            }
                            if is_player
                                && !in_wardrobe
                                && !wardrobe_exiting
                                && !cur_in_clothing_store
                                && !wardrobe_naked::is_committed_naked()
                                && !stripped
                                && !stay_bare::stripping(now)
                                && has_active_shower_outfit_restore(slot, now)
                            {
                                let shower_steps =
                                    take_post_shower_outfit_restore_steps(slot, &cur_worn, now);
                                for s in shower_steps {
                                    if !groom_steps.iter().any(|g| g.item == s.item && g.add == s.add) {
                                        groom_steps.push(s);
                                    }
                                }
                            }
                            if check_underwear && !stripped {
                                underwear::extend_steps(slot, row.ped, &cur_worn, is_player, now, &mut groom_steps);
                            }
                            (
                                st_chg,
                                bh_chg,
                                groom_steps,
                                post_sync,
                                persist_active,
                                acc_reload_active,
                                false,
                            )
                        }
                    } else {
                        (false, false, Vec::new(), false, false, false, next.in_native_shower)
                    };
                let groom_restored = !groom_restore_steps.is_empty();

                // Periodic live persistence & stream-retry check: if Wardrobe exit, an outfit
                // change, or Naked toggle stripped our selected pubic/armpit hair (or an item def
                // wasn't loaded on the first attempt), re-sync automatically without touching
                // unrelated skin/head pieces.
                let mut hair_drift_reapply = false;
                let has_explicit_hair_style = !matches!(
                    want_details.pubic_hair_style,
                    body_core::PubicHairStyle::Default
                ) || !matches!(
                    want_details.armpit_hair_style,
                    body_core::ArmpitHairStyle::Default
                );
                if allow_bg_persist
                    && bg_composer_ready
                    && !currently_in_native_shower
                    && !hair_changed
                    && (next.hair_pending_stream || has_explicit_hair_style)
                {
                    let check_interval = if next.hair_retry_count >= 3 { 1500 } else { 500 };
                    if now.saturating_sub(next.hair_last_check_ms) >= check_interval {
                        next.hair_last_check_ms = now;
                        if let Some((needs_reapply, outfit_sig)) =
                            wardrobe_naked::body_hair_drift_check(row.ped, slot, want_details)
                        {
                            if !needs_reapply {
                                next.hair_pending_stream = false;
                                next.hair_retry_count = 0;
                                next.hair_outfit_sig = outfit_sig;
                            } else {
                                if outfit_sig != next.hair_outfit_sig {
                                    next.hair_outfit_sig = outfit_sig;
                                    next.hair_retry_count = 0;
                                }
                                let max_retries = if next.hair_pending_stream { 20 } else { 6 };
                                if next.hair_retry_count < max_retries {
                                    hair_drift_reapply = true;
                                }
                            }
                        }
                    }
                }

                let live_edit_needed =
                    allow_live_edit && (tier_changed || skin_changed || hair_changed || app_changed);
                let persist_needed =
                    allow_bg_persist && (bodyhair_persist || skintone_changed || hair_drift_reapply || groom_restored);
                let mut composer_submitted_this_tick = false;

                if live_edit_needed || persist_needed {
                    let need_skin_refresh = allow_live_edit && (tier_changed || skin_changed);
                    let need_hair_refresh = (allow_live_edit && hair_changed) || bodyhair_persist;
                    let need_app_refresh = allow_live_edit && app_changed;
                    // Join a cached face to a pending player refresh only. Keep all
                    // preview, exit, explicit edit and native shop gates intact.
                    let restore_player_face = is_player && persist_needed && !live_edit_needed
                        && !in_wardrobe && !wardrobe_exiting && !currently_in_native_shower
                        && !cur_in_clothing_store && !cur_in_salon && !cur_in_tattoo_parlor
                        && !on_body_tab && !wardrobe_naked::is_committed_naked();
                    match wardrobe_naked::sync_body_details_on_ped(
                        row.ped,
                        slot,
                        want_details,
                        need_skin_refresh,
                        need_hair_refresh,
                        need_app_refresh,
                        if skintone_changed { want_skintone } else { None },
                        &groom_restore_steps,
                        restore_player_face,
                    ) {
                        Ok(wardrobe_naked::BodyDetailsSync::Applied) => {
                            composer_submitted_this_tick = true;
                            next.last_composer_submit_ms = now;
                            tracing::info!(
                                "vi_body [composer]: slot={} ped={:#x} player={is_player} tier={}->{} skin_chg={need_skin_refresh} hair_chg={need_hair_refresh} hair_reapply={hair_drift_reapply} app_chg={need_app_refresh} skintone_chg={skintone_changed} groom_steps={} Ok",
                                slot.display_name(),
                                row.ped,
                                next.tier,
                                want_tier,
                                groom_restore_steps.len(),
                            );
                            if live_edit_needed {
                                next.tier = want_tier;
                                next.details_bits = want_bits;
                                next.dyn_tan_bits = want_dyn_tan;
                                next.facepaint_bits = want_fp_bits;
                                next.appearance_bits = want_app_bits;
                            }
                            if skintone_changed {
                                next.last_skintone_sync_ms = now;
                            }
                            if bodyhair_persist {
                                next.last_bodyhair_sync_ms = now;
                            }
                            if groom_restored {
                                next.last_groom_sync_ms = now;
                            }
                            if post_wardrobe_sync_active {
                                hair_makeup::mark_post_wardrobe_sync_attempted(slot, now);
                                next.persist_mods_initial_synced = true;
                            }
                            if persistent_mods_active {
                                next.persist_mods_retry_count =
                                    next.persist_mods_retry_count.saturating_add(1);
                            }
                            if acc_reload_restore_active {
                                accessory_guard::mark_post_reload_restore_attempted(now);
                            }
                            next.hair_pending_stream = false;
                            next.hair_last_check_ms = now;
                            if hair_drift_reapply {
                                next.hair_retry_count = next.hair_retry_count.saturating_add(1);
                            } else {
                                next.hair_retry_count = 0;
                            }
                        }
                        Ok(wardrobe_naked::BodyDetailsSync::UpToDate) => {
                            if live_edit_needed && !need_skin_refresh && !need_app_refresh && !skintone_changed && !bodyhair_persist {
                                next.details_bits = want_bits;
                                next.dyn_tan_bits = want_dyn_tan;
                                next.facepaint_bits = want_fp_bits;
                                next.appearance_bits = want_app_bits;
                            }
                            next.hair_pending_stream = false;
                            next.hair_last_check_ms = now;
                            next.hair_retry_count = 0;
                        }
                        Ok(wardrobe_naked::BodyDetailsSync::PendingStream) => {
                            composer_submitted_this_tick = true;
                            next.last_composer_submit_ms = now;
                            if live_edit_needed {
                                if need_skin_refresh || need_app_refresh {
                                    next.tier = want_tier;
                                }
                                next.details_bits = want_bits;
                                next.dyn_tan_bits = want_dyn_tan;
                                next.facepaint_bits = want_fp_bits;
                                next.appearance_bits = want_app_bits;
                            }
                            if skintone_changed {
                                next.last_skintone_sync_ms = now;
                            }
                            if groom_restored {
                                next.last_groom_sync_ms = now;
                            }
                            if post_wardrobe_sync_active {
                                hair_makeup::mark_post_wardrobe_sync_attempted(slot, now);
                                next.persist_mods_initial_synced = true;
                            }
                            if persistent_mods_active {
                                next.persist_mods_retry_count =
                                    next.persist_mods_retry_count.saturating_add(1);
                            }
                            if acc_reload_restore_active {
                                accessory_guard::mark_post_reload_restore_attempted(now);
                            }
                            next.hair_pending_stream = true;
                            next.hair_last_check_ms = now;
                            next.hair_retry_count = next.hair_retry_count.saturating_add(1);
                        }
                        Err(_) => {}
                    }
                }

                // Persistent Character Mix & Match sync (Face / Hair / Body) across Wardrobe
                // outfit switches, Wardrobe exit -> player ped handoff, and full save reloads.
                // Runs strictly under `allow_bg_persist` and NEVER on the same tick / within 450ms
                // of `sync_body_details_on_ped` so two async `put_pieces_atomic` requests never
                // race and overwrite each other from stale `worn(ped)` snapshots!
                let composer_settled_for_mix = !composer_submitted_this_tick
                    && now.saturating_sub(next.last_composer_submit_ms) >= 450;
                let mix_due = composer_settled_for_mix
                    && (now.saturating_sub(next.last_mix_sync_ms) >= 650
                        || (last_native_req > next.last_mix_sync_ms && native_req_settled));
                if allow_bg_persist
                    && (is_player || !currently_in_native_shower)
                    && state::is_enabled()
                    && !on_body_tab
                    && !cur_in_salon
                    && !cur_in_tattoo_parlor
                    && !char_mix::has_pending_mix_apply(now)
                    && mix_due
                    && (!char_mix::persisted_mix(slot).is_empty()
                        || (is_player && char_mix::has_pending_stock_restore(slot)))
                {
                    let mix_worn = wardrobe_naked::worn_pieces(row.ped);
                    let mix_in_shower = is_player
                        && !in_wardrobe
                        && !wardrobe_exiting
                        && !wardrobe_naked::is_committed_naked()
                        && !obody_naked::is_stripped(row.ped)
                        && !tattoo_topless::undressed(row.ped)
                        && !mix_worn.is_empty()
                        && !underwear::bare_by_choice(slot, &mix_worn)
                        && !stay_bare::chosen_bare()
                        && !wardrobe_naked::wears_towel(&mix_worn)
                        && !wardrobe_naked::has_any_garment_piece(&mix_worn)
                        && !is_undressed_by_load(true, next.in_native_shower, underwear::since_load(now), was_dressed(slot));
                    if mix_in_shower && !next.in_native_shower {
                        begin_shower_outfit_guard(slot);
                        next.in_native_shower = true;
                    }
                    // Without clothes this is a shower, or the player undressed at a wardrobe. Either way the game
                    // may have put its own stored look on, with the lead's own head.
                    let bare = mix_in_shower || currently_in_native_shower;
                    let lost = is_player && char_mix::has_lost_face(slot, &mix_worn);
                    if !lost && !next.look_was_reset {
                        next.face_tries = 0;
                    }
                    let since_native = now.saturating_sub(last_native_req);
                    if is_player && !lost && next.look_was_reset {
                        next.look_was_reset = false;
                        next.last_mix_sync_ms = now;
                        let steps =
                            hair_makeup::build_persistent_body_mods_restore_steps(slot, &mix_worn, cur_in_clothing_store, false, true);
                        if !steps.is_empty() {
                            let done = wardrobe_naked::apply_pieces_locked(row.ped, &steps);
                            next.face_tries = next.face_tries.saturating_add(1);
                            next.look_was_reset = done.is_err() && next.face_tries < 10;
                            next.last_composer_submit_ms = now;
                            tracing::info!("vi_body [char_mix/persist]: hair and make-up back on {} after the face, {} steps, {done:?}", slot.display_name(), steps.len());
                        }
                    } else if !may_put_face_on(bare, lost, next.face_tries, since_native) {
                        next.last_mix_sync_ms = now;
                    } else {
                        match char_mix::ensure_persisted_mix_on_ped(
                            slot, row.ped, &mix_worn, now, is_player, bare,
                        ) {
                            Ok(applied) => {
                                next.last_mix_sync_ms = now;
                                if applied > 0 {
                                    next.last_composer_submit_ms = now;
                                    if lost {
                                        next.face_tries = next.face_tries.saturating_add(1);
                                        next.look_was_reset = true;
                                    }
                                }
                            }
                            Err(()) => {
                                // Still streaming source character pack — recheck in ~250ms.
                                next.last_mix_sync_ms = now.saturating_sub(400);
                            }
                        }
                    }
                }
            }

            if prev.is_none() || next != prev_st {
                if let Ok(mut m) = applied_map.lock() {
                    m.insert(key, next);
                }
            }
        }
        if let Ok(mut m) = applied_map.lock() {
            m.retain(|k, _| live_keys.contains(k));
        }
        state::retain_live_npc_overrides(&live_keys);
        if player.is_some() {
            cloth_marks::aim(player, in_jackets);
        }
        let layered: Vec<usize> = physics_skels.iter().filter(|(_, room)| room.layered).map(|(skel, _)| *skel).collect();
        let _bones = cost::time(cost::Work::Bones);
        bones::refresh_tracked_skeletons(&bone_entries, &layered, &refit_cfg);
        jiggle::refresh(&physics_skels);
        face_bones::refresh(&shaped_faces);
        face_lips::refresh_tracked_faces(&face_entries);
    }
}

/// Entry point invoked automatically by `xinput1_4.dll` right before the game's `mainCRTStartup`.
#[unsafe(no_mangle)]
pub extern "C" fn bbc_mod_init(base: usize, tls_index: u32) {
    INIT_ONCE.call_once(|| {
        init_logging();
        rva::BASE.store(base, Ordering::Release);
        rva::TLS_INDEX.store(tls_index, Ordering::Release);
        let root = state::init();
        tan::init(&root);
        hair_makeup::init_persistent_body_mods();
        char_mix::init_persistent_char_mix();
        let has_sdk = sdk::init();

        sdk::host_log(&format!(
            "{} v{} initializing (base={base:#x}, tls={tls_index}, sdk={has_sdk}, store={})",
            if ALONE { "RaceMenu, standalone, from VI Body Studio" } else { "VI Body Studio" },
            env!("CARGO_PKG_VERSION"),
            root.display()
        ));

        morphs::install(base);
        body_details::install(base);
        bones::install(base);
        face_lips::install(base);
        // Alone, the game's own wardrobe and its camera are left as they are.
        if !ALONE {
            wardrobe_cam::install(base);
            obody_target::install(base);
        }
        wardrobe_studio::install(base);
        wardrobe_naked::install_stream_hook(base);
        obody_naked::install(base);
        obody_ui::install(base);
        accessory_guard::install(base);
        live_preview::install(base);
        saved_look::install(base);
        layers::install(base);
        mod_settings::register_all();
        // Registration replays saved switches synchronously, before any ped can spawn.
        morphs::update_desired_tiers();
        body_details::update_desired_details();

        match unsafe {
            detour::detour_or_chain(
                base + rva::RVA_SCR_UPDATE_ALL,
                rva::ENTRY_SCR_UPDATE_ALL,
                &[],
                hook_scr_update_all as *const () as usize,
                &ORIG_SCR_UPDATE_ALL,
            )
        } {
            Ok(mode) => {
                tracing::info!("vi_body: scrThread::UpdateAll tick hook placed ({mode})");
                workout::start(base);
            }
            Err(e) => tracing::warn!("vi_body: scrThread::UpdateAll hook failed: {e}"),
        }

        if ALONE {
            tracing::info!("vi_body: initialized cleanly, for RaceMenu on its own");
        } else {
            tracing::info!("vi_body: initialized cleanly (Wardrobe 'Body Studio' tab + Pause Menu > Mod Settings)");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::{
        ArmpitHairStyle, EyeColor, HairColorChoice, PubicHairStyle, TanlinesStyle,
    };

    fn fresh_ped_state() -> AppliedPedState {
        AppliedPedState {
            applied_gen: u64::MAX,
            morphed: false,
            tier: u32::MAX,
            details_bits: u64::MAX,
            facepaint_bits: u32::MAX,
            appearance_bits: u32::MAX,
            first_seen_ms: 1000,
            last_skintone_sync_ms: 0,
            last_bodyhair_sync_ms: 0,
            last_groom_sync_ms: 0,
            last_mix_sync_ms: 0,
            last_composer_submit_ms: 0,
            hair_pending_stream: false,
            hair_last_check_ms: 0,
            hair_outfit_sig: 0,
            hair_retry_count: 0,
            persist_mods_outfit_sig: 0,
            persist_mods_drift_sig: 0,
            persist_mods_retry_count: 0,
            persist_mods_initial_synced: false,
            in_native_shower: false,
            reload_settled_logged: false,
            face_tries: 0,
            look_was_reset: false,
            dyn_tan_bits: u64::MAX,
        }
    }

    #[test]
    fn a_lead_without_clothes_gets_only_a_lost_face_back() {
        assert!(may_put_face_on(false, false, 9, 0), "dressed: as always");
        assert!(may_put_face_on(true, true, 0, 1_000));
        assert!(!may_put_face_on(true, false, 0, 5_000), "the face is there");
        assert!(!may_put_face_on(true, true, 0, 900), "the game is still at it");
        assert!(!may_put_face_on(true, true, 5, 5_000));
    }

    #[test]
    fn stock_skips_untouched_peds_and_retries_restoration_until_ready() {
        let mut st = fresh_ped_state();
        let mut preset = BodyPreset::stock("Jason", body_core::BodyGender::Male);
        preset.set_morph("gcmusclechest", 0.9);
        let skip = || panic!("unexpected native restore");
        st.sync_shape(1, None, |_| unreachable!(), skip);
        st.sync_shape(2, Some(&preset), |_| (true, false), skip);
        assert!(st.morphed);
        st.sync_shape(2, Some(&preset), |_| (true, true), skip);
        assert_eq!(st.applied_gen, 2);
        st.sync_shape(2, Some(&preset), |_| panic!("duplicate write"), skip);
        st.sync_shape(3, None, |_| unreachable!(), || false);
        assert!(st.morphed);
        st.sync_shape(3, None, |_| unreachable!(), || true);
        assert!(!st.morphed);
        st.sync_shape(4, None, |_| unreachable!(), skip);
    }

    #[test]
    fn first_seen_ped_with_render_overrides_does_not_trigger_composer() {
        let mut st = fresh_ped_state();
        let mut details = BodyDetails::default();
        details.cellulite = 0.5;
        details.tanlines_style = TanlinesStyle::Bikini;
        details.tanlines = 0.8;
        details.eye_color = EyeColor::Hazel;
        details.eyebrow_color = HairColorChoice::JetBlack;

        let d1 = evaluate_ped_composer_delta(&mut st, morphs::TIER_MAX_MUSCLE, details, false);
        assert_eq!(
            d1,
            PedComposerDelta {
                tier_changed: false,
                skin_changed: false,
                hair_changed: false,
                app_changed: false,
            }
        );
        assert_eq!(st.tier, morphs::TIER_MAX_MUSCLE);

        // Live edit of tier, overlay, or eye color still triggers composer immediately.
        let d2 = evaluate_ped_composer_delta(&mut st, morphs::TIER_ATHLETIC, details, false);
        assert!(d2.tier_changed);
        assert!(!d2.skin_changed);
        assert!(!d2.hair_changed);
        assert!(!d2.app_changed);

        st.tier = morphs::TIER_ATHLETIC;
        let mut edited = details;
        edited.eye_color = EyeColor::EmeraldGreen;
        let d3 = evaluate_ped_composer_delta(&mut st, morphs::TIER_ATHLETIC, edited, false);
        assert!(!d3.tier_changed);
        assert!(!d3.skin_changed);
        assert!(!d3.hair_changed);
        assert!(d3.app_changed);
    }

    #[test]
    fn first_seen_ped_keeps_piece_body_hair_pending_until_synced() {
        let mut st = fresh_ped_state();
        let mut details = BodyDetails::default();
        details.pubic_hair_style = PubicHairStyle::Natural;
        details.chest_hair_removed = true;
        details.eye_color = EyeColor::AmberHoney;

        // Tick 1 in freeroam (before ped_settled): only hair_changed is true.
        let d1 = evaluate_ped_composer_delta(&mut st, morphs::TIER_MAX_MUSCLE, details, false);
        assert_eq!(
            d1,
            PedComposerDelta {
                tier_changed: false,
                skin_changed: false,
                hair_changed: true,
                app_changed: false,
            }
        );

        // Tick 2 (still before allow_composer ran): hair_changed MUST stay true!
        let d2 = evaluate_ped_composer_delta(&mut st, morphs::TIER_MAX_MUSCLE, details, false);
        assert_eq!(
            d2,
            PedComposerDelta {
                tier_changed: false,
                skin_changed: false,
                hair_changed: true,
                app_changed: false,
            }
        );

        // After sync succeeds and updates tracked bits, delta clears cleanly.
        st.details_bits = details.pack_u64();
        st.facepaint_bits = details.pack_facepaint_u32();
        st.appearance_bits = details.pack_appearance_u32();
        let d3 = evaluate_ped_composer_delta(&mut st, morphs::TIER_MAX_MUSCLE, details, false);
        assert_eq!(
            d3,
            PedComposerDelta {
                tier_changed: false,
                skin_changed: false,
                hair_changed: false,
                app_changed: false,
            }
        );

        // Live edit of armpit hair triggers hair_changed.
        let mut edited = details;
        edited.armpit_hair_style = ArmpitHairStyle::Regular;
        let d4 = evaluate_ped_composer_delta(&mut st, morphs::TIER_MAX_MUSCLE, edited, false);
        assert!(d4.hair_changed);
        assert!(!d4.skin_changed);
        assert!(!d4.app_changed);

        // Inside Safehouse Wardrobe, a freshly spawned preview ped seeds ALL fields (including
        // body hair) so merely tabbing past Body Studio without editing fires ZERO composer calls.
        let mut wst = fresh_ped_state();
        let wd1 = evaluate_ped_composer_delta(&mut wst, morphs::TIER_MAX_MUSCLE, details, true);
        assert_eq!(
            wd1,
            PedComposerDelta {
                tier_changed: false,
                skin_changed: false,
                hair_changed: false,
                app_changed: false,
            }
        );
        // Active live edit on Body Studio tab STILL fires immediately.
        let wd2 = evaluate_ped_composer_delta(&mut wst, morphs::TIER_MAX_MUSCLE, edited, true);
        assert!(wd2.hair_changed);
    }

    #[test]
    fn composer_gates_protect_wardrobe_save_and_allow_body_slot_persistence() {
        // Live slider/render refreshes stay OFF on native Safehouse Wardrobe tabs.
        assert!(!should_allow_live_edit_composer(true, false, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(!should_allow_live_edit_composer(true, false, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(!should_allow_live_edit_composer(true, false, false, false, Some(CharacterSlot::Jason), CharacterSlot::Lucia, true, true));

        // On Body Studio tab: live edits apply ONLY to onscreen Wardrobe preview clone ped
        // (`is_player == false`) — NEVER `player_ped` (`is_player == true`), keeping Save Outfit pristine!
        assert!(!should_allow_live_edit_composer(true, false, true, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(should_allow_live_edit_composer(true, false, true, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, false));
        assert!(!should_allow_live_edit_composer(true, false, true, false, Some(CharacterSlot::Jason), CharacterSlot::Lucia, true, true));

        // While Wardrobe exit is settling (`wardrobe_exiting == true`): ZERO composer calls on ANY ped!
        assert!(!should_allow_live_edit_composer(false, true, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(!should_allow_live_edit_composer(false, true, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(!should_allow_body_slot_persist(false, true, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));
        assert!(!should_allow_body_slot_persist(false, true, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));

        // Freeroam / New Game / settled Wardrobe exit: settled `player_ped` and real companion peds
        // (`slot != player_slot`) stay synced, while stray same-protagonist preview clones are never touched.
        assert!(!should_allow_live_edit_composer(false, false, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, false));
        assert!(should_allow_live_edit_composer(false, false, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(!should_allow_live_edit_composer(false, false, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true));
        assert!(should_allow_live_edit_composer(false, false, false, false, Some(CharacterSlot::Lucia), CharacterSlot::Jason, true, true));
        assert!(!should_allow_live_edit_composer(false, false, false, false, Some(CharacterSlot::Lucia), CharacterSlot::Jason, false, true));

        // Strictly IsBodySlot == 1 persistence (SkinTone / BodyHair / Wardrobe Grooming Guard):
        // Inside Wardrobe: preview ped ONLY (`is_player == false`), NEVER `player_ped` (`is_player == true`),
        // and never companion peds. Outside Wardrobe (after exit settled): `player_ped` + real companions only.
        assert!(!should_allow_body_slot_persist(true, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, false));
        assert!(!should_allow_body_slot_persist(true, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));
        assert!(!should_allow_body_slot_persist(true, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, false));
        assert!(should_allow_body_slot_persist(true, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));
        assert!(!should_allow_body_slot_persist(true, false, false, Some(CharacterSlot::Jason), CharacterSlot::Lucia, true, true, true));
        assert!(should_allow_body_slot_persist(false, false, true, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));
        assert!(!should_allow_body_slot_persist(false, false, false, Some(CharacterSlot::Jason), CharacterSlot::Jason, true, true, true));
        assert!(should_allow_body_slot_persist(false, false, false, Some(CharacterSlot::Lucia), CharacterSlot::Jason, true, true, true));
    }

    #[test]
    fn lucia_beside_jason_is_treated_as_herself() {
        let at = |x| rva::Vec3 { x, y: 0.0, z: 0.0 };
        let lucias = || [(1, at(400.0)), (2, at(3.0))].into_iter();
        assert_eq!(companion_of(Some(CharacterSlot::Jason), at(0.0), lucias()), Some(2), "the near one, not a spare copy");
        assert_eq!(companion_of(Some(CharacterSlot::Lucia), at(0.0), lucias()), None, "played: nothing changes");
        assert_eq!(companion_of(None, at(0.0), lucias()), None, "nobody we know is played");
    }

    #[test]
    fn wardrobe_exit_settle_waits_for_shop_menu_preview_despawn_and_cooldown() {
        // Active Wardrobe or unlocked state -> not settling.
        assert!(!is_wardrobe_exit_settling(true, true, true, true, 1000, 1000, 1050));
        assert!(!is_wardrobe_exit_settling(false, false, false, false, 1000, 1000, 1050));

        // Still settling while SHOP_MENU UIApp is active OR preview ped is alive.
        assert!(is_wardrobe_exit_settling(false, true, true, false, 1000, 500, 5000));
        assert!(is_wardrobe_exit_settling(false, true, false, true, 1000, 500, 5000));

        // Still settling within 1500 ms after last Wardrobe/preview activity.
        assert!(is_wardrobe_exit_settling(false, true, false, false, 2000, 500, 3499));
        // Still settling within 600 ms after last native REQ_APPLY.
        assert!(is_wardrobe_exit_settling(false, true, false, false, 1000, 3000, 3599));
        // Releases cleanly once SHOP_MENU closed, preview ped despawned, >=1500ms & >=600ms elapsed.
        assert!(!is_wardrobe_exit_settling(false, true, false, false, 2000, 2900, 3500));
    }

    #[test]
    fn a_look_without_clothes_put_on_after_a_load_is_no_shower() {
        assert!(is_undressed_by_load(true, false, Some(14_000), true));
        assert!(!is_undressed_by_load(true, false, Some(14_000), false), "saved without clothes");
        assert!(!is_undressed_by_load(true, false, Some(60_000), true), "a shower");
        assert!(!is_undressed_by_load(true, false, None, true));
        assert!(!is_undressed_by_load(false, false, Some(14_000), true));
        assert!(!is_undressed_by_load(true, true, Some(14_000), true), "in the shower already");
    }

    #[test]
    fn leaving_the_shower_in_a_towel_puts_no_clothes_over_it() {
        let shirt = wardrobe_naked::WornPiece { slot: 0xB717_4333, item: 7, variant: 0 };
        let towel = wardrobe_naked::WornPiece { slot: 0x93D8_D754, item: 0xAFFE_B862, variant: 0 };
        let hair = wardrobe_naked::WornPiece { slot: 0x0BAD_F00D, item: 9, variant: 0 };
        assert!(wardrobe_naked::wears_towel(&[hair, towel]) && !wardrobe_naked::wears_towel(&[hair, shirt]));
        let slot = CharacterSlot::Jason;
        record_clothed_outfit_for_shower(slot, &[hair, shirt]);
        begin_shower_outfit_guard(slot);
        arm_post_shower_outfit_restore(slot, 1_000);
        assert!(has_active_shower_outfit_restore(slot, 1_001));
        assert!(take_post_shower_outfit_restore_steps(slot, &[hair, towel], 1_002).is_empty());
        assert!(!has_active_shower_outfit_restore(slot, 1_003), "nor later");
        reset_shower_outfit_guard(true);
    }

    #[test]
    fn bare_until_the_towel_goes_on_puts_no_clothes_back() {
        let shirt = wardrobe_naked::WornPiece { slot: 0xB717_4333, item: 7, variant: 0 };
        let hair = wardrobe_naked::WornPiece { slot: 0x0BAD_F00D, item: 9, variant: 0 };
        let slot = CharacterSlot::Jason;
        record_clothed_outfit_for_shower(slot, &[hair, shirt]);
        begin_shower_outfit_guard(slot);
        arm_post_shower_outfit_restore(slot, 1_000);
        drop_restore_when_bare_is_meant(slot, false, 1_001);
        assert!(has_active_shower_outfit_restore(slot, 1_001), "nobody said so: as before");
        drop_restore_when_bare_is_meant(slot, true, 1_002);
        assert!(!has_active_shower_outfit_restore(slot, 1_003));
        reset_shower_outfit_guard(true);
    }

    #[test]
    fn shower_outfit_restore_replaces_default_fallback_with_exact_pre_shower_clothes() {
        let pre_shower = vec![
            wardrobe_naked::WornPiece {
                item: 0x191C_995C,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0x768B_C00A, // Undies (bikini bottom)
            },
            wardrobe_naked::WornPiece {
                item: 0x662D_9BF7,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0xA997_270C, // Bras (bikini top)
            },
            wardrobe_naked::WornPiece {
                item: 0xDC09_F658,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0xD7C6_BADD, // Shoes
            },
        ];
        // After shower, the game fell back to Default Lucia Outfit (t-shirt + pants + default shoes)
        // and washed off makeup (no makeup worn).
        let after_shower_default = vec![
            wardrobe_naked::WornPiece {
                item: 0xAAAA_0001,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0xB717_4333, // T-shirt
            },
            wardrobe_naked::WornPiece {
                item: 0xAAAA_0002,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0x1D4C_528A, // Pants
            },
            wardrobe_naked::WornPiece {
                item: 0xAAAA_0003,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0xD7C6_BADD, // Default sneakers
            },
            wardrobe_naked::WornPiece {
                item: 0xBBBB_0001,
                variant: wardrobe_naked::BASE_VARIANT,
                slot: 0x864B_03AE, // Hair (must NOT be touched)
            },
        ];

        let steps = build_shower_outfit_restore_steps_inner(&pre_shower, &after_shower_default, |_| true);
        assert!(steps.iter().any(|s| s.item == 0xAAAA_0001 && !s.add));
        assert!(steps.iter().any(|s| s.item == 0xAAAA_0002 && !s.add));
        assert!(steps.iter().any(|s| s.item == 0xAAAA_0003 && !s.add));
        assert!(steps.iter().any(|s| s.item == 0x191C_995C && s.add));
        assert!(steps.iter().any(|s| s.item == 0x662D_9BF7 && s.add));
        assert!(steps.iter().any(|s| s.item == 0xDC09_F658 && s.add));
        assert!(!steps.iter().any(|s| s.item == 0xBBBB_0001));

        // Once pre-shower clothes are worn, restore is a clean no-op.
        assert!(build_shower_outfit_restore_steps_inner(&pre_shower, &pre_shower, |_| true).is_empty());

        // Color/swatch variant drift on the same item hash also restores cleanly.
        let pre_with_swatch = vec![wardrobe_naked::WornPiece {
            item: 0x3009_898D,
            variant: 0x1E2F_0834,
            slot: 0xD7C6_BADD,
        }];
        let cur_wrong_swatch = vec![wardrobe_naked::WornPiece {
            item: 0x3009_898D,
            variant: wardrobe_naked::BASE_VARIANT,
            slot: 0xD7C6_BADD,
        }];
        let swatch_steps =
            build_shower_outfit_restore_steps_inner(&pre_with_swatch, &cur_wrong_swatch, |_| true);
        assert!(swatch_steps.iter().any(|s| s.item == 0x3009_898D && !s.add));
        assert!(swatch_steps
            .iter()
            .any(|s| s.item == 0x3009_898D && s.variant == 0x1E2F_0834 && s.add));
    }

    #[test]
    fn steps_signature_changes_when_new_wipe_occurs() {
        let s1 = vec![wardrobe_naked::Step {
            item: 0x871D_1C92,
            variant: wardrobe_naked::BASE_VARIANT,
            add: true,
        }];
        let s2 = vec![
            wardrobe_naked::Step {
                item: 0x871D_1C92,
                variant: wardrobe_naked::BASE_VARIANT,
                add: true,
            },
            wardrobe_naked::Step {
                item: 0x213E_2D8D,
                variant: wardrobe_naked::BASE_VARIANT,
                add: true,
            },
        ];
        assert_ne!(steps_signature(&s1), 0);
        assert_ne!(steps_signature(&s1), steps_signature(&s2));
    }
}
