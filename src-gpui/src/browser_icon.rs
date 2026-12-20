use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits, RgbaImage, imageops::FilterType};
use std::{
    fs::File,
    io::{self, Cursor, Read},
    path::Path,
};

const SIDE: u32 = 64;
const MAX_FILE: u64 = 8 * 1024 * 1024;
pub(super) const MAX_STORED: usize = 24 * 1024;

pub(super) fn import(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "размер иконки превышает 8 МиБ",
        ));
    }
    normalize(&bytes)
}

fn decode(
    bytes: &[u8],
    format: ImageFormat,
    max_side: u32,
) -> image::ImageResult<image::DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    reader.decode()
}

fn normalize(bytes: &[u8]) -> io::Result<String> {
    let format = image::guess_format(bytes).map_err(io::Error::other)?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Ico) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ожидается PNG или ICO",
        ));
    }
    let source = decode(bytes, format, 4096).map_err(io::Error::other)?;
    let scaled = source.resize(SIDE, SIDE, FilterType::Lanczos3).to_rgba8();
    let mut square = RgbaImage::new(SIDE, SIDE);
    let x = i64::from((SIDE - scaled.width()) / 2);
    let y = i64::from((SIDE - scaled.height()) / 2);
    image::imageops::replace(&mut square, &scaled, x, y);
    let mut png = Cursor::new(Vec::new());
    square
        .write_to(&mut png, ImageFormat::Png)
        .map_err(io::Error::other)?;
    Ok(STANDARD.encode(png.into_inner()))
}

pub(super) fn stored(value: &str) -> Option<RgbaImage> {
    if value.len() > MAX_STORED {
        return None;
    }
    let bytes = STANDARD.decode(value).ok()?;
    let decoded = decode(&bytes, ImageFormat::Png, SIDE).ok()?;
    (decoded.width() == SIDE && decoded.height() == SIDE).then(|| decoded.into_rgba8())
}

pub(super) fn windows_icon(value: &str) -> Option<Vec<u8>> {
    let pixels = stored(value)?;
    Some(core_apps::encode_profile_ico(|size| {
        image::imageops::resize(&pixels, size as u32, size as u32, FilterType::Lanczos3).into_raw()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_png_and_ico_keep_color_and_transparency_in_the_profile_and_taskbar() {
        let source = RgbaImage::from_pixel(24, 12, image::Rgba([30, 120, 205, 255]));
        let mut png = Cursor::new(Vec::new());
        source.write_to(&mut png, ImageFormat::Png).unwrap();
        let encoded = normalize(png.get_ref()).unwrap();
        assert!(encoded.len() <= MAX_STORED);
        let preview = stored(&encoded).unwrap();
        assert_eq!(preview.get_pixel(32, 32).0, [30, 120, 205, 255]);
        assert_eq!(preview.get_pixel(32, 3).0[3], 0);
        let icon = windows_icon(&encoded).unwrap();
        assert_eq!(&icon[..6], &[0, 0, 1, 0, 4, 0]);
        let from_icon = stored(&normalize(&icon).unwrap()).unwrap();
        assert_eq!(from_icon.get_pixel(32, 32), preview.get_pixel(32, 32));
        assert_eq!(from_icon.get_pixel(32, 3).0[3], 0);
        assert!(normalize(b"not an image").is_err());
        assert!(windows_icon(&"A".repeat(MAX_STORED + 1)).is_none());
    }
}
