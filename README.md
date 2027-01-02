# FBX Mod Manager

Mods for the PS5 version of MLB The Show 26 on PC, the one you play with
[FastballX](https://github.com/sam110411/fastballx). You switch a mod on, press PLAY, and switch it off again when you
don't want it any more. Everything it changed goes back to how it was.

![The FBX Mod Manager](docs/page.png)

> **Fan project.** Not affiliated with, endorsed by or connected to Sony Interactive Entertainment, San Diego Studio or
> MLB, and not part of FastballX. There are no game files in here. You need your own copy of the game.

For the Switch version there is [Show Mod Manager](https://github.com/987G/fastball-mod-manager).

## What you need

- Windows 10 or 11 (64-bit) and a processor with AVX2.
- FastballX 0.1.0, 0.1.1 or 0.1.2, with the game installed in it (press **Install** there once) and the game's update 01.018.000.

## Start

1. Download `FBX-Mod-Manager-<version>.zip` from the [newest release](../../releases/latest).
2. Unzip it into a folder of its own, for example next to your FastballX folder. Not into Program Files.
3. Close the game and start `FBX Mod Manager.exe`.
4. If it asks for FastballX, choose the folder that has `FastballX.exe` in it (SETTINGS).
5. Switch on what you like and press **PLAY**.
6. With Real Baseball Overhaul: in the game's settings, set **both pitch speed sliders to +5** and save. Without that, pitches don't have their real speed. Hitting gets much harder at real speed: go a difficulty level lower at first, or use +4.

**Windows warns about an unknown publisher?** The program is not signed, because that costs money every year. Choose
**More info**, then **Run anyway**. Every release lists a checksum of its zip, and the manager's source is here.

**Your virus scanner complains about `version.dll`?** That belongs to Real Baseball Overhaul and MUSIC+. It is a library that sits beside the
game's program in FastballX's folder and is loaded with it, which some scanners don't like in general. Leave Real Baseball Overhaul off and
pick no songs if you don't want that; the other mods don't use it.

## The mods

| Mod | What it does |
|---|---|
| **Real Baseball Overhaul Beta** (RBO, was Simulation++) | Pitchers have their own velocity, movement, pitch mix and locations. CPU hitters swing and miss at big league rates, umpires call the big league strike zone, fielders use big league positioning, and spin, wind and weather affect the ball. In a franchise, young players develop based on their potential. Every part has its own switch |
| **Equipment+** | Pitchers wear their sleeve and wrist guards on the mound, batters and runners keep their wrist guards on |
| **Longer Leash** | A starter who's pitching well can stay in for the 8th and 9th innings. Good for Road to the Show, where you usually get pulled before that unless you have a no-hitter going |
| **Two-Way Plays the Field** | In Road to the Show, your two-way player plays his own position instead of DH in the games before and after he pitches. New, still being tested |
| **RTTS Equipment Unlocked** | Every piece of Road to the Show equipment is unlocked, in every career |

Game fixes (SETTINGS, on by default): the crowd and the announcers are no longer silent after a Road to the Show debut.

The mods are all off when you start the manager for the first time. What each part does, and what isn't done yet: [FEATURES.md](FEATURES.md).

## Also in the manager

- **ROSTERS:** change players in the roster you start new saves with: your changes become a roster of your own, and the one you started from stays as it is. You can also
  change players in a save you already play, and give a Road to the Show career tokens. Those two are new: try them on a save you can spare first.
- **MUSIC+** (beta): songs of your own for the home club's walk-ups, new pitchers, home runs and between innings. Pick one and it plays; no songs
  come with it, you use your own MP3 files. The page has one switch for all of them, and it works without Real Baseball Overhaul too.
- **SAVE BACKUPS:** the manager copies your saves before the first game with other mods, and whenever you press BACK UP NOW.
- **ADD A MOD FROM A ZIP, SETS OF MODS, SHARE AS A ZIP:** use mods from others, keep several choices of mods, pass one on.

## Good to know

- **Your saves:** the manager can make backups of them and put one back (SETTINGS). Make one before you try things out.
- **After FastballX repairs or updates the game,** the manager puts back the mods that change the game's program, by itself, and tells you. If a mod doesn't fit a new version of FastballX, it stays off and the manager says which.
- **Rosters:** Real Baseball Overhaul brings one, Real Rosters 2027. 2027 rosters with updated teams, contracts, lineups and ratings, including about 300 re-rated prospects. Choose it at the top of its card; the game's own is the default. ADD A ROSTER on the page ROSTERS takes one you have
  downloaded, also from the Switch version; a roster you saved inside the game can't be added. A franchise or career you already started keeps its own roster unless you change it.
- **Pitches in old saves:** the first time you load a franchise or career with this version, some pitches change to the type the pitcher throws in the big leagues (a sinker may become a two-seamer). Once you save, that stays, even with Pitch mix off, so copy your save first if you want to keep it as it was.
- **Real pitching motions:** a download of 120 MB, started with DOWNLOAD THEM on the card of Real Baseball Overhaul. They replace three of the game's animation files; ALL OFF puts your own files back.
  Franchises and careers you save with the real motions remember them. With Real Baseball Overhaul off or removed, those pitchers, and that can be most of the league, throw with a standard windup until you switch it on again.
  In the game's player editor, those pitchers have their own delivery, marked (Pitching++).
- **RTTS Equipment Unlocked:** the manager makes its files on your PC from your own game when you first switch it on. That takes a few minutes and about 4 GB of free space; about 3 GB stay in use.
  The pictures of the gear are made from your game too. Much of it looks white or black in them, because the game only colors it when you wear it. Turn it off and save a career, and that player's gear slots stay empty; you then have to put the gear on again.
- **Pitch mix:** if the game says that a pitcher's pitch usage doesn't add up to 100% when you save him in the player editor, choose Auto Fix Up.
- **Going back:** press ALL OFF, which switches the game fixes off too, then delete the manager's folder. Don't delete the folder while a mod is on: the
  original parts of your game are kept in it.
- **New version:** from 0.6.8 on, the manager looks on this page for a new version when it starts and gets it ready. Press **UPDATE** beside PLAY
  and your mods stay switched as they were. SETTINGS has a button to go back to the version before. Before you put an older version in
  by hand, press ALL OFF: it may not know the newer mods. Nothing about you or your game is sent, and SETTINGS has a switch for it.
  From an older version: close it, unzip the new one into a folder of its own and start it. It offers to move your mods, songs, rosters and settings over.
- **The new version doesn't start?** The one before it lies in the folder `version before`: copy its `FBX Mod Manager.exe` over the new one. Or unzip
  the newest version into a folder of its own and start it: it offers to take everything over. If `FBX Mod Manager.exe` is missing after a
  power cut, rename `FBX Mod Manager.part` to `FBX Mod Manager.exe`.
- **Something is wrong?** REPORT A PROBLEM in the manager makes a zip with its logs. It leaves out your saves and tries to take out your
  user name and folders; have a look inside before you attach it to an [issue](../../issues). The program uploads nothing.

## Building it yourself

`source` has the manager, all in Rust: `cargo build --release` in `source/window` makes its program.

## Licence

MIT, see [LICENSE](LICENSE). What comes from others is in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). FastballX is a
program of its own under the GPL, version 2; none of it is in here.
