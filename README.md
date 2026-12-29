# Immersive Bodies

CBBE bodies for the story mode of **Leonida**, with breasts that have weight, rest on her arms and get pressed in by a tight top.
A changed version of [VICBBE](https://github.com/Fkuloff/VICBBE) 1.5.3 by fxceless.

> **This is vibecoded.** All of the changes were written by Claude (Anthropic's AI). MasterRoshiHehe decided what they should do
> and tried them in the game. No human has reviewed them line by line.

> **Not affiliated with the rightful copyright owners.** Unofficial, free fan project. The names and content of Leonida belong
> to their owners, who reserve all rights to them. No game files are included. Offline story mode only.

**Contains nudity.** fxceless does not make or support this version, so please don't report its problems there.

## What it adds to VICBBE

- **Runs on VISE**, without the BBC Mods loader, and next to Leonida Outfitters.
- **Body physics**: bounce, weight, sag and settling for breasts and butt, each with its own slider. Her hands push them.
- **Soft breasts** (off until you turn it on): a firm ball in soft flesh. They rest on crossed arms, give way to a hand,
  move inside her clothes and keep their size.
- **Tops press in**: a tight top dents the skin and lets it bulge at the edge. A smaller top does it more.
- **Workout body**: Lucia and Jason grow from their default body towards a muscular and a heavy preset, by the strength and weight the game
  itself keeps, and her skin gets the muscle detail that fits. Off until you turn it on.
- **Underwear**: hide what the game puts on by itself, or choose what is worn below every outfit.
- **Outfits stay as saved**: no hoodie or trousers in empty slots, and masks and bare looks stay.
- **BodySlide presets**: put the `.xml` in `mods\body_studio\presets` and it becomes a preset.
- **More room in clothes** for big muscles and round chests, and fewer holes in her skin under open tops.
- Tan lines that follow the sun (off by default).

Everything VICBBE does itself is described in [its own page](docs/VICBBE-README.md). The parts about BBC Mods and the pause menu do not apply here.

## You need

| What | Version |
|---|---|
| Leonida, Xbox Series version, running on PC through a runtime | **1.0.2.1** |
| [VISE](https://github.com/letilav0/VISE) | **1.0.0** or **1.2.0** |
| For soft breasts and tops that press in: [Python](https://www.python.org/downloads/) with numpy, and [vicerpf](https://github.com/0x000NULL/vicerpf) | tried with Python 3.10 and vicerpf **0.12.0** |

Optional: [Open RaceMenu Port](https://github.com/MasterRoshiHehe/Open-RaceMenu-Port) **0.22.5** (character editor and outfit menu),
[Immersive Clothing](https://github.com/MasterRoshiHehe/Immersive-Clothing) **0.3.10** (keeps clothes out of her body), Leonida Outfitters.

**Not together with** BBC Mods, the original `vi_body.dll` or Modmee Character Editor. They change the same body.

## Install

1. Close the game and back up your save.
2. Download the zip from this page's **Releases** and copy its `plugins` and `mods` folders into your VISE folder (the folder with
   `vise_core.dll` in it). Your own presets and settings stay.
3. Start the game and open the wardrobe in a safehouse. **BODY STUDIO** has the presets and all body sliders.

### Soft breasts and tops that press in

These need a finer copy of her body mesh. It is made from your own game files, so it can't be in the download.

1. Open a command window in `tools\body-mesh` of the zip.
2. Take the three files out of your game (`packs.rpf` is in the game's own folder):
   ```
   vicerpf extract "C:\path\to\the\game\packs.rpf" -r --names names.txt -p "*hand_fr1_000_nude_cull*" -o body
   ```
3. Make the new ones, with the path of the `mods` folder in your VISE folder:
   ```
   pip install numpy
   python make_body_files.py body "C:\path\to\your\VISE folder\mods"
   ```
4. Start the game. For soft breasts, raise **Soft Tissue** in BODY STUDIO, below Breast Weight.

Don't share the files this makes: they contain game data. Without them everything else works.

## Keys

**O**, or **LB + D-pad down**, opens a small menu anywhere in the world: body presets, workout body and underwear.

## Good to know

- Physics, soft breasts and pressed-in tops are for Lucia only.
- The race menu and outfit menu need [Open RaceMenu Port](https://github.com/MasterRoshiHehe/Open-RaceMenu-Port) as well. The size of a
  top is set in its outfit menu.
- Use the newest Immersive Clothing with it. The two work out together where cloth and skin meet; with an older one, skin shows through moving tops.
- Without a gym training mod the game's highest strength level is the full muscular preset. More Jacked's levels 5 to 10 are no longer read.
- The newest build (77) has run without errors, but what is new in it has not been judged in play yet.
- Back up `workout_progress.json` before you go to build 75 or newer: older builds can't read it afterwards.
- Known gaps: in the tightest tops with crossed arms a breast can lose up to 10 % of its size. Loose cloth can twitch. A faint line at her waist can show.
- Something wrong? Look in `logs\vi-body.log`. To remove the mod, delete `plugins\vi_body.asi` and `mods\stream\top_press`.

## Build

`cargo build --release -p vi-body --target x86_64-pc-windows-msvc`, then rename `vi_body.dll` to `vi_body.asi`. `cargo test` runs the tests.

## Credits

- **fxceless**: [VICBBE](https://github.com/Fkuloff/VICBBE), the mod this is built on (GPL-3.0-or-later).
- **Modmee**, by KLVS and the Z-ROX contributors: [Modmee Character Editor](https://github.com/Modmee/modmee-character-editor)
  (GPL-3.0-or-later). The bounce, the face shape sliders and the adults-only character tables come from it.
- **ACDevkit and the Kerosene contributors**, with Daniel210191 and codeApe-7: where the game keeps strength and weight, from
  [Kerosene](https://github.com/ACDevkit/Kerosene) (MIT, see [licences](licences/Kerosene-LICENSE.txt)).
- **0x000NULL**: vicerpf and its notes on the game's file formats (MIT). **JUNKYARD**: `part.py` (GPL-3).
- **letilav0**: VISE and its character list.
- **Claude** (Anthropic): co-author, wrote the changes.

GPL-3.0-or-later. See [LICENSE](LICENSE).
