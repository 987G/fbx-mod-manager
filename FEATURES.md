# What's in it

FBX Mod Manager 0.8.3, a public beta, for FastballX 0.1.0, 0.1.1 or 0.1.2 and game update 01.018.000.

## The manager

- Switches each mod on and off with one click. With ALL OFF, the game is exactly as it was before.
- Game fixes (SETTINGS, on by default): the crowd and the announcers are no longer silent after a Road to the Show debut.
- Picture (SETTINGS): the resolution, the same setting as in FastballX, and V-Sync against tearing, off at first. V-Sync can make the picture a little later, which you notice when hitting; set FastballX's frame rate limit to "display" with it (F1 in the game).
- Backs up your saves before the first game with other mods, and whenever you want. It can put a backup back.
- ROSTERS: change players for the saves you start from now on.
- REAL PITCHING MOTIONS (new), on the card of Real Baseball Overhaul: with the second download, about 750 big league pitchers move the way 3D tracking saw them move, and about 500 more get their real arm angle, release point and extension. The manager builds the motions from your game's own files; ALL OFF brings those back. Franchises and careers you save with the real motions remember them. With Real Baseball Overhaul off or removed, those pitchers, and that can be most of the league, throw with a standard windup until you switch it on again.
- ADD A ROSTER (new): bring a roster you have as files, also from the Switch version of the game. It is checked first, and nothing is changed when it doesn't fit.
- ROSTERS, in a running save (new): change players in a save you already play, and give a Road to the Show career tokens. Try it on a save you can spare first.
- Add mods from a zip, share your own as a zip, and keep sets of mods to switch between.
- REPORT A PROBLEM makes a zip with the logs for you to send. Nothing is uploaded by itself.

## Real Baseball Overhaul (RBO) 0.1.7 Beta

This is a beta: it is early, and things will change. Each part has its own switch.

**Do this first:** in the game's settings, set **both pitch speed sliders to +5** and save. Without that, pitches don't have their real speed. Hitting gets much harder at real speed: go a difficulty level lower at first, or use +4.

| Part | What it does |
|---|---|
| Pitch speed | Each pitch a pitcher has thrown often enough in the big leagues comes at his own velocity; all others keep the game's speed. For it, set both pitch speed sliders in the game to +5. |
| Pitch break | Each pitcher has his own movement on each pitch. Tired pitchers keep their break. |
| Pitch locations | CPU pitchers aim where they did in 2026, and miss by about as much. |
| Pitch mix | Pitchers have the pitches they threw in 2026 and use each one as often. |
| Deliveries | Pitchers stand where they did on the rubber in 2026. The pitching motions themselves are a separate download on this card. |
| CPU hitters | CPU batters swing and miss at big league rates, depending on the pitch. A swing at a pitch outside the strike zone only makes contact when the bat gets there, for you and the CPU. Works best with Ball flight: without it there are no foul tips, so no strikeouts on them. |
| Umpires | Umpires call the big league strike zone, and challenges are checked against it. |

### New, still being tested

These came in last. They have been played in a few games only, so tell us what looks wrong.

| Part | What it does |
|---|---|
| Own accuracy | CPU pitchers with bad control miss by more, and those with good control by less. Without this part, the difference is smaller. |
| New pitches | Adds the Airbender for Devin Williams, a new knuckleball, and the Eephus for position players on the mound. If you switch this off, a pitcher with the Airbender or the Eephus has one pitch fewer until you switch it on again. |
| New pitches to pick | You can give a pitcher the Airbender or the Eephus, in the player editor and in Road to the Show. Before you remove the mod, take these two pitches off your pitchers. Without the mod they show as NONE. |
| Your swings | Exit velocity depends on your hitter. Big leaguers use their own numbers. On perfect-perfects, his POWER against this pitcher's hand decides how often it's a home run: about 1 in 20 at 25, nearly half at 99. Needs Ball flight. |
| Fair swing timing | Your swing counts as pressed 0.04 seconds earlier, to make up for the picture reaching you late. If you swing too early with it, switch it off. |
| Swing timing below All-Star | Below All-Star, the best moment to swing is the same as on All-Star, and late swings get more time. All-Star and harder levels don't change. |
| Ball flight | Spin, wind and the park's weather affect how hit balls fly, bounce and roll. Works best with Fielders. Taking extra bases is still the game's own, so hits and runs are not quite right yet. |
| Fielders | Fielders use big league positioning and shift for each batter. It also changes how outfielders turn, run and pick up the ball. |
| Timed catches | Only in Road to the Show: when a hard ball comes right back at your pitcher, press the button in time and he tries to catch it. |
| Baserunning | CPU runners steal at big league rates, depending on the runner, the pitcher, the catcher and the situation. |
| Player development and drafts | Young players develop based on their potential, and draft classes have about as many stars as real drafts. For a new franchise. With the game's own roster the league still gets stronger over the years. |

The numbers come mostly from the 2026 big league season. Made-up and created players keep playing by their ratings.

**What isn't right yet:** ball flight and fielding have only been played in a few games. Doubles, hits, runs, strikeouts and walks don't all match big league numbers yet. Taking extra bases and simulated games are still the game's own; Fair swing timing only changes when your swing counts.

**The pitchers' real motions** are a download of their own beside the manager. Without them, Deliveries only sets where pitchers stand on the rubber.

**How far it's tested:** a few innings at a time, in exhibition games and in Road to the Show, also with a controller. A full nine-inning game has been played with it on one PC. A franchise season hasn't been tested yet.

**Franchise:** Player development and drafts needs a new franchise. With the game's own roster, the league gets about 10 % more star players over five years than without it; it works best with a roster that has fewer top prospects.

## MUSIC+ (beta)

A page in the manager: your own songs in the ballpark, from MP3 files on your PC. New, and still being tested.

- They play for the home club: when a batter walks up, when a pitcher comes in from the bullpen, for a home run, and between innings.
- Pick a song and it plays: for your Road to the Show player, for any player and for a whole club, and say where each song starts.
- Volume sliders for walk-ups, home runs, pitchers coming in and between innings, and one for every song in every list. At 0 they are as loud as the game's own music.
- Without a song, the game's own music plays. No songs come with it.
- The page has one switch for all your songs. ALL OFF switches them off too, and what you picked stays.
- It works without Real Baseball Overhaul as well. Both use the same file in the game's folder, `version.dll`.

The walk-up songs are tested best. A song lasts as long as the game's own music would and sometimes breaks off early, and a home run song hasn't come up in a test game yet.

## The other mods

| Mod | What it does |
|---|---|
| Equipment+ 1.1 | Pitchers wear their sleeve and wrist guards on the mound, batters and runners keep their wrist guards on |
| Longer Leash 1.0 | A starter who's pitching well can stay in for the 8th and 9th innings. Good for Road to the Show, where you usually get pulled before that unless you have a no-hitter going |
| Two-Way Plays the Field 0.1 | In Road to the Show, your two-way player plays his own position instead of DH in the games before and after he pitches. New, still being tested |
| RTTS Equipment Unlocked 1.1 | Every piece of Road to the Show equipment is unlocked, in every career. Made on your PC from your own game |

## Not in it

No game files and no music: Real Rosters 2027 are made on your PC from your own game. Online play and Diamond Dynasty are not part of FastballX either.
