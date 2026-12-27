use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{RgbImage, RgbaImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde_json::Value;

use crate::{control::ResultMsg, desktop::mark, models::ModelError};

/// HTTP Brain image settings. Aggregate and Realtime set their own limits.
#[derive(Clone, Debug)]
pub struct Vision {
    pub vision_max_edge: u32,
    pub image_detail: String,
}

impl Default for Vision {
    fn default() -> Self {
        Self {
            vision_max_edge: 1280,
            image_detail: "auto".into(),
        }
    }
}

impl From<&crate::config::ProviderConfig> for Vision {
    fn from(provider: &crate::config::ProviderConfig) -> Self {
        let defaults = Self::default();
        Self {
            vision_max_edge: provider.vision_max_edge.unwrap_or(defaults.vision_max_edge),
            image_detail: provider
                .vision_detail
                .clone()
                .unwrap_or(defaults.image_detail),
        }
    }
}

impl Vision {
    pub(in crate::models) fn validate(self) -> Result<Self, ModelError> {
        if self.vision_max_edge == 0
            || !matches!(
                self.image_detail.as_str(),
                "auto" | "high" | "low" | "original"
            )
        {
            return Err(ModelError::Config(
                "Invalid brain viewport size or image detail".into(),
            ));
        }
        Ok(self)
    }
}

/// Encode off the async executor, preserving aspect ratio without upscaling.
pub async fn jpeg(frame: Arc<RgbaImage>, limit: u32) -> Result<String, ModelError> {
    encode(frame, limit, usize::MAX, None).await
}

/// The same, with a ring where the last click landed.
pub(in crate::models) async fn marked(
    frame: Arc<RgbaImage>,
    limit: u32,
    click: Option<(f64, f64)>,
) -> Result<String, ModelError> {
    encode(frame, limit, usize::MAX, click).await
}

pub(in crate::models) async fn realtime_jpeg(
    frame: Arc<RgbaImage>,
    limit: u32,
) -> Result<String, ModelError> {
    encode(frame, limit, 256 * 1024, None).await
}

/// What an enlarged area really shows: left, top, width and height in pixels.
fn cut((width, height): (u32, u32), (x, y, w, h): (f64, f64, f64, f64)) -> [u32; 4] {
    /// Less than this shows nothing that could be recognized.
    const LEAST: u32 = 48;
    // A very small area grows around its middle.
    let part = |at: f64, part: f64, all: u32| {
        let size = ((part * f64::from(all)).round() as u32).max(LEAST).min(all).max(1);
        let middle = ((at + part / 2.0) * f64::from(all)) as u32;
        (middle.saturating_sub(size / 2).min(all.saturating_sub(size)), size)
    };
    let ((left, w), (top, h)) = (part(x, w, width), part(y, h, height));
    [left, top, w, h]
}

/// The same as fractions of the picture.
pub(in crate::models) fn shown(frame: &RgbaImage, area: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (width, height) = frame.dimensions();
    let [left, top, w, h] = cut((width, height), area).map(f64::from);
    let (width, height) = (f64::from(width), f64::from(height));
    (left / width, top / height, w / width, h / height)
}

/// An area of the picture, enlarged: left, top, width and height as fractions.
pub(in crate::models) async fn closer(
    frame: Arc<RgbaImage>,
    area: (f64, f64, f64, f64),
) -> Result<String, ModelError> {
    const EDGE: u32 = 1024;
    let [left, top, w, h] = cut(frame.dimensions(), area);
    let part = tokio::task::spawn_blocking(move || {
        let part = image::imageops::crop_imm(frame.as_ref(), left, top, w, h);
        let scale = (f64::from(EDGE) / f64::from(w.max(h))).clamp(1.0, 8.0);
        let size = |n: u32| (f64::from(n) * scale).round() as u32;
        image::imageops::resize(&*part, size(w), size(h), FilterType::CatmullRom)
    });
    let part = part
        .await
        .map_err(|_| ModelError::Unavailable("Image encoder".into()))?;
    jpeg(Arc::new(part), EDGE).await
}

fn fit_dimensions(width: u32, height: u32, limit: u32) -> (u32, u32) {
    let ratio = (f64::from(limit) / f64::from(width)).min(f64::from(limit) / f64::from(height));
    let new_w = ((f64::from(width) * ratio).round() as u32).max(1);
    let new_h = ((f64::from(height) * ratio).round() as u32).max(1);
    (new_w, new_h)
}

fn rgba_to_rgb(frame: &RgbaImage) -> RgbImage {
    let mut rgb = Vec::with_capacity(frame.width() as usize * frame.height() as usize * 3);
    for px in frame.as_raw().as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    RgbImage::from_raw(frame.width(), frame.height(), rgb)
        .expect("rgb buffer length matches image dimensions")
}

async fn encode(
    frame: Arc<RgbaImage>,
    limit: u32,
    max_bytes: usize,
    click: Option<(f64, f64)>,
) -> Result<String, ModelError> {
    tokio::task::spawn_blocking(move || {
        let (width, height) = frame.dimensions();
        if width == 0 || height == 0 {
            return Err(ModelError::Protocol("Empty screen capture".into()));
        }
        let mut rgb = if width.max(height) > limit {
            let (new_w, new_h) = fit_dimensions(width, height, limit);
            let resized =
                image::imageops::resize(frame.as_ref(), new_w, new_h, FilterType::Triangle);
            rgba_to_rgb(&resized)
        } else {
            rgba_to_rgb(frame.as_ref())
        };
        if let Some(at) = click {
            mark::ring(&mut rgb, at);
        }
        let mut bytes = Vec::with_capacity(64 * 1024);
        loop {
            bytes.clear();
            JpegEncoder::new_with_quality(&mut bytes, 85)
                .encode_image(&rgb)
                .map_err(|_| ModelError::Protocol("Cannot encode screen capture".into()))?;
            if bytes.len().div_ceil(3) * 4 <= max_bytes {
                return Ok(STANDARD.encode(&bytes));
            }
            rgb = image::imageops::resize(
                &rgb,
                (rgb.width() * 3 / 4).max(1),
                (rgb.height() * 3 / 4).max(1),
                FilterType::Triangle,
            );
        }
    })
    .await
    .map_err(|_| ModelError::Unavailable("Image encoder".into()))?
}

pub fn tool_result(result: ResultMsg) -> Value {
    result.wire_payload()
}

pub(in crate::models) fn pcm(encoded: &str) -> Result<crate::models::Pcm, ModelError> {
    use super::transport::invalid_response;
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid_response())?;
    if !bytes.len().is_multiple_of(2) {
        return Err(invalid_response());
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i16::from_le_bytes(*s))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::DynamicImage;

    #[tokio::test]
    async fn an_area_is_cut_out_and_enlarged() {
        // Left half black, right half white, one red icon of 20 pixels.
        let frame = Arc::new(RgbaImage::from_fn(1000, 500, |x, y| match (x, y) {
            (800..820, 400..420) => image::Rgba([255, 0, 0, 255]),
            (0..500, _) => image::Rgba([0, 0, 0, 255]),
            _ => image::Rgba([255; 4]),
        }));
        let look = async |area| image::load_from_memory(&STANDARD.decode(closer(frame.clone(), area).await.unwrap()).unwrap()).unwrap().to_rgb8();
        let icon = look((0.8, 0.8, 0.02, 0.04)).await;
        assert_eq!(icon.dimensions(), (384, 384), "48 pixels, eight times as large");
        assert!(icon.get_pixel(192, 192)[0] > 200 && icon.get_pixel(192, 192)[1] < 60, "the icon is in the middle");
        assert!(icon.get_pixel(5, 5)[1] > 200);
        // At the edge it stays inside the picture.
        let corner = look((0.0, 0.0, 0.01, 0.01)).await;
        assert!(corner.get_pixel(10, 10)[0] < 40);
        assert_eq!(look((0.0, 0.0, 1.0, 1.0)).await.dimensions(), (1024, 512));
    }

    #[tokio::test]
    async fn jpeg_encoding_matches_dynamic_image_reference_for_shared_frames() {
        for ((w, h), limit) in [
            ((1920, 1080), 1024),
            ((1080, 1920), 1024),
            ((1366, 768), 1024),
            ((640, 480), 1024),
            ((1, 500), 100),
        ] {
            let raw = RgbaImage::from_fn(w, h, |x, y| {
                image::Rgba([
                    ((x.wrapping_mul(17) ^ y.wrapping_mul(31)) & 0xff) as u8,
                    ((x.wrapping_add(y).wrapping_mul(13)) & 0xff) as u8,
                    ((y.wrapping_mul(7)) & 0xff) as u8,
                    255,
                ])
            });
            let shared = Arc::new(raw);
            let _keep_shared = Arc::clone(&shared);

            let actual = jpeg(Arc::clone(&shared), limit).await.unwrap();

            let dyn_img = DynamicImage::ImageRgba8(Arc::unwrap_or_clone(shared));
            let dyn_img = if dyn_img.width().max(dyn_img.height()) > limit {
                dyn_img.resize(limit, limit, FilterType::Triangle)
            } else {
                dyn_img
            };
            let rgb = dyn_img.into_rgb8();
            let mut ref_bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut ref_bytes, 85)
                .encode_image(&rgb)
                .unwrap();
            let expected = STANDARD.encode(ref_bytes);

            assert_eq!(actual, expected, "JPEG mismatch for {w}x{h} limit={limit}");
        }
    }
}
