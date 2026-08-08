use artifact_resin_simulator::{ResinApp, load_default_catalog};

fn main() -> eframe::Result {
    let loaded_catalog = load_default_catalog().expect("bundled catalog must be valid");
    let mut app = ResinApp::new_with_catalog_metadata(
        loaded_catalog.catalog().clone(),
        loaded_catalog.metadata(),
    );
    // The network request is started on the refresh worker; the bundled or cached
    // catalog is already active while it runs and remains usable on failure.
    let _ = app.start_catalog_refresh();
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1_100.0, 760.0]),
        ..Default::default()
    };

    eframe::run_native(
        "原神圣遗物树脂模拟器",
        native_options,
        Box::new(move |_creation_context| Ok(Box::new(app))),
    )
}
