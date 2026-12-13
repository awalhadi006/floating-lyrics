use std::borrow::Cow;

use pinyin::ToPinyin;

/// Baris Jepang/Korea/Tionghoa -> romanisasi. Teks lain dibiarkan apa adanya.
pub fn line(text: &str) -> Cow<'_, str> {
    if text.is_empty() {
        return Cow::Borrowed(text);
    }
    if text.chars().any(is_hangul) {
        return Cow::Owned(hangul_to_latin(text));
    }
    // Kana pasti Jepang. Kanji saja ambigu (Jepang/Tionghoa), jadi dipakai
    // pinyin; lirik Jepang normal selalu membawa kana.
    if text.chars().any(is_kana) {
        return Cow::Owned(kakasi::convert(text).romaji);
    }
    if text.chars().any(is_han) {
        return Cow::Owned(han_to_pinyin(text));
    }
    Cow::Borrowed(text)
}

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_kana(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c)
}

fn is_han(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

/// Han -> pinyin bernada, satu suku kata per karakter. Karakter lain
/// (spasi, tanda baca, latin) diteruskan apa adanya.
fn han_to_pinyin(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut prev_pinyin = false;
    for ch in text.chars() {
        match ch.to_pinyin() {
            Some(p) => {
                if prev_pinyin {
                    out.push(' ');
                }
                out.push_str(p.with_tone());
                prev_pinyin = true;
            }
            None => {
                out.push(ch);
                prev_pinyin = false;
            }
        }
    }
    out
}

const INITIAL: [&str; 19] = [
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
    "p", "h",
];
const VOWEL: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
    "we", "wi", "yu", "eu", "ui", "i",
];
const FINAL: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p",
    "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

/// Hangul -> Revised Romanization per suku kata, tanpa aturan asimilasi.
/// Karakter non-Hangul (spasi, tanda baca, latin) diteruskan apa adanya.
fn hangul_to_latin(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        if is_hangul(ch) {
            let idx = (code - 0xAC00) as usize;
            out.push_str(INITIAL[idx / 588]);
            out.push_str(VOWEL[(idx % 588) / 28]);
            out.push_str(FINAL[idx % 28]);
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_kanji_and_kana() {
        assert_eq!(line("こんにちは世界!").as_ref(), "konnichiha sekai!");
    }

    #[test]
    fn leaves_latin_untouched() {
        assert_eq!(line("hello world").as_ref(), "hello world");
        assert_eq!(line("").as_ref(), "");
    }

    #[test]
    fn converts_hangul() {
        assert_eq!(line("안녕하세요").as_ref(), "annyeonghaseyo");
        assert_eq!(line("사랑해").as_ref(), "saranghae");
        assert_eq!(line("밤 하늘").as_ref(), "bam haneul");
    }

    #[test]
    fn converts_han_to_tone_pinyin() {
        assert_eq!(line("我爱你").as_ref(), "wǒ ài nǐ");
        assert_eq!(line("你好，世界").as_ref(), "nǐ hǎo，shì jiè");
    }

    #[test]
    fn leaves_other_scripts_untouched() {
        assert_eq!(line("Привет").as_ref(), "Привет");
        assert_eq!(line("สวัสดี").as_ref(), "สวัสดี");
    }
}
