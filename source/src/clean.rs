//! Takes out of a text what names the player (from the Switch manager's redact.py, with simpler rules for paths: of a
//! folder that is not one of the manager's own only the drive and the last name stay).

use std::env;

use regex_automata::meta::Regex;
use regex_automata::util::captures::Captures;
use regex_automata::util::syntax;

/// Between the folders of a path; doubled in JSON.
const SEP: &str = r"(?:[\\/]{1,16}|%5c|%2f)";
const PART: &str = r#"[^\\/:*?"<>|\r\n%]"#;
const VALUE: &str = r#"(?:"[^"\r\n]*"?|'[^'\r\n]*'?|[^\s"'&,;<>)}\]]+)"#;
/// Names everybody has: never taken out alone.
const PLAIN: &str = " admin administrator app baseball build builds cache code computer content data default desktop dev \
    fastball fastballx fbx file files folder game gamer games gaming guest home laptop local log logs main manager microsoft mlb mod \
    mods owner packages pc play player private profile profiles program public python release roster rosters runtime save \
    saves server setup show state steam switch system temp test text the tools user users version windows workgroup ";
/// Names that are everyday words in these logs: taken out only alone and with a capital ("Mark", not "mark" or "marked").
const WORDS: &str = " alias angel april art august ball banks base bell best bill black block blue brand branch brown buffer \
    card case cash center chain chance change chase church city clay cliff clock cole cook count cross dale date dawn day \
    dean depth device dot draw drew east ember error event face field first fisher flash frame frank free gene glass \
    grace grant gray green guy hall hand happy head heap heart hill hit home hook hope host hunter image input iron ivy \
    jack joy june keen key king lane last layer legend level light line list lock long loop love low major map march mark \
    marks max may merit miles mint moon miss mode music name new nick night north output page pages park parks pat path \
    pool porter power press price prince queue range rate ray read red reed rich ring rob robin rock rose round run \
    sample scene screen second shader shape sharp short size skip sky small song sound south speed spring sprint stadium \
    stage star start stat stats step stone storm street strong sue summer sunny swift table tag team texture thread tile \
    time title track trace union upper video view wade wait walker wave west white will win winter wood woods word world \
    write yard young zero ";

type Keep = fn(&str) -> bool;

/// What is replaced, by what ("${1}" is a group of the pattern), and which finds stay.
struct Rule {
    find: Regex,
    put: String,
    keep: Option<Keep>,
}

pub struct Cleaner(Vec<Rule>);

fn rule(pattern: &str, any_case: bool, put: &str, keep: Option<Keep>) -> Rule {
    let find = Regex::builder().syntax(syntax::Config::new().case_insensitive(any_case).multi_line(true)).build(pattern)
        .expect("the patterns are fixed, and names are escaped");
    Rule { find, put: put.into(), keep }
}

/// The text of a name or path as a pattern.
fn exact(text: &str) -> String {
    text.chars().map(|c| if c.is_alphanumeric() || c == '_' { c.to_string() } else { format!(r"\x{{{:x}}}", c as u32) }).collect()
}

/// A player's name as a pattern: the logs hold a letter with an accent as it is, as "?" or as a byte that is not UTF-8.
fn spelled(name: &str) -> String {
    name.chars().map(|c| match c {
        '?' | '\u{fffd}' => r"[^\s\x00-\x7f]|\?".to_string(),
        c if !c.is_ascii() => format!(r"{}|\?|\x{{fffd}}", exact(&c.to_string())),
        c => exact(&c.to_string()),
    }).map(|one| format!("(?:{one})")).collect()
}

fn path_pattern(path: &str) -> String {
    path.split(['\\', '/']).filter(|p| !p.is_empty()).map(exact).collect::<Vec<_>>().join(SEP)
}

impl Rule {
    fn apply(&self, text: &str) -> String {
        let (mut out, mut from) = (String::with_capacity(text.len()), 0);
        let mut one = |caps: &Captures| {
            let Some(found) = caps.get_match() else { return };
            if self.keep.is_some_and(|keep| keep(&text[found.range()])) {
                return;
            }
            out.push_str(&text[from..found.start()]);
            caps.interpolate_string_into(text, &self.put, &mut out);
            from = found.end();
        };
        self.find.captures_iter(text).for_each(|caps| one(&caps));
        out.push_str(&text[from..]);
        out
    }
}

impl Cleaner {
    /// `folders`: the manager's own places and what they are called; `users` and `pcs`: names of this PC.
    pub fn new(folders: &[(String, &str)], users: &[String], pcs: &[String]) -> Self {
        let mut rules = vec![
            rule(r"\x1b\[[0-9;?]*[A-Za-z]", false, "", None),
            rule(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]", false, "", None),
            rule(r"(://)[^\s/@:]+:[^\s/@]+@", false, "${1}[key]@", None),
            rule(r#"((?:proxy-)?authorization["']?\s*[:=]\s*)[^\r\n]+"#, true, "${1}[key]", None),
            rule(r#"((?:set-)?cookie["']?\s*[:=]\s*)[^\r\n]+"#, true, "${1}[key]", None),
            rule(r"(\b(?:Bearer|Basic)\s+)[\w+/=.~-]{8,}", true, "${1}[key]", None),
            rule(&format!(r#"((?:token|secret|passw(?:or)?d|passphrase|pass_?word|api[_-]?key|(?:access|private|secret|session|auth|account|client|storage)[_-]?key(?:[_-]?id)?|session[_-]?id|credentials?|signature|\b(?:sig|jwt|hm|hmac|pwd|sid))["']?\s*[:=]\s*){VALUE}"#), true, "${1}[key]", None),
            rule(r"\b(?:gh[pousr]_|github_pat_|glpat-|xox[abprs]-|sk-|hf_)[\w-]{10,}", false, "[key]", None),
            rule(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", false, "[key]", None),
            rule(r"\beyJ[\w-]{8,}\.[\w-]+(?:\.[\w-]*)?", false, "[key]", None),
            rule(r"(discord(?:app)?\.com/api/webhooks/)\S+", true, "${1}[key]", None),
            rule(r"\bS-1-(?:5-21|12-1)(?:-\d+){3,4}\b", false, "[id]", None),
            // what was typed in the game's text box, and names of controllers and speakers
            rule(r#"(\[ime-dialog\][^\r\n"]*)"[^\r\n]*"#, true, "${1}[typed]", None),
            rule(r"(\bcontroller \d+: )'[^\r\n]*' \(", true, "${1}[name] (", None),
            rule(r"(\boutput device )'[^\r\n]*'", true, "${1}[name]", None),
            rule(r#"(\b\w*nickname["']?[ \t]*[=:][ \t]*)[^\r\n]+"#, true, "${1}[user]", None),
            // Music+: whose song it is and what it is called. By the form of its lines, so it also works for a player who is gone
            rule(r"(\bmusic: )[^\r\n]+? \((rtts|team:\d+)\)( [^:\r\n]+: song )[^\r\n]+(, from [\d.]+ s)", false, "${1}[player] (${2})${3}[song]${4}", None),
            rule(r"(\bmusic: )[^\r\n]+? \(id:\d+\|[^\r\n]*?\)( [^:\r\n]+: song )[^\r\n]+(, from [\d.]+ s)", false, "${1}[player]${2}[song]${3}", None),
            rule(r"(\bmusic: )[^\r\n]+?(: no song of his own| (?:walks up|comes in to pitch|hit a home run|is between innings): no song)", false, "${1}[player]${2}", None),
            rule(r"(\bmusic: )[^\r\n]+( cannot be played)", false, "${1}[song]${2}", None),
            rule(r"(\bmusic: [\d.]+ s of )[^\r\n]+( are ready)", false, "${1}[song] for [player]${2}", None),
            rule(r"(\bmusic: begins: [^\r\n]*? s after )[^\r\n]+( came up)", false, "${1}[player]${2}", None),
            rule(r"(\bmusic: ends: \d+ frames handed over for )[^\r\n]+(, ours )", false, "${1}[player] ([song])${2}", None),
            rule(r#""[^"\r\n]+\.mp3""#, true, "\"[song]\"", None),
            // what was typed on the page ROSTERS and as a name for a roster or a set
            rule(r#"("(?:FIRST_NAME|LAST_NAME)"\s*:\s*)"(?:[^"\\\r\n]|\\.)*""#, false, "${1}\"[player]\"", None),
            rule(r#"((?:sets/\w+|roster/name) \{"name"\s*:\s*)"(?:[^"\\\r\n]|\\.)*""#, false, "${1}\"[name]\"", None),
        ];
        let mut folders: Vec<_> = folders.iter().filter(|(path, _)| path.len() > 3).collect();
        folders.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        for (path, called) in folders {
            let end = if path.ends_with(|c: char| c.is_alphanumeric()) { r"\b" } else { "" };
            rules.push(rule(&format!("{}{end}", path_pattern(path)), true, called, None));
        }
        rules.extend([
            rule(&format!(r"(\b[a-z]:){SEP}(?:{PART}+{SEP})+"), true, r"${1}\[...]\", None),
            rule(&format!(r"({SEP}|\b[a-z]:)(users|home)({SEP}){PART}+({SEP})"), true, "${1}${2}${3}[user]${4}", None),
            rule(&format!(r"(\b[a-z]:{SEP}(?:users|home){SEP}|{SEP}users{SEP})[^\s\\/\[]+"), true, "${1}[user]", None),
            rule(r#"(^|[\s"'=(\[,;])(\\{4}|\\{2})[\w.$-]+([\\/])"#, false, "${1}${2}[pc]${3}", None),
            rule(r"\b[\w-]+(?:\.[\w-]+)*\.(?:local|lan|localdomain|fritz\.box|home\.arpa)\b", true, "[pc]", None),
            rule(r"[\w.+%-]+(?:@|%40)(?:[\w-]+\.)+[a-zA-Z]{2,24}\b", false, "[e-mail]", None),
            rule(r"\b(?:(?:[0-9a-f]{2}:){5}|(?:[0-9a-f]{2}-){5})[0-9a-f]{2}\b", true, "[address]", None),
            rule(r"\b(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}\b|\b(?:fe80|f[cd][0-9a-f]{2}|2[0-9a-f]{3}):[0-9a-f:]{2,}", true, "[address]", None),
            // a version number looks the same, so the word before it counts
            rule(r#"(?:(?:version|driver|ver\.?|\bv|release|dlss|fsr|build|api)[\s:="'(]{0,3})?\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b"#, true, "[address]",
                 Some(|found| ["127.0.0.1", "0.0.0.0"].contains(&found) || !found.starts_with(|c: char| c.is_ascii_digit()))),
        ]);
        rules.push(rule(&format!(r#"({SEP}|: )[^\\/:*?"<>|\r\n]+\.mp3"#), true, "${1}[song]", None));
        for (names, put) in [(pcs, "[pc]"), (users, "[user]")] {
            for name in names {
                let low = format!(" {} ", name.trim().to_lowercase());
                if name.trim().chars().count() < 2 || PLAIN.contains(&low) {
                    continue;
                }
                let word = WORDS.contains(&low);
                let shown = if word { name.trim()[..1].to_uppercase() + &low.trim()[1..] } else { name.trim().to_string() };
                let find = format!(r"(^|\W|_|\d){}($|\W|_|\d)", exact(&shown));
                for _ in 0..2 { // two in a row share the character between them
                    rules.push(rule(&find, !word, &format!("${{1}}{put}${{2}}"), None));
                }
            }
        }
        Self(rules)
    }

    /// The players of the careers, "First Last": the whole name in any writing, the last name only as the game writes it, so
    /// that a player called Stream or Ball does not take all words of the log along. Better one word too many than his name.
    #[must_use]
    pub fn and_players(mut self, players: &[String]) -> Self {
        let mut names = Vec::new();
        let junior = |word: &str| ["jr", "sr", "ii", "iii", "iv"].contains(&word.trim_matches('.').to_lowercase().as_str());
        for player in players {
            let words: Vec<&str> = player.split_whitespace().collect();
            if words.len() == 1 { names.push((words[0].to_string(), false)); }
            // where the last name begins is not known: "De La Cruz", "La Cruz" and "Cruz"
            for from in (1..words.len()).filter(|from| !junior(words[*from])) {
                let end = words.iter().rposition(|word| !junior(word)).map_or(words.len(), |at| at + 1);
                for part in [words[from..].join(" "), words[from..end.max(from + 1)].join(" ")] {
                    // the mods' log holds only the first 16 letters
                    for part in [part.chars().take(16).collect::<String>().trim().to_string(), part] {
                        names.push((part.to_uppercase(), false));
                        names.push((part, false));
                    }
                }
            }
            names.push((words.join(" "), true));
        }
        names.retain(|(name, _)| name.chars().count() > 1);
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.chars().count()));
        names.dedup();
        for (name, any_case) in names {
            for _ in 0..2 { // two in a row share the character between them
                self.0.push(rule(&format!(r"(^|\W|_|\d){}($|\W|_|\d)", spelled(&name)), any_case, "${1}[player]${2}", None));
            }
        }
        self
    }

    /// The last names of the Road to the Show players that a log itself tells ("music: Meyer (rtts) walks up: ..."), as
    /// `and_players` wants them: a career that is long deleted is only known from there.
    #[must_use]
    pub fn told(log: &str) -> Vec<String> {
        const HE: &str = "your Road to the Show player";
        fn between<'a>(text: &'a str, from: &str, to: &[&str]) -> Option<&'a str> {
            let rest = text.split_once(from)?.1;
            to.iter().filter_map(|to| rest.find(to)).min().map(|end| &rest[..end])
        }
        let mut out = Vec::new();
        for line in log.lines() {
            if let Some((before, _)) = line.split_once(" (rtts)") {
                out.push(before.rsplit_once(": ").map_or(before, |(_, name)| name));
            }
            out.extend(between(line, "your pitcher ", &[" stands "]));
            if let Some((before, after)) = line.split_once(HE) {
                if before.ends_with('(') { out.extend(between(before, "batter ", &[" bats "])); }
                if before.ends_with(" is ") { out.extend(between(before, "pitcher ", &[" (id ", " is "])); }
                out.extend(after.strip_prefix(' ').and_then(|name| name.split(" (").next()).filter(|name| !name.starts_with('(')));
            }
        }
        let mut out: Vec<String> = out.into_iter().map(str::trim).filter(|name| !name.is_empty() && name.chars().count() < 40).map(|name| format!("~ {name}")).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The names of the account and the PC this runs on.
    pub fn for_this_pc(folders: &[(String, &str)]) -> Self {
        let var = |name: &str| env::var(name).unwrap_or_default();
        let leaf = var("USERPROFILE").rsplit(['\\', '/']).next().unwrap_or_default().to_string();
        let full = crate::report::full_name();
        let mut users = vec![full.clone(), var("USERNAME"), leaf];
        users.extend(full.split_whitespace().filter(|w| w.chars().count() > 2).map(String::from));
        users.sort_by_key(|name| std::cmp::Reverse(name.len()));
        users.dedup();
        let mut folders = folders.to_vec();
        folders.push((var("USERPROFILE"), "[home]"));
        Self::new(&folders, &users, &[var("COMPUTERNAME"), var("USERDOMAIN"), var("USERDNSDOMAIN")])
    }

    pub fn text(&self, text: &str) -> String {
        self.0.iter().fold(text.to_string(), |text, rule| rule.apply(&text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        let folders = [(r"C:\Users\Jo Doe\Desktop\FBX\FastballX".to_string(), "[fastballx]"), (r"C:\Users\Jo Doe".to_string(), "[home]"), (r"D:\Jo's games\PS5".to_string(), "[game]")];
        Cleaner::new(&folders, &["Jo Doe".into(), "Tib".into(), "Mark".into(), "player".into()], &["JOS-PC".into()]).text(text)
    }

    #[test]
    fn what_goes() {
        for (text, want) in [
            (r"Loading C:\Users\Jo Doe\Desktop\FBX\FastballX\game\libs\a.prx -> OK", r"Loading [fastballx]\game\libs\a.prx -> OK"),
            (r"c:/users/jo doe/desktop/fbx/fastballx/game", "[fastballx]/game"),
            (r#"{"f":"C:\\Users\\Jo Doe\\x.txt"}"#, r#"{"f":"[home]\\x.txt"}"#),
            (r"D:\Jo's games\PS5\eboot.bin", r"[game]\eboot.bin"),
            (r"open E:\Family Doe\stuff\a.txt failed", r"open E:\[...]\a.txt failed"),
            (r"C:\Users\Someone else\x", r"C:\[...]\x"),
            (r"in C:\Users\Someone", r"in C:\[...]\Someone"),
            (r"\\nas\share\x", r"\\[pc]\share\x"),
            ("Tib, tib and Tib's", "[user], [user] and [user]'s"),
            ("Tib Tib Tib", "[user] [user] [user]"),
            ("Tibet tibia", "Tibet tibia"),
            ("Mark mark marked", "[user] mark marked"),
            ("the player on JOS-PC", "the player on [pc]"),
            ("mail jo.doe+x@mail.example.com now", "mail [e-mail] now"),
            ("from 192.168.1.20:80 to 127.0.0.1", "from [address]:80 to 127.0.0.1"),
            ("driver 10.0.1.2, version 1.2.3.4", "driver 10.0.1.2, version 1.2.3.4"),
            ("00:1a:2b:3c:4d:5e fe80::1ff:fe23:4567", "[address] [address]"),
            ("22:50:22.451 std::vector", "22:50:22.451 std::vector"),
            ("Authorization: Bearer abcdefghijk", "Authorization: [key]"),
            ("password=hunter2 x", "password=[key] x"),
            ("[ime-dialog] \"Enter First Name\", confirmed \"Joe\"", "[ime-dialog] [typed]"),
            ("[astrohybrid 0] controller 5: 'Jo's pad' (Xbox, type xboxone)", "[astrohybrid 0] controller 5: [name] (Xbox, type xboxone)"),
        ] {
            assert_eq!(clean(text), want, "{text}");
        }
    }

    /// The account is called like an ordinary word, or has letters of other alphabets.
    #[test]
    fn any_account() {
        let own = |user: &str| Cleaner::new(&[(format!(r"C:\Users\{user}"), "[home]")], &[user.to_string()], &["GAMES-PC".into()]);
        assert_eq!(own("Game").text(r"the game loads C:\Users\Game\mods\a.bin, C:/Users/Game and E:\Game\x\b.bin"), r"the game loads [home]\mods\a.bin, [home] and E:\[...]\b.bin");
        assert_eq!(own("Light").text(r"light C:\Users\Light\a Light"), r"light [home]\a [user]");
        assert_eq!(own("Łukasz Ødegård").text(r"C:\users\łukasz ødegård\a, Łukasz Ødegård on games-pc"), r"[home]\a, [user] on [pc]");
        assert_eq!(own("山田").text(r"C:\Users\山田\a 山田"), r"[home]\a [user]");
    }

    /// What the library writes for Music+ (music.c), with names and songs that could lead astray.
    #[test]
    fn songs_and_whose_they_are() {
        for (text, want) in [
            ("music: Meyer (rtts) walks up: song A (b), from 3 s, x.mp3, from 12.5 s", "music: [player] (rtts) walks up: song [song], from 12.5 s"),
            ("music: O'Neil Jr. (id:123|O'Neil Jr.) hit a home run: song Beat: it.mp3, from 0.0 s", "music: [player] hit a home run: song [song], from 0.0 s"),
            ("music: The home club (team:22) is between innings: song x.mp3, from 0.0 s", "music: [player] (team:22) is between innings: song [song], from 0.0 s"),
            ("music: Meyer: no song of his own, the game's own plays", "music: [player]: no song of his own, the game's own plays"),
            ("music: Meyer comes in to pitch: no song for it, the game's own plays", "music: [player] comes in to pitch: no song for it, the game's own plays"),
            ("music: Song for you are ready.mp3 cannot be played: the game's own music stays", "music: [song] cannot be played: the game's own music stays"),
            ("music: 45.0 s of Song for Mom.mp3 for Meyer are ready (+3.1 dB, 73 ms)", "music: 45.0 s of [song] for [player] are ready (+3.1 dB, 73 ms)"),
            ("music: begins: stream 0x21a, 0.2 s after Meyer came up, the game's own block -23.0 dBFS", "music: begins: stream 0x21a, 0.2 s after [player] came up, the game's own block -23.0 dBFS"),
            ("music: ends: 99 frames handed over for Meyer (Yours, ours (live).mp3), ours -20.1 dBFS, why: over", "music: ends: 99 frames handed over for [player] ([song]), ours -20.1 dBFS, why: over"),
            ("music: 3 songs in the list", "music: 3 songs in the list"),
            (r#"music/pick {"role":"walkup","songs":["My Song.mp3","b.MP3"],"whose":"rtts"}: done"#, r#"music/pick {"role":"walkup","songs":["[song]","[song]"],"whose":"rtts"}: done"#),
            (r"open C:\Users\Jo Doe\Desktop\FBX\FastballX\music\My Song.mp3 failed", r"open [fastballx]\music\[song] failed"),
            (r"open E:\a\b\My Song.mp3 failed", r"open E:\[...]\[song] failed"),
        ] {
            assert_eq!(clean(text), want, "{text}");
        }
        assert_eq!(clean("music: A (rtts) walks up: song a.mp3, from 0.0 s\nrubber: on\nmusic: B: no song of his own, x"), "music: [player] (rtts) walks up: song [song], from 0.0 s\nrubber: on\nmusic: [player]: no song of his own, x");
    }

    #[test]
    fn players_of_the_careers() {
        let with = |players: &[&str], text: &str| Cleaner::new(&[], &[], &[]).and_players(&players.iter().map(ToString::to_string).collect::<Vec<_>>()).text(text);
        assert_eq!(with(&["Max Meyer"], "Meyer, MEYER and max meyer; Meyers, meyer, Max"), "[player], [player] and [player]; Meyers, meyer, Max");
        assert_eq!(with(&["Elly De La Cruz"], "De La Cruz, Cruz, Elly De La Cruz"), "[player], [player], [player]");
        assert_eq!(with(&["Ken Griffey Jr."], "Griffey Jr. and Griffey, Jr. stays"), "[player] and [player], Jr. stays");
        // an ordinary word as a last name leaves the log readable
        assert_eq!(with(&["Joe Stream"], "music: begins: stream 0x1, Stream swings"), "music: begins: stream 0x1, [player] swings");
        assert_eq!(with(&["Joe Game"], "Game folder: the game, joe game"), "[player] folder: the game, [player]");
        // as the mods write it: at most 16 letters, accents as "?" or as a raw byte
        assert_eq!(with(&["Max Featherstonehaughs"], "Featherstonehaug (id 1), Featherstonehaughs, Feather"), "[player] (id 1), [player], Feather");
        assert_eq!(with(&["José Sánchez"], "Sánchez, S?nchez, S\u{fffd}nchez, SÁNCHEZ, S?NCHEZ, Jos? S?nchez, Sanchez"), "[player], [player], [player], [player], [player], [player], Sanchez");
        assert_eq!(with(&["Juan Carlos Pérez Jr."], "P?rez Jr. P?rez, Carlos P?rez Jr."), "[player] [player], [player]");
        for (line, want) in [
            ("rubber: batter Quux bats left: left-handed against Webb (your Road to the Show player)", "~ Quux"),
            ("rubber: pitcher Quux (id 7, x) is your Road to the Show player Quux (roster entry 3)", "~ Quux"),
            ("rubber: pitcher Webb (id 7, x) is not your Road to the Show player S\u{fffd}nchez Jr. (roster entry 3)", "~ S\u{fffd}nchez Jr."),
            ("rubber: pitcher Quux is your Road to the Show player (none in the roster)", "~ Quux"),
            ("rubber: your pitcher De Vries stands at the left", "~ De Vries"),
            ("hitting: pitcher Quux (id 7, roster entry 3) is your Road to the Show player: x", "~ Quux"),
        ] {
            assert_eq!(Cleaner::told(line), [want], "{line}");
        }
        assert!(Cleaner::told("speeds: Webb pitch 3 of the day, your swing\nyour Road to the Show player").is_empty());
        assert_eq!(Cleaner::new(&[], &[], &[]).and_players(&["~ S?nchez".to_string()]).text("Sánchez S\u{fffd}nchez S?nchez Sanchez"), "[player] [player] [player] Sanchez");
        // a career known only from the log
        let log = "12:00:01 music: De Vries (rtts) walks up: song x.mp3, from 1.0 s\n12:00:02 bat: De Vries swings, DE VRIES out, Vries";
        assert_eq!(Cleaner::told(log), ["~ De Vries"]);
        assert_eq!(Cleaner::new(&[], &[], &[]).and_players(&Cleaner::told(log)).text(log), "12:00:01 music: [player] (rtts) walks up: song [song], from 1.0 s\n12:00:02 bat: [player] swings, [player] out, [player]");
        assert_eq!(with(&[], r#""values":{"FIRST_NAME":"M\"ax","LAST_NAME":"Meyer","JERSEY":9}"#), r#""values":{"FIRST_NAME":"[player]","LAST_NAME":"[player]","JERSEY":9}"#);
        assert_eq!(with(&[], r#"sets/save {"name":"Max's set"}: done, roster/name {"name":"Meyer 27"}: done"#), r#"sets/save {"name":"[name]"}: done, roster/name {"name":"[name]"}: done"#);
        assert_eq!(with(&["", " ", "X", "Ødegård"], "x X Ødegård"), "x X [player]");
        assert_eq!(with(&["José a.b(c"], "José a.b(c axb(c"), "[player] axb(c");
    }

    #[test]
    fn names_with_signs_of_patterns() {
        let cleaner = Cleaner::new(&[], &["a.b(c".into(), "Jörg".into()], &[]);
        assert_eq!(cleaner.text("a.b(c axb(c jörg"), "[user] axb(c [user]");
    }
}
