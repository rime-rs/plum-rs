use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use std::sync::OnceLock;
use unic_langid::LanguageIdentifier;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    SimplifiedChinese,
    TraditionalChinese,
    Japanese,
    Korean,
}

impl Language {
    fn from_tag(tag: &str) -> Self {
        let tag = tag
            .split(['.', '@'])
            .next()
            .unwrap_or(tag)
            .replace('_', "-")
            .to_ascii_lowercase();
        let mut parts = tag.split('-');
        match parts.next() {
            Some("ja") => return Self::Japanese,
            Some("ko") => return Self::Korean,
            Some("zh") => {}
            _ => return Self::English,
        }
        let parts: Vec<_> = parts.collect();
        if parts.contains(&"hant")
            || (!parts.contains(&"hans") && parts.iter().any(|p| matches!(*p, "tw" | "hk" | "mo")))
        {
            Self::TraditionalChinese
        } else {
            Self::SimplifiedChinese
        }
    }

    fn catalog(self) -> (&'static str, &'static str) {
        match self {
            Self::English => ("en-US", include_str!("../locales/en-US.ftl")),
            Self::SimplifiedChinese => ("zh-Hans", include_str!("../locales/zh-Hans.ftl")),
            Self::TraditionalChinese => ("zh-Hant", include_str!("../locales/zh-Hant.ftl")),
            Self::Japanese => ("ja-JP", include_str!("../locales/ja-JP.ftl")),
            Self::Korean => ("ko-KR", include_str!("../locales/ko-KR.ftl")),
        }
    }
}

pub fn language() -> Language {
    static LANGUAGE: OnceLock<Language> = OnceLock::new();
    *LANGUAGE.get_or_init(|| {
        let locale = std::env::var("PLUM_LANG")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(sys_locale::get_locale);
        locale
            .as_deref()
            .map_or(Language::English, Language::from_tag)
    })
}

type Bundle = FluentBundle<FluentResource>;

fn bundle(language: Language) -> Bundle {
    let (tag, source) = language.catalog();
    let locale: LanguageIdentifier = tag.parse().expect("valid locale");
    let resource =
        FluentResource::try_new(source.to_owned()).expect("valid bundled Fluent catalog");
    let mut bundle = Bundle::new_concurrent(vec![locale]);
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .expect("unique bundled message IDs");
    bundle
}

pub fn translate(id: &str, args: &FluentArgs<'_>) -> String {
    static BUNDLE: OnceLock<Bundle> = OnceLock::new();
    let bundle = BUNDLE.get_or_init(|| bundle(language()));
    let Some(pattern) = bundle.get_message(id).and_then(|message| message.value()) else {
        return id.to_owned();
    };
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, Some(args), &mut errors);
    debug_assert!(errors.is_empty(), "{id}: {errors:?}");
    text.into_owned()
}

pub fn target_error(target: &str) -> String {
    let mut args = FluentArgs::new();
    args.set("target", target);
    translate("target-invalid", &args)
}

pub fn list(names: &[String]) -> String {
    names.join(match language() {
        Language::English | Language::Korean => ", ",
        _ => "、",
    })
}

// Format all user-facing text through the same embedded catalog.
macro_rules! tr {
    ($id:expr) => {
        $crate::localization::translate($id, &fluent_bundle::FluentArgs::new())
    };
    ($id:expr, $($key:literal => $value:expr),+ $(,)?) => {{
        let mut args = fluent_bundle::FluentArgs::new();
        $(args.set($key, ($value).to_string());)+
        $crate::localization::translate($id, &args)
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn locale_tags_follow_script_and_region() {
        for tag in ["zh_CN.UTF-8", "zh-Hans-TW", "zh-SG", "zh"] {
            assert_eq!(Language::from_tag(tag), Language::SimplifiedChinese);
        }
        for tag in ["zh_TW.UTF-8", "zh-Hant-CN", "zh-HK", "zh-MO"] {
            assert_eq!(Language::from_tag(tag), Language::TraditionalChinese);
        }
        for tag in ["ja-JP", "ja_JP.UTF-8", "ja"] {
            assert_eq!(Language::from_tag(tag), Language::Japanese);
        }
        for tag in ["ko-KR", "ko_KR.UTF-8", "ko"] {
            assert_eq!(Language::from_tag(tag), Language::Korean);
        }
        for tag in ["en-US", "fr-FR", "C", ""] {
            assert_eq!(Language::from_tag(tag), Language::English);
        }
    }

    #[test]
    fn catalogs_have_identical_message_ids_and_valid_patterns() {
        let ids = |language: Language| -> BTreeSet<&str> {
            language
                .catalog()
                .1
                .lines()
                .filter_map(|line| line.split_once(" = ").map(|(id, _)| id))
                .collect()
        };
        let expected = ids(Language::English);
        // Validate formatting, not just parsing: a misspelled variable is
        // otherwise only discovered when the affected operation fails.
        let variables = |source: &'static str| -> BTreeSet<&'static str> {
            source
                .split("{ $")
                .skip(1)
                .filter_map(|part| part.split_whitespace().next())
                .collect()
        };
        let expected_variables = variables(Language::English.catalog().1);
        let mut args = FluentArgs::new();
        for key in &expected_variables {
            args.set(*key, "test");
        }
        for language in [
            Language::English,
            Language::SimplifiedChinese,
            Language::TraditionalChinese,
            Language::Japanese,
            Language::Korean,
        ] {
            assert_eq!(ids(language), expected);
            assert_eq!(variables(language.catalog().1), expected_variables);
            let bundle = bundle(language);
            for id in &expected {
                let pattern = bundle.get_message(id).unwrap().value().unwrap();
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
                assert!(
                    errors.is_empty() && !text.is_empty(),
                    "{language:?}/{id}: {errors:?}"
                );
            }
        }
    }
}
