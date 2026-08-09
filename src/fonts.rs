use eframe::egui::{self, FontData, FontFamily};
use eframe::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

const NOTO_SANS_CJK_SC: &[u8] = include_bytes!("../assets/fonts/NotoSansCJKsc-Regular.otf");

/// Installs a bundled Simplified Chinese font before the first frame is rendered.
///
/// egui's default fonts do not contain CJK glyphs, so relying on them renders Chinese
/// text as replacement squares even when the operating system itself has CJK fonts.
pub fn install_chinese_font(context: &egui::Context) {
    context.add_font(FontInsert::new(
        "Noto Sans CJK SC",
        FontData::from_static(NOTO_SANS_CJK_SC),
        vec![
            InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Highest,
            },
            InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
        ],
    ));
}
