//! Which language the window speaks, and the fonts that language needs.
//!
//! The language is chosen once at start-up from what the operating system
//! reports, and can be changed from the top bar. Only the window does this: the
//! command-line tools stay in English, because their output is read by
//! programs and by the AI assistant, and must not depend on whose machine it is.

use copperweft_i18n::{Lang, Script};
use eframe::egui;

/// The environment variable that overrides the operating system's language,
/// e.g. `COPPERWEFT_LANG=ja`.
pub(crate) const OVERRIDE: &str = "COPPERWEFT_LANG";

/// How far the Japanese font's glyphs are lowered (as a fraction of the text size).
const JAPANESE_DROP: f32 = 0.12;

/// The language to start in.
pub(crate) fn startup() -> Lang {
    let forced = std::env::var(OVERRIDE).ok();
    let reported: Vec<String> = sys_locale::get_locales().collect();
    choose(forced.as_deref(), reported.iter().map(String::as_str))
}

/// `forced` if it names a language we have; otherwise the first of the
/// operating system's preferred languages that we have; otherwise English.
fn choose<'a>(forced: Option<&str>, reported: impl IntoIterator<Item = &'a str>) -> Lang {
    forced
        .and_then(Lang::from_tag)
        .or_else(|| Lang::first_supported(reported))
        .unwrap_or(Lang::En)
}

/// Switches the whole window to `lang`: the text and the fonts.
pub(crate) fn apply(ctx: &egui::Context, lang: Lang) {
    copperweft_i18n::set_language(lang);
    install_fonts(ctx, lang);
}

/// Where each script's font usually is, per operating system. A `.ttc` holds
/// several faces, so one is chosen by index.
fn candidates(script: Script) -> &'static [(&'static str, u32)] {
    match script {
        Script::Latin => &[],
        Script::Japanese => &[
            // macOS
            ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
            ("/Library/Fonts/Arial Unicode.ttf", 0),
            ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
            // Windows
            ("C:/Windows/Fonts/YuGothM.ttc", 0),
            ("C:/Windows/Fonts/meiryo.ttc", 0),
            ("C:/Windows/Fonts/msgothic.ttc", 0),
            // Linux
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0),
            (
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                0,
            ),
            ("/usr/share/fonts/truetype/fonts-japanese-gothic.ttf", 0),
        ],
        Script::SimplifiedChinese => &[
            // macOS
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
            // Windows
            ("C:/Windows/Fonts/msyh.ttc", 0),
            ("C:/Windows/Fonts/simhei.ttf", 0),
            // Linux. In the Noto collection the faces are JP, KR, SC, TC, HK.
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
            (
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                2,
            ),
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ],
        Script::Korean => &[
            // macOS
            ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
            ("/System/Library/Fonts/Supplemental/AppleGothic.ttf", 0),
            // Windows
            ("C:/Windows/Fonts/malgun.ttf", 0),
            // Linux
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 1),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 1),
            (
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                1,
            ),
            ("/usr/share/fonts/truetype/nanum/NanumGothic.ttf", 0),
        ],
    }
}

fn read(script: Script) -> Option<(Vec<u8>, u32)> {
    candidates(script)
        .iter()
        .find_map(|(path, index)| Some((std::fs::read(path).ok()?, *index)))
        .or_else(|| ask_fontconfig(script))
}

/// The language tag fontconfig uses for a script's coverage.
#[cfg(all(unix, not(target_os = "macos")))]
fn fontconfig_lang(script: Script) -> Option<&'static str> {
    match script {
        Script::Latin => None,
        Script::Japanese => Some("ja"),
        Script::SimplifiedChinese => Some("zh-cn"),
        Script::Korean => Some("ko"),
    }
}

/// **Where the paths above miss, ask fontconfig.** Linux distributions (and
/// NixOS, Guix, Flatpak runtimes, fonts in the user's home) put CJK fonts in
/// places no fixed list can cover; fontconfig is the one place that knows, and
/// `fc-match` asks it the same question the desktop's own programs ask. It is a
/// program the system already has, as `curl` is, so nothing is added to the
/// build. Without it, or without a font for the language, this returns `None`
/// and the window carries on as before.
#[cfg(all(unix, not(target_os = "macos")))]
fn ask_fontconfig(script: Script) -> Option<(Vec<u8>, u32)> {
    let lang = fontconfig_lang(script)?;
    let output = std::process::Command::new("fc-match")
        .arg("--format=%{file}\n%{index}\n%{lang}")
        .arg(format!("sans-serif:lang={lang}"))
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (path, index) = parse_fc_match(&text, lang)?;
    Some((std::fs::read(path).ok()?, index))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn ask_fontconfig(_script: Script) -> Option<(Vec<u8>, u32)> {
    None
}

/// Reads what `fc-match --format=%{file}\n%{index}\n%{lang}` printed.
///
/// fontconfig always answers with *some* font, the nearest it has, so the
/// answer is taken only when that font covers `lang`; otherwise a Latin font
/// would be loaded as the Japanese one and the boxes would stay. The upper 16
/// bits of fontconfig's index number a named instance of a variable font; the
/// face in the collection is the lower 16.
#[cfg(all(unix, not(target_os = "macos")))]
fn parse_fc_match<'a>(text: &'a str, lang: &str) -> Option<(&'a str, u32)> {
    let mut lines = text.lines();
    let path = lines.next().filter(|path| !path.is_empty())?;
    let index: u32 = lines.next()?.trim().parse().ok()?;
    let covers = lines.next()?.split('|').any(|tag| tag == lang);
    covers.then_some((path, index & 0xFFFF))
}

/// Loads the fonts `lang` needs. **Returns whether its own script was loaded.**
///
/// With a font that lacks the glyphs egui neither crashes nor warns; it only
/// shows a row of boxes, so the failure goes unnoticed. The caller must be able
/// to see whether loading worked.
///
/// The other scripts are loaded too, behind everything else, so that the
/// language menu can show every language's own name and a design whose notes
/// are in another language stays readable. Some machines have none of these
/// fonts; then Latin letters and digits still show, which is better than the
/// window not opening.
pub(crate) fn install_fonts(ctx: &egui::Context, lang: Lang) -> bool {
    let own = lang.script();
    let mut fonts = egui::FontDefinitions::default();
    let mut own_loaded = own == Script::Latin;

    for script in [Script::Japanese, Script::SimplifiedChinese, Script::Korean] {
        let Some((bytes, index)) = read(script) else {
            continue;
        };
        let name = format!("{script:?}");
        // **Lower the Japanese glyphs a little.** In Japanese fonts such as
        // Hiragino the glyph face sits high in the line. Left as it is, only the
        // space below the text in buttons and fields is wide (measured on an
        // enlargement, the space below was nearly 2 for every 1 above). The
        // other scripts' fonts have not been measured, so they are left alone.
        let tweak = if script == Script::Japanese {
            egui::FontTweak {
                y_offset_factor: JAPANESE_DROP,
                ..egui::FontTweak::default()
            }
        } else {
            egui::FontTweak::default()
        };
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(egui::FontData {
                font: bytes.into(),
                index,
                tweak,
            }),
        );
        let proportional = fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default();
        if script == own {
            // **For running text the language's own font comes first.** With the
            // Latin font first, the glyph height and baseline of Latin letters and
            // digits differ from those of kana and kanji on the same line, and only
            // the digits in a label made of kanji followed by "0.2 mm" looked small
            // and sunken (checked on a captured screen). Setting the line in one
            // typeface makes them line up.
            proportional.insert(0, name.clone());
            own_loaded = true;
        } else {
            proportional.push(name.clone());
        }
        // **For monospace the Latin font comes first.** It is used to line up the
        // digits of coordinates, so the digits stay monospaced.
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push(name);
    }
    ctx.set_fonts(fonts);
    own_loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operating_systems_first_language_we_have_is_used() {
        assert_eq!(choose(None, ["ja-JP", "en-US"]), Lang::Ja);
        // A first choice with no catalogue gives way to the second, not to English.
        assert_eq!(choose(None, ["nl-NL", "de-DE", "en-US"]), Lang::De);
        assert_eq!(choose(None, ["pt_BR.UTF-8"]), Lang::PtBr);
        assert_eq!(choose(None, ["zh-Hans-CN"]), Lang::ZhHans);
    }

    #[test]
    fn english_when_nothing_matches() {
        assert_eq!(choose(None, []), Lang::En);
        assert_eq!(choose(None, ["C"]), Lang::En);
        assert_eq!(choose(None, ["nl-NL"]), Lang::En);
    }

    #[test]
    fn the_override_wins_and_a_bad_override_is_ignored() {
        assert_eq!(choose(Some("ko"), ["ja-JP"]), Lang::Ko);
        assert_eq!(choose(Some("xx"), ["ja-JP"]), Lang::Ja);
        assert_eq!(choose(Some(""), ["fr-FR"]), Lang::Fr);
    }

    #[test]
    fn every_script_that_needs_a_font_has_somewhere_to_look() {
        for lang in Lang::ALL {
            let script = lang.script();
            assert_eq!(
                candidates(script).is_empty(),
                script == Script::Latin,
                "{lang:?}"
            );
        }
    }

    /// The tests run in English, and must not be switched by the machine they run on.
    #[test]
    fn tests_do_not_read_the_machines_language() {
        assert_eq!(copperweft_i18n::language(), Lang::En);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn fontconfig_answers_are_taken_only_when_they_cover_the_language() {
        let noto = "/fonts/NotoSansCJK-VF.otf.ttc\n262145\naa|ja|ko|zh-cn\n";
        // A named instance of a variable font: the face is the lower 16 bits.
        assert_eq!(
            parse_fc_match(noto, "ja"),
            Some(("/fonts/NotoSansCJK-VF.otf.ttc", 1))
        );
        assert_eq!(parse_fc_match(noto, "zh-cn").map(|(_, i)| i), Some(1));
        // fontconfig falls back to a Latin font when it has nothing better.
        let dejavu = "/fonts/DejaVuSans.ttf\n0\naa|en|fr|ja-jp\n";
        assert_eq!(parse_fc_match(dejavu, "ja"), None);
        assert_eq!(parse_fc_match("", "ja"), None);
        assert_eq!(parse_fc_match("\n0\nja", "ja"), None);
        assert_eq!(parse_fc_match("/f.ttf\nx\nja", "ja"), None);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn every_cjk_script_has_a_fontconfig_language() {
        for script in [Script::Japanese, Script::SimplifiedChinese, Script::Korean] {
            assert!(fontconfig_lang(script).is_some(), "{script:?}");
        }
        assert_eq!(fontconfig_lang(Script::Latin), None);
    }
}
