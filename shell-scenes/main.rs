//! Gallery's own components, browsed in gallery:
//! `just demo::shell-scenes`.

fn main() -> gallery::eframe::Result {
    gallery::launch!(|_| {}, gallery::Settings::new(gallery::Renderer::Wgpu))
}
