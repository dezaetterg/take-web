# Third-Party Licenses and Asset Notices

## First-Party Code and Artwork

All TakeWeb source code, symbolic UI icons (`resources/icons/`), application logo (`assets/takeweb_logo.png`), and bundled start-page wallpaper (`resources/startpage/purple_hills.webp`) are authored by [@dezaetterg](https://github.com/dezaetterg) and licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See [LICENSE](LICENSE) for the full license text.

## Bundled Filter Lists (`resources/filters/bundled/`)

TakeWeb embeds compressed snapshots of the following community filter lists for offline and out-of-the-box tracker/ad blocking:

| Filter List | Bundled File | License / Notice | Source |
| :--- | :--- | :--- | :--- |
| **EasyList** | `easylist.txt.gz` | `GPL-3.0` / `CC-BY-SA-3.0` | https://easylist.to/ |
| **EasyPrivacy** | `easyprivacy.txt.gz` | `GPL-3.0` / `CC-BY-SA-3.0` | https://easylist.to/ |
| **RUAdList** | `ruadlist.txt.gz` | `GPL-3.0` / `CC-BY-SA-3.0` | https://forums.lanik.us/viewforum.php?f=102 |
| **uBlock filters** | `ublock.txt.gz` | `GPL-3.0` | https://github.com/uBlockOrigin/uAssets |
| **Peter Lowe's Ad and tracking server list** | `peterlowe.txt.gz` | Permissive / attribution notice | https://pgl.yoyo.org/adservers/ |

## On-Demand Local Translation Assets

Translation runtime and neural language models are **not** bundled in the TakeWeb binary; they are downloaded on user request with SHA-256 verification into `~/.local/share/takeweb/models/bergamot/`:

| Component | License | Source |
| :--- | :--- | :--- |
| **Mozilla Bergamot WASM runtime** (`@browsermt/bergamot-translator`) | `MPL-2.0` | https://github.com/browsermt/bergamot-translator |
| **Firefox Translations language models** | `CC-BY-SA-4.0` / `MPL-2.0` | https://github.com/mozilla/firefox-translations-models |

## Key Free-Software Dependencies

- **Rust crates:** `adblock` (`MPL-2.0`), `gtk4` / `libadwaita` / `webkit6` / `soup3` / `gio` / `glib` (`MIT`), `rusqlite` / `serde` / `serde_json` / `url` / `flate2` / `base64` / `log` / `env_logger` / `mimalloc` / `pbkdf2` / `sha2` / `hmac` / `subtle` / `zeroize` (`MIT` / `Apache-2.0`).
- **System libraries & sandbox:** GTK 4, Libadwaita, WebKitGTK 6.0, libsoup3 (`LGPL-2.1+` / `BSD`), SQLite (`Public Domain`), and Bubblewrap (`LGPL-2.0+`).
