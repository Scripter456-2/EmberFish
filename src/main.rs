#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod gui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("EmberFish")
            .with_inner_size([1180.0, 820.0])
            .with_min_inner_size([980.0, 700.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "EmberFish",
        options,
        Box::new(|cc| Ok(Box::new(gui::EmberFishApp::new(cc)))),
    )
}
