//! The letters of the keyboard on the screen, as they are usual for a language.

use crate::Typing;
use slint::{ModelRc, SharedString, VecModel};

/// Three rows of letters, and those that are on a page of their own.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    rows: [&'static str; 3],
    more: [&'static str; 3],
}

const ENGLISH: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const CENTRAL: [&str; 3] = ["qwertzuiop", "asdfghjkl", "yxcvbnm"];

fn layout(language: &str) -> Layout {
    let language = language.replace('_', "-").to_lowercase();
    let main = language.split('-').next().unwrap_or_default();
    // Languages with other scripts also need Latin letters, such as for codes.
    let other = |rows| Layout { rows, more: ENGLISH };
    let with = |rows, more| Layout { rows, more: [more, "", ""] };
    match main {
        "sr" if language != "sr-latn" => other(["љњертзуиопшђ", "асдфгхјклчћж", "џцвбнм"]),
        "bg" => other(["явертъуиопшщ", "асдфгхйклю", "зьцжбнмч"]),
        "el" => Layout {
            rows: ["ςερτυθιοπέύί", "ασδφγηξκλάήό", "ζχψωβνμώϊ"],
            more: [ENGLISH[0], "asdfghjklΐ", "zxcvbnmϋΰ"],
        },
        "mk" => other(["љњертзуиопшѓ", "асдфгхјклчќж", "ѕџцвбнм"]),
        "ru" => other(["йцукенгшщзхъ", "фывапролджэё", "ячсмитьбю"]),
        "uk" => other(["йцукенгшщзхї", "фівапролджєґ", "ячсмитьбю"]),
        "de" => with(["qwertzuiopü", "asdfghjklöä", "yxcvbnmß"], ""),
        "gsw" | "lb" => with(["qwertzuiopü", "asdfghjklöä", "yxcvbnm"], "éèëêàâçîô"),
        "bs" | "hr" | "sl" | "sr" => with(["qwertzuiopšđ", "asdfghjklčćž", "yxcvbnm"], ""),
        "cs" => Layout { rows: CENTRAL, more: ["ěščřžýáíé", "úůóďťň", ""] },
        "sk" => Layout { rows: CENTRAL, more: ["ľščťžýáíé", "úäôňďĺŕó", ""] },
        "hu" => with(["qwertzuiopőú", "asdfghjkléáű", "yxcvbnmöü"], "óí"),
        "sq" => with(["qwertzuiopç", "asdfghjklë", "yxcvbnm"], ""),
        "da" => with(["qwertyuiopå", "asdfghjklæø", "zxcvbnm"], ""),
        "nb" | "nn" | "no" => with(["qwertyuiopå", "asdfghjkløæ", "zxcvbnm"], ""),
        "fi" | "sv" => with(["qwertyuiopå", "asdfghjklöä", "zxcvbnm"], ""),
        "et" => with(["qwertyuiopüõ", "asdfghjklöä", "zxcvbnm"], "šž"),
        "is" => with(["qwertyuiopð", "asdfghjklæ", "zxcvbnmþ"], "áéíóúýö"),
        "es" | "eu" | "gl" => with(["qwertyuiop", "asdfghjklñ", "zxcvbnm"], "áéíóúüç¿¡"),
        "ca" => Layout { rows: ["qwertyuiop", "asdfghjklç", "zxcvbnm"], more: ["àèéíòóúïü", "·ñ¿¡", ""] },
        "pt" => Layout { rows: ["qwertyuiop", "asdfghjklç", "zxcvbnm"], more: ["ãõáéíóú", "âêôàü", ""] },
        "ro" => with(["qwertyuiopăî", "asdfghjklșț", "zxcvbnmâ"], ""),
        "tr" => with(["qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç"], "âîû"),
        "fr" => Layout { rows: ["azertyuiop", "qsdfghjklm", "wxcvbn"], more: ["éèêëàâ", "çùûüîïô", "œæÿ"] },
        "it" => with(ENGLISH, "àèéìîòù"),
        "pl" => with(ENGLISH, "ąćęłńóśźż"),
        "lt" => with(ENGLISH, "ąčęėįšųūž"),
        "lv" => Layout { rows: ENGLISH, more: ["āčēģīķļ", "ņšūž", ""] },
        "vi" => Layout { rows: ENGLISH, more: ["ăâđêôơư", "áàảãạ", "éèíìóòúù"] },
        "nl" | "af" | "fy" => Layout { rows: ENGLISH, more: ["éèëêïîó", "öôúüûâ", ""] },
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

pub fn set(typing: &Typing, language: &str) {
    let Layout { rows, more } = layout(language);
    typing.set_letters(model(rows));
    typing.set_more(model(more));
    typing.set_more_label(if more[0] == ENGLISH[0] { "abc".into() } else { more[0].chars().take(2).collect::<String>().into() });
    typing.set_home_label(if more[0] != ENGLISH[0] { "ABC" } else if language.starts_with("el") { "ΑΒΓ" } else { "АБВ" }.into());
    // Turkish has an "i" with a dot also as a capital letter.
    typing.set_dotted(language.starts_with("tr"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts;

    /// Rows need room for the wide keys beside them.
    #[test]
    fn every_language_fits() {
        for language in texts::languages() {
            let Layout { rows, more } = layout(language);
            let columns = rows[0].chars().count();
            for page in [rows, more] {
                let lengths = page.map(|r| r.chars().count());
                assert!(lengths[0] <= columns && lengths[1] <= columns && lengths[2] + 3 <= columns.max(11), "{language}: {page:?}");
            }
            let mut all: Vec<char> = rows.concat().chars().collect();
            all.sort_unstable();
            let count = all.len();
            all.dedup();
            assert_eq!(all.len(), count, "{language} has a letter twice");
        }
    }

    /// Whoever sees a word should be able to write it.
    #[test]
    fn every_language_has_its_letters() {
        let bundled = |file| !crate::letters::foreign(texts::find(file, "names.M").unwrap());
        for language in texts::languages().filter(|l| *l != "vi" && bundled(texts::of(l).unwrap())) {
            let file = texts::of(language).unwrap();
            let Layout { rows, more } = layout(language);
            let known: String = rows.concat() + &more.concat() + &ENGLISH.concat();
            let names = ["names.M", "names.W"].map(|key| texts::find(file, key).unwrap().to_lowercase()).concat();
            let missing: Vec<char> = names.chars().filter(|c| c.is_alphabetic() && !known.contains(*c)).collect();
            assert!(missing.is_empty(), "{language}: {missing:?}");
        }
    }

    #[test]
    fn knows_regions_and_scripts() {
        assert_eq!(layout("de-AT"), layout("de"));
        assert!(layout("sr") != layout("sr-Latn") && layout("sr-Latn") == layout("hr") && layout("ja") == layout("en"));
    }
}
