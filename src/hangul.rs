//! Korean letters are typed one after the other, but written together as syllables.

const LEADS: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const VOWELS: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
const TAILS: &str = "ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
/// Two letters that become one within a syllable.
const PAIRS: &str = "ㅗㅏㅘ ㅗㅐㅙ ㅗㅣㅚ ㅜㅓㅝ ㅜㅔㅞ ㅜㅣㅟ ㅡㅣㅢ ㄱㅅㄳ ㄴㅈㄵ ㄴㅎㄶ ㄹㄱㄺ ㄹㅁㄻ ㄹㅂㄼ ㄹㅅㄽ ㄹㅌㄾ ㄹㅍㄿ ㄹㅎㅀ ㅂㅅㅄ";

fn find(letters: &str, c: char) -> Option<u32> {
    letters.chars().position(|l| l == c).map(|i| i as u32)
}

fn is_vowel(c: Option<&char>) -> bool {
    c.is_some_and(|c| find(VOWELS, *c).is_some())
}

fn pair(a: char, b: Option<&char>) -> Option<char> {
    let start: String = [a, *b?].iter().collect();
    PAIRS.split(' ').find_map(|p| p.strip_prefix(start.as_str())?.chars().next())
}

/// Takes the first syllable from the letters, and tells how many of them it has.
fn syllable(keys: &[char]) -> Option<(char, usize)> {
    let first = *keys.first()?;
    let vowel = |at: usize| match pair(keys[at], keys.get(at + 1)) {
        Some(both) => (both, at + 2),
        None => (keys[at], at + 1),
    };
    if is_vowel(Some(&first)) {
        return Some(vowel(0));
    }
    let Some(lead) = find(LEADS, first).filter(|_| is_vowel(keys.get(1))) else { return Some((first, 1)) };
    let (middle, mut end) = vowel(1);
    let mut code = 0xac00 + (lead * 21 + find(VOWELS, middle)?) * 28;
    // The last letter before a vowel starts the next syllable.
    if let Some(tail) = keys.get(end).and_then(|c| find(TAILS, *c)).filter(|_| !is_vowel(keys.get(end + 1))) {
        let both = pair(keys[end], keys.get(end + 1)).and_then(|c| find(TAILS, c)).filter(|_| !is_vowel(keys.get(end + 2)));
        code += both.unwrap_or(tail) + 1;
        end += if both.is_some() { 2 } else { 1 };
    }
    Some((char::from_u32(code)?, end))
}

/// The letters of the last syllable, which still can change.
#[derive(Default)]
pub struct Hangul {
    keys: Vec<char>,
}

impl Hangul {
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// How many characters before the cursor have to go, and what comes instead.
    pub fn press(&mut self, text: &str) -> (usize, String) {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if ('ㄱ'..='ㅣ').contains(&c) => {
                let shown = usize::from(!self.keys.is_empty());
                self.keys.push(c);
                let mut out = String::new();
                while let Some((c, count)) = syllable(&self.keys) {
                    out.push(c);
                    if count == self.keys.len() {
                        break;
                    }
                    self.keys.drain(..count);
                }
                (shown, out)
            }
            _ => {
                self.clear();
                (0, text.into())
            }
        }
    }

    /// Takes back the last letter, or a whole character if it is finished.
    pub fn back(&mut self) -> (usize, String) {
        self.keys.pop();
        (1, syllable(&self.keys).map(|(c, _)| c.into()).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a field shows after some keys. `<` deletes.
    fn typed(keys: &str) -> String {
        let (mut hangul, mut text) = (Hangul::default(), String::new());
        for key in keys.chars() {
            let (remove, add) = if key == '<' { hangul.back() } else { hangul.press(&key.to_string()) };
            text = text.chars().take(text.chars().count() - remove).collect();
            text += &add;
        }
        text
    }

    #[test]
    fn letters_become_syllables() {
        for (keys, text) in [
            ("ㅎㅏㄴㄱㅡㄹ", "한글"),
            ("ㅇㅜㅇㅠ ㅅㅏㄱㅣ", "우유 사기"),
            // The end of a syllable moves to the next one.
            ("ㄱㅏㅂㅅㅣ", "갑시"),
            ("ㄱㅏㅂㅅ", "값"),
            ("ㄱㅏㅂㅅㅇㅣ", "값이"),
            ("ㅇㅣㅆㅇㅓㅇㅛ", "있어요"),
            ("ㅇㅗㅣㄱㅗㅏ", "외과"),
            ("ㄷㅏㄹㄱ ㄷㅏㄹㄱㅏ", "닭 달가"),
            // No syllable ends with this letter.
            ("ㅂㅏㅃㅏ", "바빠"),
            ("ㅋㅋ!2ㅠㅠ", "ㅋㅋ!2ㅠㅠ"),
        ] {
            assert_eq!(typed(keys), text);
        }
    }

    #[test]
    fn deletes_letter_by_letter() {
        assert_eq!(typed("ㄷㅏㄹㄱ<"), "달");
        assert_eq!(typed("ㅎㅏㄴㄱㅡㄹ<<"), "한ㄱ");
        assert_eq!(typed("ㅎㅏㄴㄱㅡㄹ<<<"), "한");
        assert_eq!(typed("ㅎㅏㄴㄱㅡㄹ<<<<"), "");
        assert_eq!(typed("ㅎㅏㄴㄱㅡㄹ<<<ㅏ"), "한ㅏ");
    }
}
