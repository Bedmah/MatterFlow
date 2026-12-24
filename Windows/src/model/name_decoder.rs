//! Weighted Latin → Cyrillic decoder. All parameters are embedded at build time.
//! No network, user dictionaries on disk, or background training.
use std::sync::LazyLock;
const COST: &[u8; 33 * 33 * 33] = include_bytes!("../../assets/names/trigrams.bin");
const WIDTH: usize = 6;
static LEXICON: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
    include_str!("../../assets/names/family.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect()
});

pub(super) fn lookup(key: &str) -> Option<&'static str> {
    LEXICON
        .binary_search_by_key(&key, |pair| pair.0)
        .ok()
        .map(|i| LEXICON[i].1)
}

#[derive(Clone, Default)]
struct Path {
    text: String,
    history: usize,
    score: i32,
}
impl Path {
    fn append(&mut self, c: char) {
        let id = (c as usize) - ('а' as usize) + 1;
        self.score += COST[self.history * 33 + id] as i32;
        self.history = (self.history % 33) * 33 + id;
        self.text.push(c);
    }
    fn finish(&self) -> i32 {
        self.score + COST[self.history * 33] as i32
    }
}

fn keep(paths: &mut Vec<Path>, path: Path) {
    // Paths ending in the same pair have identical future costs.
    if let Some(pos) = paths.iter().position(|p| p.history == path.history) {
        if paths[pos].score <= path.score {
            return;
        }
        paths.remove(pos);
    }
    let pos = paths.partition_point(|p| p.score <= path.score);
    if pos < WIDTH {
        paths.insert(pos, path);
        paths.truncate(WIDTH);
    }
}

pub(super) fn decode(key: &str) -> Option<String> {
    if !(3..=40).contains(&key.len()) || !key.bytes().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    let mut beams = vec![Vec::<Path>::new(); key.len() + 1];
    beams[0].push(Path::default());
    for i in 0..key.len() {
        let rest = &key[i..];
        let current = std::mem::take(&mut beams[i]);
        if current.is_empty() {
            continue;
        }
        let mut extend = |len: usize, letters: &str, penalty: i32| {
            for prev in &current {
                let mut next = prev.clone();
                next.score += penalty;
                for c in letters.chars() {
                    next.append(c);
                }
                keep(&mut beams[i + len], next);
            }
        };
        // One letter can consume multiple bytes. A small prior compensates
        // for the extra character cost of spellings such as ia and ks.
        for (src, dst, cost) in [
            ("shch", "щ", 0),
            ("sch", "щ", 8),
            ("zh", "ж", 0),
            ("kh", "х", 0),
            ("ts", "ц", 0),
            ("ch", "ч", 0),
            ("sh", "ш", 0),
            ("yu", "ю", 0),
            ("ya", "я", 0),
            ("yo", "е", 0),
            ("ye", "е", 4),
            ("ia", "я", 18),
            ("iu", "ю", 16),
            ("iy", "ий", -15),
            ("ii", "ий", -12),
            ("ei", "ей", -10),
            ("ai", "ай", -8),
            ("oi", "ой", -8),
            ("ye", "ье", -6),
            ("ie", "ье", 8),
            ("ya", "ья", 6),
            ("ia", "ья", 12),
            ("yu", "ью", 6),
            ("iu", "ью", 12),
        ] {
            if rest.starts_with(src) {
                extend(src.len(), dst, cost);
            }
        }
        let letter = match rest.as_bytes()[0] {
            b'a' => "а",
            b'b' => "б",
            b'v' => "в",
            b'g' => "г",
            b'd' => "д",
            b'e' => {
                if i == 0 {
                    extend(1, "э", 18)
                }
                "е"
            }
            b'z' => "з",
            b'i' => "и",
            b'k' => "к",
            b'l' => "л",
            b'm' => "м",
            b'n' => "н",
            b'o' => "о",
            b'p' => "п",
            b'r' => "р",
            b's' => "с",
            b't' => "т",
            b'u' => "у",
            b'f' => "ф",
            b'h' => "х",
            b'y' => {
                extend(1, "й", 0);
                "ы"
            }
            b'x' => "кс",
            b'c' => "ц",
            b'j' => "й",
            _ => continue,
        };
        extend(1, letter, 0);
        if i > 0
            && matches!(
                key.as_bytes()[i - 1],
                b'l' | b'n' | b'r' | b't' | b's' | b'd' | b'z'
            )
            && !matches!(letter, "а" | "о" | "у" | "ы" | "й")
        {
            extend(1, &format!("ь{letter}"), -6);
        }
    }
    let best = beams.last()?.iter().min_by_key(|p| p.finish())?;
    if best.text.starts_with(['ь', 'ы', 'й']) || best.text.contains("ьь") {
        return None;
    }
    let mut chars = best.text.chars();
    Some(format!(
        "{}{}",
        chars.next()?.to_uppercase(),
        chars.as_str()
    ))
}
