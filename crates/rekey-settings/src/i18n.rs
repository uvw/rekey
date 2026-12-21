//! Rekey's user-facing strings in each language. Every `i18n/<code>.json` file is one
//! language, named by its own `language.name` key and compiled into the executable. The
//! settings page and the tray read the same files. English fills any key a file lacks.

use std::collections::BTreeMap;
use std::sync::OnceLock;

type Table = BTreeMap<String, String>;

/// The language files, by code.
const FILES: &[(&str, &str)] = &[
    ("ar", include_str!("i18n/ar.json")),
    ("de", include_str!("i18n/de.json")),
    ("en", include_str!("i18n/en.json")),
    ("es", include_str!("i18n/es.json")),
    ("fa", include_str!("i18n/fa.json")),
    ("fr", include_str!("i18n/fr.json")),
    ("he", include_str!("i18n/he.json")),
    ("id", include_str!("i18n/id.json")),
    ("it", include_str!("i18n/it.json")),
    ("ja", include_str!("i18n/ja.json")),
    ("ko", include_str!("i18n/ko.json")),
    ("pl", include_str!("i18n/pl.json")),
    ("pt-BR", include_str!("i18n/pt-BR.json")),
    ("ru", include_str!("i18n/ru.json")),
    ("tr", include_str!("i18n/tr.json")),
    ("uk", include_str!("i18n/uk.json")),
    ("zh-Hans", include_str!("i18n/zh-Hans.json")),
    ("zh-Hant", include_str!("i18n/zh-Hant.json")),
];

/// The pseudo-language debug builds add, under the code Windows uses for it.
pub const PSEUDO: &str = "qps-ploc";

/// Languages written right to left.
const RIGHT_TO_LEFT: &[&str] = &["ar", "fa", "he"];

fn parse(code: &str, text: &str) -> Table {
    serde_json::from_str(text).unwrap_or_else(|e| panic!("i18n/{code}.json isn't valid: {e}"))
}

/// Every language's own strings, without the English fallback.
fn tables() -> &'static BTreeMap<&'static str, Table> {
    static TABLES: OnceLock<BTreeMap<&'static str, Table>> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut tables: BTreeMap<&str, Table> = FILES
            .iter()
            .map(|(code, text)| (*code, parse(code, text)))
            .collect();
        if cfg!(debug_assertions) {
            let english = &tables["en"];
            let mut fake: Table = english
                .iter()
                .map(|(k, v)| (k.clone(), pseudo(v)))
                .collect();
            fake.insert("language.name".into(), "Pseudo".into());
            tables.insert(PSEUDO, fake);
        }
        tables
    })
}

/// `text` with its letters accented and padded by about 40%, for spotting strings that skip
/// the lookup and layouts that clip longer languages. Placeholders stay as they are.
pub fn pseudo(text: &str) -> String {
    const PLAIN: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const ACCENTED: &str = "åƀçđéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇĐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ";
    let mut out = String::from("[");
    let mut in_placeholder = false;
    for c in text.chars() {
        match c {
            '{' => in_placeholder = true,
            '}' => in_placeholder = false,
            _ => {}
        }
        let accented = (!in_placeholder)
            .then(|| PLAIN.find(c))
            .flatten()
            .and_then(|i| ACCENTED.chars().nth(i));
        out.push(accented.unwrap_or(c));
    }
    let padding = (text.chars().count() * 2).div_ceil(5);
    out.extend(std::iter::repeat_n('~', padding));
    out.push(']');
    out
}

/// Every language's code and its own name for itself, sorted by code.
pub fn languages() -> Vec<(&'static str, String)> {
    tables()
        .iter()
        .map(|(code, table)| {
            (
                *code,
                table.get("language.name").cloned().unwrap_or_default(),
            )
        })
        .collect()
}

/// The language a code or Windows language tag picks, such as `de` for `de-AT`.
fn find(tag: &str) -> Option<&'static str> {
    let tag = tag.trim();
    let codes = || tables().keys().copied();
    if let Some(code) = codes().find(|code| code.eq_ignore_ascii_case(tag)) {
        return Some(code);
    }
    let lower = tag.to_ascii_lowercase();
    let mut parts = lower.split(['-', '_']);
    let base = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    if base == "zh" {
        let traditional = rest
            .iter()
            .any(|part| matches!(*part, "hant" | "tw" | "hk" | "mo"));
        return Some(if traditional { "zh-Hant" } else { "zh-Hans" });
    }
    codes().find(|code| {
        code.split('-')
            .next()
            .is_some_and(|b| b.eq_ignore_ascii_case(base))
    })
}

/// The language for a setting: the code itself, or for `system` the first of `preferred`
/// that has a file, by full tag and then by base language. English when nothing matches.
pub fn resolve(setting: &str, preferred: &[String]) -> &'static str {
    if setting != "system" {
        return find(setting).unwrap_or("en");
    }
    preferred.iter().find_map(|tag| find(tag)).unwrap_or("en")
}

/// Whether a language is written right to left.
pub fn right_to_left(code: &str) -> bool {
    RIGHT_TO_LEFT.contains(&code)
}

/// Whether a person has checked the language.
pub fn reviewed(code: &str) -> bool {
    matches!(code, "en" | "ru")
}

/// A sentence the page shows: a string key and the values it names. The page fills it in
/// the UI language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub key: &'static str,
    pub params: Vec<(&'static str, String)>,
}

impl Text {
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            params: Vec::new(),
        }
    }

    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl std::fmt::Display) -> Self {
        self.params.push((name, value.to_string()));
        self
    }

    /// The sentence in English, for the log and for a page that can't read the key.
    pub fn english(&self) -> String {
        Catalog::for_code("en").text(self)
    }
}

/// Strings in one language, with English for any key it lacks.
#[derive(Debug, Clone)]
pub struct Catalog {
    code: &'static str,
}

impl Catalog {
    /// The catalog for a Language setting, `system` or a code. `system` follows Windows'
    /// display languages.
    pub fn new(setting: &str) -> Self {
        Self::for_code(resolve(setting, &crate::locale::preferred_languages()))
    }

    /// The catalog for a language code, or English for an unknown one.
    pub fn for_code(code: &str) -> Self {
        Self {
            code: find(code).unwrap_or("en"),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    /// The text for a key, in this language or else in English. A missing key comes back as
    /// itself, so it shows up rather than leaving a blank.
    pub fn t(&self, key: &str) -> String {
        let tables = tables();
        tables[self.code]
            .get(key)
            .or_else(|| tables["en"].get(key))
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }

    /// The text for a key with each `{name}` filled from `params`.
    pub fn format(&self, key: &str, params: &[(&str, &str)]) -> String {
        let mut text = self.t(key);
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    /// A sentence in this language.
    pub fn text(&self, text: &Text) -> String {
        let params: Vec<(&str, &str)> = text
            .params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        self.format(text.key, &params)
    }

    /// Every string the page needs: English, then this language over it.
    pub fn messages(&self) -> Table {
        let tables = tables();
        let mut messages = tables["en"].clone();
        messages.extend(
            tables[self.code]
                .iter()
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The plural forms each language uses, as `Intl.PluralRules` names them.
    fn plural_forms(code: &str) -> &'static [&'static str] {
        match code {
            "ar" => &["zero", "one", "two", "few", "many", "other"],
            "es" | "fr" | "it" | "pt-BR" => &["one", "many", "other"],
            "he" => &["one", "two", "other"],
            "id" | "ja" | "ko" | "zh-Hans" | "zh-Hant" => &["other"],
            "pl" | "ru" | "uk" => &["one", "few", "many", "other"],
            _ => &["one", "other"],
        }
    }

    const FORMS: &[&str] = &["zero", "one", "two", "few", "many", "other"];

    fn base_key(key: &str) -> &str {
        match key.rsplit_once('_') {
            Some((base, form)) if FORMS.contains(&form) => base,
            _ => key,
        }
    }

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}') else {
                break;
            };
            found.insert(rest[start + 1..start + end].to_owned());
            rest = &rest[start + end + 1..];
        }
        found
    }

    fn english() -> &'static Table {
        &tables()["en"]
    }

    /// Placeholders per base key in English, joined across plural forms.
    fn english_placeholders() -> BTreeMap<&'static str, BTreeSet<String>> {
        let mut map: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for (key, text) in english() {
            map.entry(base_key(key))
                .or_default()
                .extend(placeholders(text));
        }
        map
    }

    #[test]
    fn every_language_has_every_english_string() {
        let bases: BTreeSet<&str> = english().keys().map(|k| base_key(k)).collect();
        for (code, table) in tables() {
            let own: BTreeSet<&str> = table.keys().map(|k| base_key(k)).collect();
            for base in &bases {
                assert!(own.contains(base), "{code} lacks {base}");
            }
            for key in table.keys() {
                assert!(
                    bases.contains(base_key(key)),
                    "{code} has {key}, which English lacks"
                );
            }
        }
    }

    #[test]
    fn every_string_keeps_its_placeholders() {
        let english = english_placeholders();
        for (code, table) in tables() {
            for (key, text) in table {
                let mut want = english[base_key(key)].clone();
                let mut own = placeholders(text);
                // A plural form may spell its number out, as "one shortcut" does.
                want.remove("count");
                own.remove("count");
                assert_eq!(own, want, "{code}: {key}");
            }
        }
    }

    #[test]
    fn every_language_has_its_plural_forms() {
        let plural: BTreeSet<&str> = english()
            .keys()
            .filter(|k| k.ends_with("_other"))
            .map(|k| base_key(k))
            .collect();
        for (code, table) in tables() {
            let forms = if *code == PSEUDO {
                &["one", "other"][..]
            } else {
                plural_forms(code)
            };
            for base in &plural {
                for form in forms {
                    let key = format!("{base}_{form}");
                    assert!(table.contains_key(&key), "{code} lacks {key}");
                }
            }
        }
    }

    #[test]
    fn no_string_is_empty_and_every_language_has_a_name() {
        for (code, table) in tables() {
            for (key, text) in table {
                assert!(!text.trim().is_empty(), "{code}: {key} is empty");
            }
            assert!(table.contains_key("language.name"), "{code} has no name");
        }
    }

    #[test]
    fn the_store_package_declares_every_language() {
        let manifest = include_str!("../../../installer/msix/AppxManifest.xml");
        let declared: Vec<&str> = manifest
            .split("<Resource Language=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        // The first language is the package's default.
        let codes = FILES.iter().map(|(code, _)| *code);
        let expected: Vec<&str> = std::iter::once("en-us")
            .chain(codes.filter(|code| *code != "en"))
            .collect();
        assert_eq!(declared, expected);
    }

    #[test]
    fn product_and_key_names_stay() {
        for (code, table) in tables() {
            if *code == PSEUDO {
                continue;
            }
            for key in ["status.action.start", "notice.tracing", "updates.current"] {
                assert!(table[key].contains("Rekey"), "{code}: {key} lost Rekey");
            }
        }
    }

    #[test]
    fn system_picks_the_first_language_with_a_file() {
        let tags = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(resolve("system", &tags(&["xx-YY", "de-AT", "en-US"])), "de");
        assert_eq!(resolve("system", &tags(&["pt-PT"])), "pt-BR");
        assert_eq!(resolve("system", &tags(&["zh-CN"])), "zh-Hans");
        assert_eq!(resolve("system", &tags(&["zh-TW"])), "zh-Hant");
        assert_eq!(resolve("system", &tags(&["zh-Hant-HK"])), "zh-Hant");
        assert_eq!(resolve("system", &tags(&["xx"])), "en");
        assert_eq!(resolve("system", &[]), "en");
        assert_eq!(resolve("PT-br", &[]), "pt-BR");
        assert_eq!(resolve("xx", &tags(&["de"])), "en");
    }

    #[test]
    fn catalogs_fall_back_to_english_and_fill_placeholders() {
        let german = Catalog::for_code("de");
        assert_eq!(german.code(), "de");
        assert_eq!(german.t("language.name"), "Deutsch");
        assert_eq!(german.t("no.such.key"), "no.such.key");
        let english = Catalog::for_code("xx");
        assert_eq!(english.code(), "en");
        assert_eq!(
            english.format("footer.version", &[("version", "1.2.3")]),
            "Version 1.2.3"
        );
        assert_eq!(german.messages().len(), english.messages().len());
    }

    #[test]
    fn right_to_left_languages() {
        assert!(right_to_left("ar") && right_to_left("he") && right_to_left("fa"));
        assert!(!right_to_left("en") && !right_to_left("ja"));
    }

    #[test]
    fn pseudo_text_is_accented_padded_and_keeps_placeholders() {
        let text = pseudo("Version {version}");
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        assert!(text.contains("{version}"), "{text}");
        assert!(text.chars().count() * 10 > "Version {version}".len() * 13);
        assert!(!text.contains("Vers"), "{text}");
    }

    #[test]
    fn the_page_asks_only_for_keys_english_has() {
        const PREFIXES: &[&str] = &[
            "apps",
            "badge",
            "error",
            "footer",
            "general",
            "group",
            "key",
            "launcher",
            "nav",
            "notice",
            "page",
            "result",
            "shortcuts",
            "spoken",
            "status",
            "switch",
            "updates",
        ];
        let page = [include_str!("page/page.js"), include_str!("page/page.html")].concat();
        let bases: BTreeSet<&str> = english().keys().map(|k| base_key(k)).collect();
        let mut asked = 0;
        // Every quoted string shaped like a key, such as "status.running", is one.
        for quoted in page.split('"').skip(1).step_by(2) {
            let looks_like_key = quoted.split('.').count() > 1
                && !quoted.ends_with('.')
                && quoted
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                && PREFIXES.contains(&quoted.split('.').next().unwrap_or_default());
            if looks_like_key {
                assert!(bases.contains(quoted), "the page asks for {quoted}");
                asked += 1;
            }
        }
        assert!(asked > 60, "found only {asked} keys");
        // The page builds each group's keys from its config name.
        for group in [
            "cmd_as_ctrl",
            "text_navigation",
            "apps_windows",
            "language_switch",
            "win_key_chord",
            "system",
            "typography",
            "finder_keys",
            "terminal_copy",
        ] {
            for part in ["title", "text"] {
                assert!(
                    bases.contains(format!("group.{group}.{part}").as_str()),
                    "{group}"
                );
            }
        }
    }
}
