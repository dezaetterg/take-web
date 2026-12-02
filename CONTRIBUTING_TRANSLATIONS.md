# Contributing Translations to TakeWeb

This guide describes how localization (i18n) works in TakeWeb, how to update existing strings, and how to add a new UI language.

---

## 1. Architecture Overview

TakeWeb uses bundled JSON localization files under `resources/locales/`:

- `resources/locales/en.json` - base and fallback language.
- `resources/locales/ru.json` - Russian translation.

### How Translations Are Consumed
1. **Rust GTK4 UI:**
   - Resolved via `crate::i18n::tr("category.key")` or `tr_fmt("category.key", &[("placeholder", value)])`.
   - Initialized on startup from saved settings (`take://settings`) or `LANG` / `LC_ALL`.
2. **Internal HTML Pages (`take://settings`, `take://start`, `take://trackers`):**
   - The scheme handler interpolates `{{category.key}}` placeholders before serving HTML to WebKit.
3. **Internal JavaScript (`settings.js`, `startpage.js`, `trackers.js`):**
   - Reads the active translation map from `take://locales/current.json`.

---

## 2. Fallback Behavior

- English (`en`) is the default fallback across all subsystems.
- If a key is missing in another locale file, lookup falls back to `en.json`.
- If a key is missing in `en.json`, lookup falls back to the key string itself.
- Both dot notation (`"menu.new_tab"`) and underscore notation (`"menu_new_tab"`) are supported for top-level categories.

---

## 3. Updating Existing Translations

1. Open `resources/locales/<lang>.json` (for example, `resources/locales/ru.json`).
2. Locate the target key and update the translated string.
   - Preserve all `{placeholder}` tokens intact (for example, `{count}`, `{percent}`, `{domain}`, `{name}`, `{time}`).
3. Run the parity test:
   ```bash
   cargo test --bin takeweb test_locale_json_parity
   ```

---

## 4. Adding a New Language

Example for adding German (`de`):

### Step 1: Create the Locale File
Copy `resources/locales/en.json` to `resources/locales/<lang>.json`:
```bash
cp resources/locales/en.json resources/locales/de.json
```
Translate string values in `de.json` while keeping the JSON structure, key names, and `{placeholder}` variables unchanged.

### Step 2: Register the Language in `src/i18n.rs`
1. Add the variant to `UiLanguage`:
   ```rust
   #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
   #[repr(u8)]
   pub enum UiLanguage {
       Ru = 0,
       En = 1,
       De = 2,
   }
   ```
2. Embed the JSON file alongside `EN_JSON` and `RU_JSON`:
   ```rust
   pub static DE_JSON: &str = include_str!("../resources/locales/de.json");
   ```
3. Update `UiLanguage::as_code`, `accept_language_header`, `webkit_preferred_languages`, and `spell_checking_languages` for `Self::De`.
4. Wire `de_map` into `LocaleStore`, `init_store()`, `resolve_language()`, `current_language()`, `set_language_from_code()`, `tr_lang()`, and `get_current_locale_json()`.

### Step 3: Add the Option in `take://settings`
1. Add the localized language label key (for example `settings.language_de`) to `resources/locales/en.json` and every translation file under `resources/locales/`.
2. In `resources/settings/index.html`, add a matching `<div class="custom-select-option" role="option" data-value="de">` entry inside `#select-ui-language`.

### Step 4: Verify
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## 5. Automated CI Parity Check

`test_locale_json_parity` validates every translation file against `resources/locales/en.json` and fails if:
- A key present in `en.json` is missing in another locale.
- An extra key not present in `en.json` exists in a locale.
- Any locale file contains invalid JSON.

Run only the parity test:
```bash
cargo test --bin takeweb test_locale_json_parity
```

---

## 6. Pull Request Checklist

- [ ] JSON syntax is valid with 2-space indentation.
- [ ] All `{placeholder}` tokens match `en.json`.
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with 0 warnings.
- [ ] `cargo test --workspace` passes.
