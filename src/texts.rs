//! The texts and formats of each language.
//!
//! `assets/texts/make.mjs` writes the files from the translations of Home Assistant. They are
//! searched where they are, so that no table takes memory and only the used one is loaded.

macro_rules! files {
    ($($language:literal)*) => {
        [$(($language, include_str!(concat!("../assets/texts/", $language, ".txt")))),*]
    };
}

/// Each language with lines of a key and its text, sorted by key.
static FILES: [(&str, &str); 64] = files! {
    "af" "ar" "bg" "bn" "bs" "ca" "cs" "cy" "da" "de" "el" "en" "en-GB" "eo" "es" "es-419" "et" "eu" "fa" "fi" "fr" "fy" "ga" "gl"
    "gsw" "he" "hi" "hr" "hu" "hy" "id" "is" "it" "ja" "ka" "ko" "lb" "lt" "lv" "mk" "ml" "nb" "nl" "nn" "pl" "pt" "pt-BR" "ro"
    "ru" "sk" "sl" "sq" "sr" "sr-Latn" "sv" "ta" "te" "th" "tr" "uk" "ur" "vi" "zh-Hans" "zh-Hant"
};

#[cfg(test)]
pub fn languages() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|f| f.0)
}

fn exactly(language: &str) -> Option<&'static str> {
    FILES.iter().find(|f| f.0.eq_ignore_ascii_case(language)).map(|f| f.1)
}

/// The texts of a language, which can have a region such as "de-AT" or "pt_BR".
pub fn of(language: &str) -> Option<&'static str> {
    let language = language.replace('_', "-");
    let main = language.split('-').next().unwrap_or_default();
    let traditional = ["zh-hant", "zh-tw", "zh-hk", "zh-mo"].iter().any(|l| language.to_ascii_lowercase().starts_with(l));
    exactly(&language).or_else(|| {
        exactly(match main {
            "no" => "nb",
            "zh" if traditional => "zh-Hant",
            "zh" => "zh-Hans",
            _ => main,
        })
    })
}

pub fn english() -> &'static str {
    exactly("en").unwrap_or_default()
}

pub fn find(texts: &'static str, key: &str) -> Option<&'static str> {
    let (mut low, mut high) = (0, texts.len());
    while low < high {
        let middle = (low + high) / 2;
        // A newline is never a part of another character.
        let start = texts.as_bytes()[..middle].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let end = texts.as_bytes()[middle..].iter().position(|b| *b == b'\n').map_or(texts.len(), |i| middle + i);
        let (found, text) = texts[start..end].split_once(' ')?;
        match key.cmp(found) {
            std::cmp::Ordering::Equal => return Some(text),
            std::cmp::Ordering::Less => high = start,
            std::cmp::Ordering::Greater => low = end + 1,
        }
    }
    None
}

/// The text that a language has for a number of things.
pub fn counted(texts: &'static str, key: &str, count: u64) -> Option<&'static str> {
    // Those above 200 repeat the last hundred.
    let index = if count < 200 { count } else { 100 + count % 100 };
    let kinds = find(texts, "plural")?;
    find(texts, &format!("{key}.{}", kinds.get(index as usize..=index as usize)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text that is missing in English would show its key in many languages.
    #[test]
    fn every_text_in_the_code_exists() {
        let call = regex_lite::Regex::new(r#"(?:format::text\(\s*[&\w.]+,|self\.text\()\s*"([a-z][^" ]*)"\s*\)"#).unwrap();
        let mut count = 0;
        let mut files = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(path).unwrap().map(|file| file.unwrap().path()));
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap();
            for found in call.captures_iter(&code) {
                assert!(find(english(), &found[1]).is_some(), "{} in {}", &found[1], path.display());
                count += 1;
            }
        }
        assert!(count > 100, "{count}");
    }

    #[test]
    fn finds_every_text_of_every_language() {
        for (language, texts) in FILES {
            let mut before = "";
            for line in texts.lines() {
                let (key, text) = line.split_once(' ').unwrap();
                assert!(before < key && !text.is_empty(), "{language}: {key}");
                assert_eq!(find(texts, key), Some(text), "{language}: {key}");
                before = key;
            }
            assert_eq!((find(texts, "aaa"), find(texts, "zzz"), find(texts, "date.")), (None, None, None));
            assert_eq!(find(texts, "plural").unwrap().len(), 200);
            for list in [("names.M", 12), ("names.B", 12), ("names.W", 7), ("names.E", 7)] {
                assert_eq!(find(texts, list.0).unwrap().split('|').count(), list.1, "{language}");
            }
        }
    }

    #[test]
    fn a_region_has_the_texts_of_its_language() {
        assert_eq!((of("de-AT"), of("pt_BR"), of("no")), (of("de"), of("pt-BR"), of("nb")));
        assert_eq!((of("zh"), of("zh-CN"), of("zh_TW"), of("zh-Hant-HK")), (of("zh-Hans"), of("zh-Hans"), of("zh-Hant"), of("zh-Hant")));
        assert!(of("zh-Hans") != of("zh-Hant"));
        assert!(of("pt-BR") != of("pt") && of("xx").is_none() && of("").is_none());
    }

    #[test]
    fn numbers_choose_their_text() {
        let days = |language, count| counted(of(language).unwrap(), "unit.day", count).unwrap();
        assert_eq!([1, 2, 5, 22, 112, 1002].map(|n| days("pl", n)), ["{n} dzień", "{n} dni", "{n} dni", "{n} dni", "{n} dni", "{n} dni"]);
        assert_eq!([1, 2, 5, 21, 11, 1021].map(|n| days("ru", n)), ["{n} день", "{n} дня", "{n} дней", "{n} день", "{n} дней", "{n} день"]);
        assert_eq!([0, 1, 2].map(|n| days("fr", n)), ["{n}\u{a0}jour", "{n}\u{a0}jour", "{n}\u{a0}jours"]);
    }

    /// Otherwise a device without other fonts shows boxes. Languages with other scripts need them.
    #[test]
    fn the_fonts_have_all_letters() {
        for file in ["Light", "Regular", "Medium", "Bold", "Italic", "BoldItalic"] {
            let data = std::fs::read(format!("assets/fonts/Roboto-{file}.ttf")).unwrap();
            let font = ttf_parser::Face::parse(&data, 0).unwrap();
            let bundled = |texts| !crate::letters::foreign(find(texts, "names.M").unwrap_or_default());
            for (language, texts) in FILES.into_iter().filter(|f| bundled(f.1)) {
                let missing: std::collections::BTreeSet<char> =
                    texts.chars().filter(|c| !c.is_control() && font.glyph_index(*c).is_none()).collect();
                assert!(missing.is_empty(), "{file} {language}: {missing:?}");
            }
        }
    }
}
