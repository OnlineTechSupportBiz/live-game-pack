// Ring Royale: reads viewer comments the way people really type them.
use super::rules::Move;

pub const RED: usize = 0;
pub const BLUE: usize = 1;

/// What one comment asks for. Everything is optional; most comments are plain cheering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub side: Option<usize>,
    /// A heart or a similar hint. It only picks a corner for viewers who have none.
    pub soft: Option<usize>,
    pub call: Option<Call>,
    pub club: Option<usize>,
    /// Wrestler and true for the alternate gear.
    pub look: Option<(usize, bool)>,
    pub vote: Option<u8>,
    pub coins: bool,
    pub empty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// "Kick out" and "get up" are cheers for a pinned wrestler, not a paid move.
    KickOut,
    Move(Move),
}

const RED_WORDS: &[&str] = &["red", "reds", "rojo", "roja", "rojos", "rouge", "vermelho", "vermelha", "rosso", "rossa", "rot", "merah"];
const BLUE_WORDS: &[&str] = &["blue", "blues", "azul", "azules", "bleu", "bleue", "blu", "blau", "biru", "bule"];
const BEFORE: &[&str] = &["", "team", "go", "letsgo", "letgo", "vamos", "vote", "pick", "viva"];
const AFTER: &[&str] = &["", "team", "corner", "side", "gang", "army", "nation", "win", "wins", "allday", "ftw", "squad"];

/// Names people shout for each wrestler, in roster order.
const NAMES: [&[&str]; 16] = [
    &["scarlett", "scarlet", "scarletthavoc", "havoc"],
    &["diamond", "diamondfury", "fury"],
    &["raven", "ravenriot", "riot"],
    &["trouble", "texastrouble"],
    &["jade", "jadeviper", "viper"],
    &["bombshell", "brooklynbombshell"],
    &["arctic", "arcticangel"],
    &["lola", "loco", "lolaloco"],
    &["karma", "queenkarma"],
    &["storm", "santiago", "stormsantiago"],
    &["mercy", "midnightmercy"],
    &["roxie", "roxy", "rampage", "roxierampage"],
    &["velvet", "venom", "velvetvenom"],
    &["savannah", "savannahsteel", "steel"],
    &["nova", "novaknockout"],
    &["katana", "katanarose"],
];

/// Folds styled and accented letters to plain lowercase ones, so "ＲＥＤ", "𝗥𝗘𝗗" and "Réd" all read as "red".
fn fold(c: char, out: &mut String) {
    let u = c as u32;
    let plain = match u {
        0xFF01..=0xFF5E => char::from_u32(u - 0xFEE0),
        0x24B6..=0x24CF => char::from_u32(u - 0x24B6 + 'a' as u32),
        0x24D0..=0x24E9 => char::from_u32(u - 0x24D0 + 'a' as u32),
        0x1D400..=0x1D6A3 => char::from_u32('a' as u32 + (u - 0x1D400) % 52 % 26),
        0x1D7CE..=0x1D7FF => char::from_u32('0' as u32 + (u - 0x1D7CE) % 10),
        0x0300..=0x036F => None,
        _ => Some(c),
    };
    let Some(c) = plain else { return };
    let base = match c {
        'À'..='Å' | 'à'..='å' | 'Ā'..='ą' => 'a',
        'Ç' | 'ç' | 'Ć'..='č' => 'c',
        'È'..='Ë' | 'è'..='ë' | 'Ē'..='ě' => 'e',
        'Ì'..='Ï' | 'ì'..='ï' | 'Ĩ'..='İ' => 'i',
        'Ñ' | 'ñ' | 'Ń'..='ň' => 'n',
        'Ò'..='Ö' | 'ò'..='ö' | 'Ō'..='ő' => 'o',
        'Ù'..='Ü' | 'ù'..='ü' | 'Ũ'..='ų' => 'u',
        'Ý' | 'ý' | 'ÿ' => 'y',
        'Ś'..='š' => 's',
        'Ź'..='ž' => 'z',
        other => {
            out.extend(other.to_lowercase());
            return;
        }
    };
    out.push(base);
}

fn squeeze(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

fn color_word(word: &str) -> Option<usize> {
    for before in BEFORE {
        let Some(rest) = word.strip_prefix(before) else { continue };
        for after in AFTER {
            let Some(color) = rest.strip_suffix(after) else { continue };
            if RED_WORDS.contains(&color) {
                return Some(RED);
            }
            if BLUE_WORDS.contains(&color) {
                return Some(BLUE);
            }
        }
    }
    None
}

fn side_of(word: &str) -> Option<usize> {
    color_word(word).or_else(|| color_word(&squeeze(word)))
}

/// "Red or blue?" is a question, not a pick.
fn asking(words: &[&str]) -> bool {
    let red = |w: &str| matches!(w, "red" | "rojo" | "vermelho" | "rouge");
    let blue = |w: &str| matches!(w, "blue" | "azul" | "bleu");
    words.windows(3).any(|w| {
        matches!(w[1], "or" | "vs" | "versus" | "and" | "o" | "ou" | "y" | "e") && ((red(w[0]) && blue(w[2])) || (blue(w[0]) && red(w[2])))
    })
}

/// Rules are checked in order and the first match wins, so "kick out" is read before "kick".
fn call_of(words: &[&str]) -> Option<Call> {
    let one = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let two = |a: &str, b: &[&str]| words.windows(2).any(|w| w[0] == a && b.contains(&w[1]));
    if one(&["kickout", "levantate"]) || two("kick", &["out"]) || two("get", &["up"]) || two("wake", &["up"]) {
        return Some(Call::KickOut);
    }
    if one(&["dropkick", "dropkicks", "dropkik", "drpkick", "superkick", "kick", "kicks", "patada"]) || two("drop", &["kik"]) {
        return Some(Call::Move(Move::Dropkick));
    }
    if one(&["bodyslam", "bodyslams", "slam", "slams", "suplex", "powerbomb", "chokeslam"]) || two("power", &["bomb"]) {
        return Some(Call::Move(Move::Bodyslam));
    }
    let rest: [(Move, &[&str]); 7] = [
        (Move::Slap, &["slap", "slaps", "smack", "smacks", "punch", "punches", "hit", "jab", "chop", "elbow", "uppercut", "cachetada"]),
        (Move::Block, &["block", "blocks", "guard", "shield", "defend", "defense", "dodge"]),
        (Move::Reverse, &["reverse", "reversal", "counter"]),
        (Move::Finisher, &["finisher", "finish", "fatality", "special", "ultimate", "ult", "ulti"]),
        (Move::Heal, &["heal", "heals", "healing", "health", "potion", "medic"]),
        (Move::Save, &["save", "rescue", "salva", "salvar"]),
        (Move::Tag, &["tag", "tagin"]),
    ];
    rest.iter().find(|(_, list)| one(list)).map(|(m, _)| Call::Move(*m))
}

fn roster_number(text: &str) -> Option<usize> {
    text.parse::<usize>().ok().filter(|n| (1..=16).contains(n) && !text.starts_with('0') && !text.starts_with('+')).map(|n| n - 1)
}

/// `pair` holds the two wrestlers in the ring, red first, so their names work as a pick.
pub fn read(text: &str, pair: Option<[usize; 2]>) -> Reading {
    let mut out = Reading { empty: true, ..Default::default() };
    let raw: String = text.chars().take(150).collect();
    if raw.trim().is_empty() {
        return out;
    }
    out.empty = false;
    let mut flat = String::with_capacity(raw.len());
    for c in raw.chars() {
        fold(c, &mut flat);
    }
    flat.retain(|c| !matches!(c, '’' | '\'' | '`'));
    let words: Vec<&str> = flat.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();

    match words.as_slice() {
        ["club", n] => {
            if let Some(i) = roster_number(n) {
                out.club = Some(i);
                return out;
            }
        }
        [gear @ ("home" | "alt"), n] => {
            if let Some(i) = roster_number(n) {
                out.look = Some((i, *gear == "alt"));
                return out;
            }
        }
        ["vote", n @ ("1" | "2" | "3")] => {
            out.vote = n.parse().ok();
            return out;
        }
        ["coin" | "coins" | "points" | "balance"] | ["my", "coin" | "coins" | "points" | "balance"] => {
            out.coins = true;
            return out;
        }
        _ => {}
    }

    if let [only] = words.as_slice() {
        if only.chars().all(|c| c == 'r') {
            out.side = Some(RED);
        } else if only.chars().all(|c| c == 'b') {
            out.side = Some(BLUE);
        }
    }
    if out.side.is_none() && !asking(&words) {
        out.side = words.iter().find_map(|w| side_of(w));
    }
    if let (None, Some(pair)) = (out.side, pair) {
        out.side = words.iter().find_map(|w| pair.iter().position(|&id| NAMES[id].contains(w)));
    }
    let first = |set: &[char]| raw.char_indices().find(|(_, c)| set.contains(c)).map(|(i, _)| i);
    let nearer = |red: Option<usize>, blue: Option<usize>| match (red, blue) {
        (None, None) => None,
        (Some(r), Some(b)) => Some(if r < b { RED } else { BLUE }),
        (Some(_), None) => Some(RED),
        (None, Some(_)) => Some(BLUE),
    };
    if out.side.is_none() {
        out.side = nearer(first(&['\u{1F534}', '\u{1F7E5}']), first(&['\u{1F535}', '\u{1F7E6}']));
    }
    if out.side.is_none() {
        out.soft = nearer(
            first(&['\u{2764}', '\u{2665}', '\u{1F339}', '\u{1F34E}', '\u{2666}']),
            first(&['\u{1F499}', '\u{1FA75}', '\u{1FAD0}', '\u{1F9CA}']),
        );
    }
    if (1..=6).contains(&words.len()) {
        out.call = call_of(&words);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIR: Option<[usize; 2]> = Some([0, 1]);

    fn mv(m: Move) -> Option<Call> {
        Some(Call::Move(m))
    }

    #[test]
    fn everyday_comments_pick_a_corner_or_a_move() {
        let cases: &[(&str, Option<usize>, Option<Call>)] = &[
            ("red", Some(RED), None), ("Red!", Some(RED), None), ("RED RED", Some(RED), None), ("red 🔥🔥", Some(RED), None),
            ("go red", Some(RED), None), ("GO BLUE", Some(BLUE), None), ("blue!!!!!", Some(BLUE), None), ("team blue", Some(BLUE), None),
            ("REDDD!!", Some(RED), None), ("blueee", Some(BLUE), None), ("r", Some(RED), None), ("🔴", Some(RED), None), ("🔵🔵", Some(BLUE), None),
            ("#TeamRed", Some(RED), None), ("bule", Some(BLUE), None), ("ＲＥＤ", Some(RED), None), ("𝗥𝗘𝗗", Some(RED), None), ("Azul", Some(BLUE), None),
            ("Scarlett!!", Some(RED), None), ("go diamond", Some(BLUE), None),
            ("red drop kick", Some(RED), mv(Move::Dropkick)), ("dropkick blue", Some(BLUE), mv(Move::Dropkick)), ("kick", None, mv(Move::Dropkick)),
            ("KICK OUT RED", Some(RED), Some(Call::KickOut)), ("body slam", None, mv(Move::Bodyslam)), ("suplex blue", Some(BLUE), mv(Move::Bodyslam)),
            ("finish her", None, mv(Move::Finisher)), ("heal her", None, mv(Move::Heal)), ("save red!", Some(RED), mv(Move::Save)),
            ("red or blue?", None, None), ("Type RED or BLUE to pick your corner. After that every comment is a cheer.", None, None),
        ];
        for (text, side, call) in cases {
            let r = read(text, PAIR);
            assert_eq!((r.side, r.call), (*side, *call), "{text}");
        }
    }

    #[test]
    fn ordinary_chatter_is_left_alone() {
        for text in ["hi", "hello from texas", "who is winning", "im bored", "hundred", "tired", "credit", "predator", "bluetooth", "redo it", "bread", "covered", "1", "2",
            "can someone explain the rules to me please"] {
            let r = read(text, PAIR);
            assert_eq!((r.side, r.soft, r.call), (None, None, None), "{text}");
        }
        assert!(read("   ", PAIR).empty);
    }

    #[test]
    fn clubs_gear_votes_and_balance() {
        assert_eq!(read("CLUB 16", PAIR).club, Some(15));
        assert_eq!(read("club 17", PAIR).club, None);
        assert_eq!(read("alt 3", PAIR).look, Some((2, true)));
        assert_eq!(read("HOME 3", PAIR).look, Some((2, false)));
        assert_eq!(read("vote 2", PAIR).vote, Some(2));
        assert!(read("my coins", PAIR).coins);
    }
}
