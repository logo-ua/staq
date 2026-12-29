//! What the programs of the family have in common: the language chosen while
//! installing, and where their maker is found.

const KEY: &str = r"Software\Gamer Centre";
const LANGUAGES: [&str; 5] = ["en", "uk", "ru", "ro", "he"];

/// What was chosen last, here or in the installer, under the name of the program or
/// one it had before. An older version knew nothing of that place, so its own
/// settings are asked next; a new one begins in English.
pub fn language(names: &[&str], before: Option<&str>) -> String {
    let known = |code: &String| LANGUAGES.contains(&code.as_str());
    names.iter().find_map(|name| chosen(name).filter(known)).or(before.map(String::from).filter(known)).unwrap_or_else(|| "en".into())
}

#[cfg(windows)]
fn chosen(app: &str) -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    // the second one is for a program installed for everybody by somebody else
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .iter()
        .find_map(|root| winreg::RegKey::predef(*root).open_subkey(format!(r"{KEY}\{app}")).ok()?.get_value("Language").ok())
}

#[cfg(windows)]
pub fn remember(app: &str, language: &str) {
    if let Ok((key, _)) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(format!(r"{KEY}\{app}")) {
        let _ = key.set_value("Language", &language);
    }
}

#[cfg(not(windows))]
fn chosen(app: &str) -> Option<String> {
    std::env::var(format!("{app}_LANGUAGE")).ok()
}
#[cfg(not(windows))]
pub fn remember(_: &str, _: &str) {
    let _ = KEY;
}

/// The page may only ask for these two, by name.
pub fn address(what: &str) -> Option<&'static str> {
    match what {
        "telegram" => Some("https://t.me/Gamer_Centre"),
        "site" => Some("https://logo.ua"),
        _ => None,
    }
}
