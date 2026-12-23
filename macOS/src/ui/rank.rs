//! Candidate ranking only. This module never accepts or rejects a typed word.
use std::{collections::HashMap, sync::OnceLock};

fn counts(english: bool) -> &'static HashMap<&'static str, u32> {
    static TABLES: [OnceLock<HashMap<&str, u32>>; 2] = [OnceLock::new(), OnceLock::new()];
    TABLES[english as usize].get_or_init(|| {
        let data = if english {
            include_str!("../../assets/spell/frequency-en.txt")
        } else {
            include_str!("../../assets/spell/frequency-ru.txt")
        };
        data.lines()
            .filter_map(|line| {
                let (word, n) = line.split_once(' ')?;
                Some((word, n.parse().ok()?))
            })
            .collect()
    })
}

fn key(ch: char) -> Option<(i32, i32)> {
    let rows = if ch.is_ascii() {
        ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    } else {
        ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
    };
    rows.iter().enumerate().find_map(|(i, row)| {
        row.chars()
            .position(|v| v == ch)
            .map(|x| (2 * x as i32 + i as i32, i as i32))
    })
}
fn substitution(a: char, b: char) -> f32 {
    if a == b {
        return 0.;
    }
    if matches!((a, b), ('е', 'ё') | ('ё', 'е')) {
        return 0.25;
    }
    if let (Some((ax, ay)), Some((bx, by))) = (key(a), key(b))
        && (ay - by).abs() <= 1
        && (ax - bx).abs() <= 2
    {
        return 0.68;
    }
    if "аоеияыэ".contains(a) && "аоеияыэ".contains(b) {
        return 0.84;
    }
    1.
}
// Optimal string alignment with reduced costs for neighboring keys and repeated letters.
fn distance(a: &[char], b: &[char]) -> f32 {
    let mut prev2 = vec![0.; b.len() + 1];
    let mut prev: Vec<f32> = (0..=b.len()).map(|n| n as f32).collect();
    let mut cur = prev2.clone();
    for (i, &x) in a.iter().enumerate() {
        cur[0] = (i + 1) as f32;
        for (j, &y) in b.iter().enumerate() {
            let del = if i > 0 && x == a[i - 1] { 0.55 } else { 1. };
            let add = if j > 0 && y == b[j - 1] { 0.55 } else { 1. };
            cur[j + 1] = (prev[j + 1] + del)
                .min(cur[j] + add)
                .min(prev[j] + substitution(x, y));
            if i > 0 && j > 0 && x == b[j - 1] && y == a[i - 1] {
                cur[j + 1] = cur[j + 1].min(prev2[j - 1] + 0.55)
            }
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

pub(super) fn choices(word: &str, mut list: Vec<String>, ok: impl Fn(&str) -> bool) -> Vec<String> {
    let freq = counts(word.is_ascii());
    let a: Vec<char> = word.to_lowercase().chars().collect();
    // Hunspell can omit a candidate with two missing doubled consonants.
    // Probe at most 66 local hash keys, then verify matches with the dictionary.
    if word.is_ascii() && (4..=12).contains(&a.len()) {
        for i in 0..a.len() {
            for j in i + 1..a.len() {
                let mut v = String::with_capacity(a.len() + 2);
                for (p, &ch) in a.iter().enumerate() {
                    v.push(ch);
                    if p == i || p == j {
                        v.push(ch)
                    }
                }
                if freq.contains_key(v.as_str()) && ok(&v) {
                    list.push(v)
                }
            }
        }
    }
    let caps = word.chars().all(char::is_uppercase);
    let initial = word.chars().next().is_some_and(char::is_uppercase);
    let mut ranked = Vec::new();
    for (idx, mut variant) in list.into_iter().enumerate() {
        let lower = variant.to_lowercase();
        let b: Vec<_> = lower.chars().collect();
        let count = *freq.get(lower.as_str()).unwrap_or(&0) as f32;
        let score = distance(&a, &b) - 0.073 * count.ln_1p().min(14.)
            + (idx as f32).ln_1p() * 0.045
            - if idx == 0 { 0.14 } else { 0. };
        if caps {
            variant = variant.to_uppercase()
        } else if initial && let Some(ch) = variant.chars().next() {
            variant.replace_range(..ch.len_utf8(), &ch.to_uppercase().to_string());
        }
        if variant != word {
            ranked.push((score, variant))
        }
    }
    ranked.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut best = Vec::new();
    for (_, v) in ranked {
        if !best.contains(&v) {
            best.push(v)
        }
        if best.len() == 5 {
            break;
        }
    }
    best
}
