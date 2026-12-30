//! A bearer credential. Never use public device-code state, cache keys or labels.
use mooseoft_app::guest::GuestKey;
use qr_code::{EcLevel, QrCode, Version, bits::Bits};

pub fn symbol(key: &GuestKey) -> qr_code::QrResult<QrCode> {
    let mut bits = Bits::new(Version::Normal(5));
    bits.push_byte_data(key.text().as_str().as_bytes())?;
    bits.push_terminator(EcLevel::M)?;
    QrCode::with_bits(bits, EcLevel::M)
}

// GPUI's Linux clipboard backends do not reliably publish image data.
#[cfg(any(target_os = "macos", windows))]
pub fn clipboard(key: &GuestKey) -> anyhow::Result<gpui::ClipboardItem> {
    let code = symbol(key)?;
    let modules = code.width() + 8;
    let side = modules * 12;
    let mut pixels = zeroize::Zeroizing::new(vec![255u8; side * side]);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == qr_code::Color::Dark {
                let left = (x + 4) * 12;
                let top = (y + 4) * 12;
                for row in top..top + 12 {
                    pixels[row * side + left..row * side + left + 12].fill(0);
                }
            }
        }
    }
    let mut image = Vec::new();
    let mut encoder = png::Encoder::new(&mut image, side as u32, side as u32);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(gpui::Image::from_bytes(gpui::ImageFormat::Png, image).into())
}
