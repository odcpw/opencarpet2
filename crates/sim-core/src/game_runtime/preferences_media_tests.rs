use super::*;

#[test]
fn implicit_and_explicit_default_locale_share_source_language() {
    let cache = installed_locale::test_language_cache();
    let mut store = PreferenceStore::default();
    store
        .command(PreferencesCommand::InstallLanguages {
            cache_dir: cache.to_string_lossy().into_owned(),
        })
        .unwrap();
    assert_eq!(store.source_language_index(), Some(2));
    let id = store.locale.as_ref().unwrap().identity.id.clone();
    store.current.selected_locale = Some(id);
    assert_eq!(store.source_language_index(), Some(2));
}

#[test]
#[ignore = "requires the qualified Italian owner menu cache"]
fn selected_italian_uses_its_original_source_language_number() {
    let menu = std::path::PathBuf::from(std::env::var_os("MC_ITALIAN_MENU_CACHE").unwrap());
    let cache = menu.join("language");
    let languages = InstalledLanguages::load(&cache).unwrap();
    let italian = languages
        .summaries
        .iter()
        .find(|locale| {
            locale
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case("LANGUAGE/L5.TXT"))
        })
        .unwrap()
        .id
        .clone();
    let mut store = PreferenceStore::default();
    store.current.selected_locale = Some(italian);
    store
        .command(PreferencesCommand::InstallLanguages {
            cache_dir: cache.to_string_lossy().into_owned(),
        })
        .unwrap();
    assert_eq!(store.source_language_index(), Some(5));
}
