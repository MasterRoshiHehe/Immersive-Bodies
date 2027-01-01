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
  move inside her clothes and keep their size. Sliders set how much they bounce in a top and above it.
- **Tops press in**: a tight top dents the skin and lets it bulge at the edge. A smaller top does it more.
- **Tattoo shop**: she wears only the lower underwear you chose there, or nothing, and gets her clothes back when she leaves.
- **Workout body**: Lucia and Jason grow from their default body towards a muscular and a heavy preset, by the strength and weight the game
  itself keeps, and her skin gets the muscle detail that fits. Off until you turn it on.
- **Underwear**: hide what the game puts on by itself, or choose what is worn below every outfit.
- **Stays while you play Jason**: Lucia keeps her shape and physics when she is beside him.
- **Trunk**: the wardrobe menu shows which saved outfits are in the trunk, and puts them in or takes them out.
- **Outfits stay as saved**: no hoodie or trousers in empty slots, and masks and bare looks stay.
- **BodySlide presets**: put the `.xml` in `mods\body_studio\presets` and it becomes a preset.
- **More room in clothes** for big muscles and round chests, and fewer holes in her skin under open tops.

Everything VICBBE does itself is described in [its own page](docs/VICBBE-README.md). The parts about BBC Mods and the pause menu do not apply here.

## You need

| What | Version |
|---|---|
| Leonida, Xbox Series version, running on PC through a runtime | **1.0.2.1** |
| [VISE](https://github.com/letilav0/VISE) | played on **1.0.0**, **1.2.0** and **1.2.1** |
| For soft breasts and tops that press in: [Python](https://www.python.org/downloads/) with numpy, and [vicerpf](https://github.com/0x000NULL/vicerpf) | tried with Python 3.10 and vicerpf **0.12.0** |

Optional: [Open RaceMenu Port](https://github.com/MasterRoshiHehe/Open-RaceMenu-Port) **0.23.0** (character editor and outfit menu),
[Immersive Clothing](https://github.com/MasterRoshiHehe/Immersive-Clothing) **0.3.78** (keeps clothes out of her body), Leonida Outfitters.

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
- Without [Immersive Gym Training](https://github.com/MasterRoshiHehe/Immersive-Gym-Training) the game's highest strength level is the full muscular preset. More Jacked's levels 5 to 10 are no longer read.
- Builds 82 to 90 (open jackets, the new meaning of **Bounce Inside Top**, underwear in the tattoo shop, towels, the trunk) run in the game without errors, but not everything in them is confirmed in play.
- Build 100 is not confirmed in play. Build 99 (bikinis), build 98 (Lucia keeps her body while Jason is played) and parts of builds 91 to 97 (bikinis, bath towel) are not confirmed in play yet.
- From build 90 on, use Open RaceMenu Port 0.23.0 or newer. With an older one the list of clothes stays empty.
- Don't quit or load a save while she is in the tattoo shop: her clothes might not come back.
- Back up `workout_progress.json` before you go to build 75 or newer: older builds can't read it afterwards.
- Known gaps: in the tightest tops with crossed arms a breast can lose up to 10 % of its size. A faint line at her waist can show.
- Something wrong? Look in `logs\vi-body.log`. To remove the mod, delete `plugins\vi_body.asi` and `mods\stream\top_press`.

## Bug report button (for testers)

A separate, optional download on the **Releases** page: `clip-report-tester-0.4.0.zip`. Copy its `plugins` folder into your VISE folder. In game, press
**Scroll Lock** when you see a bug and send the one file from `clip-reports\send-me\`. It holds a screenshot, what is worn, body
sliders, the settings and log ends of Immersive Bodies and Immersive Clothing, warnings from `vise.log`, and file sizes and checksums.
File paths, your Windows user name and computer name are removed from the text. Look at the screenshot before you send it: Discord or
Steam notes show in it. If your `ViceHook.ini` has `reload_key=145`, set it to `0` (145 is Scroll Lock).
Its source is in `tools\clip-report`.

## Build

`cargo build --release -p vi-body --target x86_64-pc-windows-msvc`, then rename `vi_body.dll` to `vi_body.asi`. `cargo test` runs the tests.

## Settings for mods by others

The version is the one it is played with. Others may work too. Close the game before you change an `.ini`.

| Mod | What happens | Settings |
|---|---|---|
| [Leonida Outfitters](https://github.com/SirReborn/leonida-outfitters) (2.3.3, version Immersive) | Its clothes can be worn on the new body. Where a costume takes her own torso or legs off, they stay off until it comes off. | In `WardrobeStudio.ini`: `no_filler=0` (Immersive Bodies keeps empty slots empty itself, and only for the character you play), `wear_anything=0` (it changes the same rule as the layers of our outfit menu) and `hide_body=1` |
| [OStimGTA](https://github.com/charleskleinman/OStimGTA) (5.8.0.1) | Both move her body, so only one of them should do the physics. | In `OStimGTA.ini`: `enableBodyPhysics=false` and `hairClothFix=0`. Body movement then comes from Immersive Bodies |
| Load Where Saved (1.3.0) | Both run side by side. | Nothing to change. `restore_outfit=1` is fine |
| [Modmee Character Editor](https://github.com/Modmee/modmee-character-editor) and BBC Mods | They change the same body. | **Take them out** |
| [More Jacked](https://github.com/1FalseMemory/more-jacked) | Its strength levels 5 to 10 are no longer read. | Take it out if you use Immersive Gym Training |

## Works together with

- **[Immersive Clothing](https://github.com/MasterRoshiHehe/Immersive-Clothing)**: They work out together where cloth and skin meet, and how a top in another size fits. Immersive Clothing needs Immersive Bodies. Update both together.
- **[Open RaceMenu Port](https://github.com/MasterRoshiHehe/Open-RaceMenu-Port)**: The sliders, presets and outfits of the menu are the ones of Immersive Bodies. Open RaceMenu Port needs it for now. Update both together: 0.23.0 and build 90 only work with each other.
- **[Immersive Gym Training](https://github.com/MasterRoshiHehe/Immersive-Gym-Training)**: What she trains decides which muscles grow on her body. Immersive Gym Training needs Immersive Bodies.
- **[Immersive Hair Growth](https://github.com/MasterRoshiHehe/Immersive-Hair-Growth)**: Pubic hair grows on the body of Immersive Bodies. Head hair grows without it. Optional.
- **[Immersive Showers](https://github.com/MasterRoshiHehe/Immersive-Showers)**: After a shower she stays undressed or in her towel, and her old clothes are not put back on. Optional.
- **[Immersive Undress](https://github.com/MasterRoshiHehe/Immersive-Undress)**: After the tattoo chair she gets dressed piece by piece, and Immersive Bodies does not put clothes back on that you took off. Optional.

## My other Leonida mods

- [Immersive Clothing](https://github.com/MasterRoshiHehe/Immersive-Clothing): keeps clothes out of her body and out of each other
- [Open RaceMenu Port](https://github.com/MasterRoshiHehe/Open-RaceMenu-Port): a character editor and outfit menu
- [More Outfit Slots](https://github.com/MasterRoshiHehe/More-Outfit-Slots): more places to save outfits, on the phone
- [Immersive Keep Outfit](https://github.com/MasterRoshiHehe/Immersive-Keep-Outfit): she keeps her outfit after loading and after missions
- [Immersive Hair Growth](https://github.com/MasterRoshiHehe/Immersive-Hair-Growth): hair that grows with time
- [Immersive Gym Training](https://github.com/MasterRoshiHehe/Immersive-Gym-Training): each exercise trains its own muscles
- [Immersive Needs](https://github.com/MasterRoshiHehe/Immersive-Needs): hunger and thirst
- [Immersive Showers](https://github.com/MasterRoshiHehe/Immersive-Showers): a free camera in the shower, her own spoken lines, and a towel afterwards
- [Immersive Undress](https://github.com/MasterRoshiHehe/Immersive-Undress): clothes off and on in layers from the wheel, with animations
- [Immersive Shop Hours](https://github.com/MasterRoshiHehe/Immersive-Shop-Hours): shops close at night
- [Immersive Mod Wheel](https://github.com/MasterRoshiHehe/Immersive-Mod-Wheel): a MODS tab in the game's own wheel
- [Immersive Skate](https://github.com/MasterRoshiHehe/Immersive-Skate): Skate 3 skateboarding, with the board as a weapon too
- [Immersive OStim](https://github.com/MasterRoshiHehe/Immersive-OStimLeonida): OStimGTA with the game's own look and controls (adults only)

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
