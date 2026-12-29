//! Pubic hair that grows, for the Hair Growth mod (`scripts\hair_growth.luau`).
//!
//! That script counts the game days and keeps the stage in the story save. It writes the stage of each lead to its own
//! storage file, `scripts\.data\hair_growth.json`, as `pubic_lucia` and `pubic_jason`: 0 shaved, 1 light, 2 natural,
//! 3 full. While a stage is there it is shown in place of the preset's own style. Without the script, with its pubic
//! hair switched off, or while the body is being edited, the preset's own style counts.

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};

use body_core::{BodyDetails, CharacterSlot, PubicHairStyle};

/// `PubicHairStyle::to_u8` of Lucia and Jason, `NONE` while nothing grows.
static STAGES: [AtomicU8; 2] = [AtomicU8::new(NONE), AtomicU8::new(NONE)];
const NONE: u8 = u8::MAX;

fn stages(saved: &str) -> Option<[u8; 2]> {
    let v: serde_json::Value = serde_json::from_str(saved).ok()?;
    let stage = |key: &str| match v.get(key).and_then(serde_json::Value::as_f64) {
        Some(n) if n == 0.0 => PubicHairStyle::Shaved.to_u8(),
        Some(n) if n == 1.0 => PubicHairStyle::Light.to_u8(),
        Some(n) if n == 2.0 => PubicHairStyle::Natural.to_u8(),
        Some(n) if n == 3.0 => PubicHairStyle::FullBush.to_u8(),
        _ => NONE,
    };
    Some([stage("pubic_lucia"), stage("pubic_jason")])
}

/// Looks at the script's file. `game` is the folder that holds `mods` and `scripts`. Not for the game's own threads.
pub(crate) fn poll(game: &Path) {
    let scripts = game.join("scripts");
    // The file stays behind when the mod is taken out, so only a script that is there counts.
    let now = if scripts.join("hair_growth.luau").exists() {
        match std::fs::read_to_string(scripts.join(".data/hair_growth.json")) {
            // A file caught half written changes nothing: it is read again a second later.
            Ok(text) => match stages(&text) {
                Some(s) => s,
                None => return,
            },
            Err(_) => [NONE; 2],
        }
    } else {
        [NONE; 2]
    };
    for (i, stage) in now.into_iter().enumerate() {
        if STAGES[i].swap(stage, Ordering::AcqRel) != stage {
            let style = (stage != NONE).then(|| PubicHairStyle::from_u8(stage));
            tracing::info!("vi_body [hair growth]: {} pubic hair: {style:?}", ["Lucia", "Jason"][i]);
        }
    }
}

/// Puts the grown stage in the details that are about to be shown.
pub(crate) fn apply(slot: CharacterSlot, details: &mut BodyDetails) {
    let stage = match slot {
        CharacterSlot::Lucia => &STAGES[0],
        CharacterSlot::Jason => &STAGES[1],
        _ => return,
    };
    let stage = stage.load(Ordering::Acquire);
    if stage != NONE {
        details.pubic_hair_style = PubicHairStyle::from_u8(stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_come_from_the_scripts_file() {
        assert_eq!(stages(r#"{"on":true,"pubic_lucia":0,"pubic_jason":3}"#), Some([1, 4]));
        assert_eq!(stages(r#"{"pubic_lucia":2}"#), Some([3, NONE]));
        assert_eq!(stages(r#"{"pubic_lucia":7,"pubic_jason":"x"}"#), Some([NONE, NONE]));
        assert_eq!(stages("{}"), Some([NONE, NONE]));
        assert_eq!(stages(r#"{"pubic_luc"#), None);
    }

    #[test]
    fn a_lead_without_a_preset_packs_as_before() {
        let d = BodyDetails::default();
        assert_eq!((d.pack_u64(), d.pack_facepaint_u32(), d.pack_appearance_u32()), (0, 0, 0));
    }

    #[test]
    fn grows_only_while_the_script_is_there() {
        let game = std::env::temp_dir().join(format!("vi_body_hair_growth_{}", std::process::id()));
        std::fs::create_dir_all(game.join("scripts/.data")).unwrap();
        std::fs::write(game.join("scripts/.data/hair_growth.json"), r#"{"pubic_lucia":3}"#).unwrap();
        let shown = |slot| {
            let mut d = BodyDetails { pubic_hair_style: PubicHairStyle::Light, ..Default::default() };
            apply(slot, &mut d);
            d.pubic_hair_style
        };
        poll(&game);
        assert_eq!(shown(CharacterSlot::Lucia), PubicHairStyle::Light);
        std::fs::write(game.join("scripts/hair_growth.luau"), "").unwrap();
        poll(&game);
        assert_eq!(shown(CharacterSlot::Lucia), PubicHairStyle::FullBush);
        assert_eq!(shown(CharacterSlot::Jason), PubicHairStyle::Light);
        assert_eq!(shown(CharacterSlot::Mandy), PubicHairStyle::Light);
        std::fs::write(game.join("scripts/.data/hair_growth.json"), r#"{"pubic"#).unwrap();
        poll(&game);
        assert_eq!(shown(CharacterSlot::Lucia), PubicHairStyle::FullBush);
        std::fs::remove_file(game.join("scripts/hair_growth.luau")).unwrap();
        poll(&game);
        assert_eq!(shown(CharacterSlot::Lucia), PubicHairStyle::Light);
        std::fs::remove_dir_all(&game).unwrap();
    }
}
