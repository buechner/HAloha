//! The letters of the keyboard on the screen, as they are usual for a language.

use crate::Typing;
use crate::hangul::Hangul;
use slint::platform::Key;
use slint::{ModelRc, SharedString, VecModel};
use std::cell::RefCell;

/// Three rows of letters, and those that are on a page of their own.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    rows: [&'static str; 3],
    more: [&'static str; 3],
    /// What the shift key shows in scripts without capital letters.
    second: Option<[&'static str; 3]>,
}

const ENGLISH: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const CENTRAL: [&str; 3] = ["qwertzuiop", "asdfghjkl", "yxcvbnm"];

fn layout(language: &str) -> Layout {
    let language = language.replace('_', "-").to_lowercase();
    let main = language.split('-').next().unwrap_or_default();
    // Languages with other scripts also need Latin letters, such as for codes.
    let other = |rows| Layout { rows, more: ENGLISH, second: None };
    let with = |rows, more| Layout { rows, more: [more, "", ""], second: None };
    let own = |rows, second| Layout { rows, more: ENGLISH, second: Some(second) };
    match main {
        "ar" => own(["ضصثقفغعهخحجدأ", "شسيبلاتنمكطذإ", "ئءؤرىةوزظآ"], ["\u{64b}\u{64c}\u{64d}\u{64e}\u{64f}\u{650}\u{651}\u{652}", "ـ؛", ""]),
        // The last letter is an invisible one, which keeps the letters beside it apart.
        "fa" => own(["ضصثقفغعهخحجچآ", "شسیبلاتنمکگئ", "ظطزژرذدپو\u{200c}"], ["أإؤةيك\u{654}", "ء\u{64b}\u{64c}\u{64d}\u{64e}\u{64f}\u{650}\u{651}\u{652}", "ـ؛"]),
        "ur" => own(["قوعرتےءیہپ", "اسدفگھجکل", "زشچطبنم"], ["ؤژڑٹئۃۂأ\u{654}", "آصڈغحضخ\u{651}", "ذثظںي؛"]),
        "he" => own(["קראטוןםפ", "שדגכעיחלךף", "זסבהנמצתץ"], ["", "", ""]),
        "ka" => own(["ქწერტყუიოპღჭ", "ასდფგჰჯკლთშძ", "ზხცვბნმჩჟ"], ["", "", ""]),
        "hy" => Layout {
            rows: ["քոեռտըւիօպխծշ", "ասդֆգհյկլթփձջ", "զղցվբնմէրչ"],
            more: [ENGLISH[0], "asdfghjklճժև", ENGLISH[2]],
            second: None,
        },
        "th" => own(["ุไำพะัีรนยบลค", "ฟหกดเ้่าสวงตจ", "ผปแอิืทมใข"], ["ๆึภถชธ๊ณญฐฎฑฯ", "ฤฆฏโฌ็๋ษศซฝํ", "ฉฮฺ์ฒฬฦๅ฿"]),
        "hi" => own(["ौैाीूबहगदजड़", "ोे्िुपरकतचटॉ", "ृंमनवलसय"], ["औऐआईऊभङघधझढञ", "ओएअइउफऱखथछठऑ", "ऋँणशषळः।"]),
        "bn" => own(["ৌৈাীূবহগদজড়", "োে্িুপরকতচট", "ৃংমনলসয"], ["ঔঐআঈঊভঙঘধঝঢঞ", "ওএঅইউফখথছঠ", "ঋঁণশষঃৎ।"]),
        "ta" => own(["ௌைாீூொஹஜஞஙள", "ோே்ிுபரகதசட", "ெமனவலஸயந"], ["ஔஐஆஈஊஒ", "ஓஏஅஇஉழறண", "எஃஷ"]),
        "te" => own(["ౌైాీూబహగదజడొ", "ోే్ిుపరకతచట", "ెంమనవలసయ"], ["ఔఐఆఈఊభఙఘధఝఢఒ", "ఓఏఅఇఉఫఱఖథఛఠఋ", "ఎఁణళశషఃఞృ"]),
        "ml" => own(["ൗൈാീൂബഹഗദജഡൊർ", "ോേ്ിുപരകതചടഞൽ", "െംമനവലസയറൻ"], ["ഔഐആഈഊഭങഘധഝഢഒ", "ഓഏഅഇഉഫൃഖഥഛഠഋ", "എണളഴശഷഃൾൺ"]),
        "ko" => own(["ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "ㅋㅌㅊㅍㅠㅜㅡ"], ["ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "ㅋㅌㅊㅍㅠㅜㅡ"]),
        "sr" if language != "sr-latn" => other(["љњертзуиопшђ", "асдфгхјклчћж", "џцвбнм"]),
        "bg" => other(["явертъуиопшщ", "асдфгхйклю", "зьцжбнмч"]),
        "el" => Layout {
            rows: ["ςερτυθιοπέύί", "ασδφγηξκλάήό", "ζχψωβνμώϊ"],
            more: [ENGLISH[0], "asdfghjklΐ", "zxcvbnmϋΰ"],
            second: None,
        },
        "mk" => other(["љњертзуиопшѓ", "асдфгхјклчќж", "ѕџцвбнм"]),
        "ru" => other(["йцукенгшщзхъ", "фывапролджэё", "ячсмитьбю"]),
        "uk" => other(["йцукенгшщзхї", "фівапролджєґ", "ячсмитьбю"]),
        "de" => with(["qwertzuiopü", "asdfghjklöä", "yxcvbnmß"], ""),
        "gsw" | "lb" => with(["qwertzuiopü", "asdfghjklöä", "yxcvbnm"], "éèëêàâçîô"),
        "bs" | "hr" | "sl" | "sr" => with(["qwertzuiopšđ", "asdfghjklčćž", "yxcvbnm"], ""),
        "cs" => Layout { rows: CENTRAL, more: ["ěščřžýáíé", "úůóďťň", ""], second: None },
        "sk" => Layout { rows: CENTRAL, more: ["ľščťžýáíé", "úäôňďĺŕó", ""], second: None },
        "hu" => with(["qwertzuiopőú", "asdfghjkléáű", "yxcvbnmöü"], "óí"),
        "sq" => with(["qwertzuiopç", "asdfghjklë", "yxcvbnm"], ""),
        "da" => with(["qwertyuiopå", "asdfghjklæø", "zxcvbnm"], ""),
        "nb" | "nn" | "no" => with(["qwertyuiopå", "asdfghjkløæ", "zxcvbnm"], ""),
        "fi" | "sv" => with(["qwertyuiopå", "asdfghjklöä", "zxcvbnm"], ""),
        "et" => with(["qwertyuiopüõ", "asdfghjklöä", "zxcvbnm"], "šž"),
        "is" => with(["qwertyuiopð", "asdfghjklæ", "zxcvbnmþ"], "áéíóúýö"),
        "es" | "eu" | "gl" => with(["qwertyuiop", "asdfghjklñ", "zxcvbnm"], "áéíóúüç¿¡"),
        "ca" => Layout { rows: ["qwertyuiop", "asdfghjklç", "zxcvbnm"], more: ["àèéíòóúïü", "·ñ¿¡", ""], second: None },
        "pt" => Layout { rows: ["qwertyuiop", "asdfghjklç", "zxcvbnm"], more: ["ãõáéíóú", "âêôàü", ""], second: None },
        "ro" => with(["qwertyuiopăî", "asdfghjklșț", "zxcvbnmâ"], ""),
        "tr" => with(["qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç"], "âîû"),
        "fr" => Layout { rows: ["azertyuiop", "qsdfghjklm", "wxcvbn"], more: ["éèêëàâ", "çùûüîïô", "œæÿ"], second: None },
        "it" => with(ENGLISH, "àèéìîòù"),
        "pl" => with(ENGLISH, "ąćęłńóśźż"),
        "lt" => with(ENGLISH, "ąčęėįšųūž"),
        "lv" => Layout { rows: ENGLISH, more: ["āčēģīķļ", "ņšūž", ""], second: None },
        "vi" => Layout { rows: ENGLISH, more: ["ăâđêôơư", "áàảãạ", "éèíìóòúù"], second: None },
        "nl" | "af" | "fy" => Layout { rows: ENGLISH, more: ["éèëêïîó", "öôúüûâ", ""], second: None },
        "cy" => with(ENGLISH, "âêîôûŵŷ"),
        "ga" => with(ENGLISH, "áéíóú"),
        "eo" => with(ENGLISH, "ĉĝĥĵŝŭ"),
        _ => with(ENGLISH, ""),
    }
}

fn model(rows: [&str; 3]) -> ModelRc<ModelRc<SharedString>> {
    let keys = |row: &str| ModelRc::new(VecModel::from_iter(row.chars().map(|c| SharedString::from(String::from(c)))));
    ModelRc::new(VecModel::from_iter(rows.map(keys)))
}

/// The keyboard is as wide as its longest row. The last one has wide keys beside it.
fn columns(layout: &Layout) -> usize {
    let pages = [Some(layout.rows), Some(layout.more), layout.second];
    let widths = pages.into_iter().flatten().map(|page| {
        let [a, b, c] = page.map(|row| row.chars().count());
        a.max(b).max(c + 3)
    });
    widths.max().unwrap_or(0).max(10)
}

/// Signs that belong to another letter are shown with a circle or a line in its place.
fn label(letter: &str) -> SharedString {
    match letter.chars().next() {
        // Characters that several scripts share find no font alone, but do after an invisible Arabic one.
        Some(c @ '\u{60c}'..='\u{654}') => format!("\u{61c}{}{letter}", if is_sign(c) { "ـ" } else { "" }).into(),
        Some('।') => "|".into(),
        Some(c) if is_sign(c) => format!("\u{25cc}{letter}").into(),
        _ => letter.into(),
    }
}

fn is_sign(c: char) -> bool {
    match c as u32 {
        0x64b..=0x654 => true,
        // The scripts of India have the same order.
        0x900..=0xd7f => matches!(c as u32 & 0x7f, 0x00..=0x03 | 0x3c | 0x3e..=0x4d | 0x57) && c != 'ஃ',
        0xe31 | 0xe34..=0xe3a | 0xe47..=0xe4e => true,
        _ => false,
    }
}

pub fn set(typing: &Typing, language: &str) {
    let layout = layout(language);
    let Layout { rows, more, second } = layout;
    let main = language.split(['-', '_']).next().unwrap_or_default();
    typing.set_letters(model(rows));
    typing.set_more(model(more));
    typing.set_columns(columns(&layout) as i32);
    typing.set_cased(second.is_none());
    typing.set_has_second(second.is_some_and(|rows| rows.concat() != ""));
    typing.set_second(model(second.unwrap_or_default()));
    typing.on_label(|letter| label(&letter));
    typing.set_more_label(if more[0] == ENGLISH[0] { "abc".into() } else { more[0].chars().take(2).collect::<String>().into() });
    let home = match main {
        "el" => "ΑΒΓ",
        "ar" => "أبج",
        "fa" => "الفبا",
        "ur" => "ابپ",
        "he" => "אבג",
        "hy" => "ԱԲԳ",
        "ka" => "აბგ",
        "th" => "กขค",
        "hi" => "कखग",
        "bn" => "কখগ",
        "ta" => "கஙச",
        "te" => "కఖగ",
        "ml" => "കഖഗ",
        "ko" => "가나다",
        _ if more[0] == ENGLISH[0] => "АБВ",
        _ => "ABC",
    };
    typing.set_home_label(home.into());
    typing.set_comma(if ["ar", "fa", "ur"].contains(&main) { "،" } else { "," }.into());
    typing.set_question(if ["ar", "fa", "ur"].contains(&main) { "؟" } else { "?" }.into());
    typing.set_stop(match main { "ur" => "۔", "hy" => "։", _ => "." }.into());
    // Turkish has an "i" with a dot also as a capital letter.
    typing.set_dotted(main == "tr");
}

thread_local! {
    /// The syllable that is being written. `None` while its letters are sent to the field.
    static HANGUL: RefCell<Option<Hangul>> = RefCell::new(Some(Hangul::default()));
}

/// The cursor is somewhere else, so that the next letter starts a new syllable.
pub fn moved() {
    HANGUL.with_borrow_mut(|h| if let Some(h) = h { h.clear() });
}

/// Sends a key to the field. Korean letters replace the unfinished syllable before them.
pub fn press(text: &str, send: impl Fn(SharedString)) {
    let back = SharedString::from(Key::Backspace);
    // Nobody else is typing meanwhile, so this is always there.
    let mut hangul = HANGUL.take().unwrap_or_default();
    let (remove, add) = if text == back.as_str() { hangul.back() } else { hangul.press(text) };
    (0..remove).for_each(|_| send(back.clone()));
    add.chars().for_each(|c| send(SharedString::from(c)));
    HANGUL.set(Some(hangul));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts;

    /// Keys must not get too narrow.
    #[test]
    fn every_language_fits() {
        for language in texts::languages() {
            let layout = layout(language);
            assert!(columns(&layout) <= 13, "{language}: {}", columns(&layout));
            for rows in [layout.rows, layout.second.unwrap_or_default()] {
                let mut all: Vec<char> = rows.concat().chars().collect();
                all.sort_unstable();
                let count = all.len();
                all.dedup();
                assert_eq!(all.len(), count, "{language} has a letter twice");
            }
        }
    }

    /// Whoever sees a word should be able to write it.
    #[test]
    fn every_language_has_its_letters() {
        let others = |l: &&str| !["vi", "ja", "ko"].contains(l) && !l.starts_with("zh");
        for language in texts::languages().filter(others) {
            let file = texts::of(language).unwrap();
            let Layout { rows, more, second } = layout(language);
            let known: String = rows.concat() + &more.concat() + &second.unwrap_or_default().concat() + &ENGLISH.concat();
            let names = ["names.M", "names.W"].map(|key| texts::find(file, key).unwrap().to_lowercase()).concat();
            let missing: Vec<char> = names.chars().filter(|c| (c.is_alphabetic() || is_sign(*c)) && !known.contains(*c)).collect();
            assert!(missing.is_empty(), "{language}: {missing:?}");
        }
    }

    #[test]
    fn knows_regions_and_scripts() {
        assert_eq!(layout("de-AT"), layout("de"));
        assert!(layout("sr") != layout("sr-Latn") && layout("sr-Latn") == layout("hr") && layout("ja") == layout("en"));
    }
}
