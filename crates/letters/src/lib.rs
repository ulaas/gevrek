//! Letters as one types them, for finding things by their names: small,
//! without accents (`Müşteri` is found by `musteri`, however the file
//! system writes it), and Chinese by its sound.

use pinyin::ToPinyin;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Small letters without accents.
pub fn plain(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(text.len());
    for letter in text.nfd().filter(|letter| !is_combining_mark(*letter)) {
        // (Letters that are not an accent on another one.)
        match letter {
            'ı' => out.push('i'),
            'ß' | 'ẞ' => out.push_str("ss"),
            'ø' | 'Ø' => out.push('o'),
            'ł' | 'Ł' => out.push('l'),
            'đ' | 'Đ' => out.push('d'),
            'æ' | 'Æ' => out.push_str("ae"),
            'œ' | 'Œ' => out.push_str("oe"),
            letter => out.extend(letter.to_lowercase().filter(|one| !is_combining_mark(*one))),
        }
    }
    // (What was taken apart and has no accents is put together again: the
    // syllables of Korean.)
    out.nfc().collect()
}

/// The sounds of a text with Chinese in it: whole (`wangyiyun`), and the
/// first letters alone (`wyy`). `None` where there is none in it.
pub fn sounds(text: &str) -> Option<(String, String)> {
    if text.is_ascii() || text.chars().all(|letter| letter.to_pinyin().is_none()) {
        return None;
    }
    let (mut whole, mut first) = (String::new(), String::new());
    let mut before = ' ';
    for letter in text.chars() {
        let music = before == '音' && letter == '乐';
        before = letter;
        match letter.to_pinyin() {
            // (Said another way in "music", which many programs are.)
            Some(_) if music => {
                whole.push_str("yue");
                first.push('y');
            }
            Some(sound) => {
                whole.push_str(sound.plain());
                first.push_str(sound.first_letter());
            }
            None => {
                let letter = plain(letter.encode_utf8(&mut [0; 4]));
                whole.push_str(&letter);
                first.push_str(&letter);
            }
        }
    }
    Some((whole, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_do_not_count() {
        assert_eq!(plain("MÜŞTERİ Çağrısı"), "musteri cagrisi");
        // (As macOS writes a file's name, and as the others do.)
        assert_eq!(plain("Cafe\u{301}"), plain("Caf\u{e9}"));
        assert_eq!(plain("Straße Łódź Ærø"), "strasse lodz aero");
        assert_eq!(plain("한글 Ελλάδα"), "한글 ελλαδα");
        assert_eq!(plain("Plain.TXT"), "plain.txt");
    }

    #[test]
    fn chinese_is_found_by_its_sound() {
        let (whole, first) = sounds("网易云").unwrap();
        assert_eq!((whole.as_str(), first.as_str()), ("wangyiyun", "wyy"));
        let (whole, first) = sounds("QQ音乐").unwrap();
        assert_eq!((whole.as_str(), first.as_str()), ("qqyinyue", "qqyy"));
        assert_eq!(sounds("Firefox"), None);
        assert_eq!(sounds("Müller"), None);
    }
}
