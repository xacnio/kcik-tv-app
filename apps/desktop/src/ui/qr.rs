//! QR codes drawn as one image, so every module is the same size on any screen scale.

/// Light modules around the code (the standard four).
pub const QUIET: usize = 4;

/// A QR code as one sharp image (with its quiet zone), made once per code: drawn as boxes, the
/// modules land on fractional screen pixels and come out uneven, which cameras fail to read.
pub fn image(modules: &[Vec<bool>]) -> Option<std::sync::Arc<gpui::Image>> {
    use std::sync::Arc;
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Vec<Vec<bool>>, std::sync::Arc<gpui::Image>)>> = const { std::cell::RefCell::new(None) };
    }
    if let Some(hit) = LAST.with(|l| l.borrow().as_ref().filter(|(m, _)| m == modules).map(|(_, i)| i.clone())) {
        return Some(hit);
    }
    // Several whole pixels per module so it stays crisp when scaled for the screen.
    const SCALE: usize = 16;
    let n = modules.len();
    if n == 0 {
        return None;
    }
    let side = (n + QUIET * 2) * SCALE;
    let mut pic = image::GrayImage::from_pixel(side as u32, side as u32, image::Luma([255]));
    for (y, row) in modules.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if !*dark {
                continue;
            }
            for dy in 0..SCALE {
                for dx in 0..SCALE {
                    let px_ = ((x + QUIET) * SCALE + dx) as u32;
                    let py_ = ((y + QUIET) * SCALE + dy) as u32;
                    pic.put_pixel(px_, py_, image::Luma([0]));
                }
            }
        }
    }
    let mut png = Vec::new();
    pic.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    let made = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
    LAST.with(|l| *l.borrow_mut() = Some((modules.to_vec(), made.clone())));
    Some(made)
}
