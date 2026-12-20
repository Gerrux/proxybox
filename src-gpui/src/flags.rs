use gpui::{Div, Image, ImageFormat, ParentElement, Styled, div, img, px};
use std::sync::{Arc, OnceLock};

const CODE_COUNT: usize = 26 * 26;
const OFFSET_BYTES: usize = (CODE_COUNT + 1) * size_of::<u32>();
const FLAGS: &[u8] = include_bytes!("../fonts/flags-png.bin");
static CACHE: [OnceLock<Option<Arc<Image>>>; CODE_COUNT] = [const { OnceLock::new() }; CODE_COUNT];

fn code_index(code: &str) -> Option<usize> {
    let [first, second] = *code.as_bytes() else {
        return None;
    };
    if !first.is_ascii_alphabetic() || !second.is_ascii_alphabetic() {
        return None;
    }
    let letter = |byte: u8| usize::from(byte.to_ascii_uppercase() - b'A');
    Some(26 * letter(first) + letter(second))
}

fn png(index: usize) -> Option<&'static [u8]> {
    let offset = |index: usize| {
        let start = index * size_of::<u32>();
        u32::from_le_bytes(FLAGS[start..start + size_of::<u32>()].try_into().unwrap()) as usize
    };
    let start = offset(index);
    let end = offset(index + 1);
    (start != end).then(|| &FLAGS[OFFSET_BYTES + start..OFFSET_BYTES + end])
}

pub(super) fn flag(code: &str, size: f32) -> Div {
    let Some(image) = code_index(code).and_then(|index| {
        CACHE[index]
            .get_or_init(|| {
                png(index).map(|data| Arc::new(Image::from_bytes(ImageFormat::Png, data.to_vec())))
            })
            .clone()
    }) else {
        return div().flex_none();
    };
    div()
        .flex_none()
        .size(px(size))
        .child(img(image).size_full())
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_country_images_decode() {
        let mut count = 0;
        for i in 0..super::CODE_COUNT {
            if let Some(data) = super::png(i) {
                let image = image::load_from_memory(data).unwrap().to_rgba8();
                assert!(image.pixels().any(|px| px[3] > 0));
                count += 1;
            }
        }
        assert_eq!(count, 258);
        assert_eq!(super::code_index("NL"), super::code_index("nl"));
        assert!(super::code_index("??").is_none());
    }
}
