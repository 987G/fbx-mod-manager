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

    #[test]
    fn names_with_signs_of_patterns() {
        let cleaner = Cleaner::new(&[], &["a.b(c".into(), "Jörg".into()], &[]);
        assert_eq!(cleaner.text("a.b(c axb(c jörg"), "[user] axb(c [user]");
    }
}
