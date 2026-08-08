use artifact_resin_simulator::{ResinApp, bundled_catalog};

fn main() -> eframe::Result {
    let catalog = bundled_catalog().expect("bundled catalog must be valid");
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1_100.0, 760.0]),
        ..Default::default()
    };

    eframe::run_native(
        "原神圣遗物树脂模拟器",
        native_options,
        Box::new(move |_creation_context| Ok(Box::new(ResinApp::new(catalog)))),
    )
}
