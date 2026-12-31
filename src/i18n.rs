use crate::config::UiLanguage;
use crate::win_api;

pub const URL_GITHUB: &str = "https://github.com/janzimi/tq-thanatos";
pub const URL_GITVERSE: &str = "https://gitverse.ru/1oblivka/tq-thanatos";
pub const TESTER_NAME: &str = "Franco";
pub const URL_TESTER_STEAM: &str = "https://steamcommunity.com/id/francowf/";
pub const URL_ORIGINAL_REPO: &str = "https://github.com/Carnisthor/Bot-of-Thanatos/";
pub const URL_ORIGINAL_GUIDE: &str =
    "https://steamcommunity.com/sharedfiles/filedetails/?id=3228874229";
pub const URL_MOD_GUIDE: &str = "https://steamcommunity.com/sharedfiles/filedetails/?id=2816828263";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn system_default() -> Self {
        if win_api::is_system_russian() {
            Lang::Ru
        } else {
            Lang::En
        }
    }

    pub const fn tr(self, ru: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Ru => ru,
            Lang::En => en,
        }
    }
}

pub fn ui_language_label(val: UiLanguage, lang: Lang) -> &'static str {
    match val {
        UiLanguage::Auto => lang.tr("Авто (язык системы)", "Auto (system language)"),
        UiLanguage::Ru => "Русский",
        UiLanguage::En => "English",
    }
}
