//! Words as people say them, in English and Arabic: made plain, so that two
//! ways of writing one word are one word.

/// Lower case, no signs, one space; Arabic without its short vowels and with
/// one form of alif, yaa and taa marbuta.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            '\u{064b}'..='\u{0652}' | '\u{0670}' | '\u{0640}' | '\u{200e}' | '\u{200f}' | '\u{0307}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            '’' | '\'' => continue,
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            c => c,
        };
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

pub fn tokens(folded: &str) -> Vec<String> {
    folded.split(' ').filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Mostly Arabic letters?
pub fn arabic(s: &str) -> bool {
    let ar = s.chars().filter(|c| ('\u{0600}'..='\u{06ff}').contains(c)).count();
    ar * 2 > s.chars().filter(|c| c.is_alphabetic()).count()
}

/// As `has` for what was said, and Arabic words may carry their "it", "and"
/// and "to" with them.
pub fn speaks(said: &str, all: &[&str]) -> bool {
    let f = fold(said);
    let words = tokens(&f);
    all.iter().any(|a| if a.is_ascii() { has(&f, &[a]) } else { words.iter().any(|w| w.contains(&fold(a))) })
}

/// The folded text holds one of these words or phrases, as whole words.
/// Arabic writes "and", "with", "the" on to the word: those are allowed.
pub fn has(folded: &str, words: &[&str]) -> bool {
    let padded = format!(" {folded} ");
    words.iter().any(|w| {
        let w = fold(w);
        padded.contains(&format!(" {w} "))
            || (arabic(&w) && ["و", "ف", "ب", "ال", "وال", "بال", "لل"].iter().any(|p| padded.contains(&format!(" {p}{w} "))))
    })
}

/// How a word sounds, roughly, in Latin or Arabic letters: "Lena", "Lina"
/// and "لينا" are the same. Vowels and h do not count.
fn sound(word: &str) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for c in fold(word).chars() {
        let k = match c {
            'b' | 'p' | 'f' | 'v' | 'ب' | 'ف' | 'پ' | 'ڤ' => 1,
            'c' | 'g' | 'j' | 'k' | 'q' | 's' | 'x' | 'z' | 'ج' | 'ك' | 'ق' | 'س' | 'ص' | 'ش' | 'ز' | 'غ' | 'خ' => 2,
            'd' | 't' | 'د' | 'ت' | 'ط' | 'ض' | 'ذ' | 'ظ' | 'ث' => 3,
            'l' | 'ل' => 4,
            'm' | 'n' | 'م' | 'ن' => 5,
            'r' | 'ر' => 6,
            _ => continue,
        };
        if out.last() != Some(&k) {
            out.push(k);
        }
    }
    out
}

/// Was this name spoken? Heard names are never written quite right.
pub fn spoken(name: &[String], said: &str) -> bool {
    let said = tokens(&fold(said));
    name.iter().any(|n| {
        let s = sound(n);
        said.iter().any(|w| {
            // "بلينا" is "with Lina".
            let bare = w.strip_prefix(['ب', 'و', 'ل', 'ف']).unwrap_or(w);
            w == n || bare == n || (s.len() >= 2 && (sound(w) == s || sound(bare) == s))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_written_two_ways_is_one() {
        assert_eq!(fold("  Don’t   STOP! "), "dont stop");
        assert_eq!(fold("أَرْسِل الرسالةَ"), "ارسل الرساله");
        assert!(has(&fold("احذف الملف والصورة"), &["صورة"]) && !has("unfollow her", &["follow"]));
        assert!(arabic("افتح Chrome الآن") && !arabic("open chrome"));
    }
}
