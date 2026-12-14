//! Wallpaper pictures: read from the folder the user puts them in, kept
//! as a bounded PNG on /metadata, and drawn under the pages' own colour.
//! A wallpaper is scaled to cover the screen and held small enough that
//! drawing it under a page stays cheap.

use crate::{Canvas, Rgba};
use anyhow::{Context, Result, bail, ensure};
use jpeg_decoder::PixelFormat;
use std::io::{Cursor, Write};
use std::path::{Component, Path};
use std::sync::Arc;

/// Where the user puts the pictures offered on the wallpaper page.
pub const SOURCE: &str = "/sdcard/Skyward/wallpaper";
/// The largest picture read, whether a source picture or the saved one.
pub const MAX_FILE: usize = 24 * 1024 * 1024;
/// The most pixels a picture may declare, so a small file cannot ask for
/// all the memory.
const MAX_PIXELS: u64 = 20_000_000;
/// The longest edge a picture may have.
const MAX_EDGE: u32 = 8192;
/// The largest size a wallpaper is kept at across and down.
const MAX_SAVED_WIDTH: u32 = 720;
const MAX_SAVED_HEIGHT: u32 = 1600;
/// The built-in wallpaper shown until a picture is chosen, and again after
/// the default is restored, cropped to the phones' tall screens.
const DEFAULT_IMAGE: &[u8] = include_bytes!("../../../assets/default-wallpaper.jpg");

/// A wallpaper picture, kept as RGBA8 rows scaled to cover the screen it
/// was chosen for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

/// A wallpaper prepared for a page canvas of one size, one theme colour
/// and one light or dark mode, kept so drawing it again does no scaling.
pub(crate) struct Backdrop {
    source: Wallpaper,
    size: (u32, u32),
    tint: (Rgba, bool),
    pixels: Vec<u8>,
}

/// Whether 'name' is a plain JPEG or PNG file name: no folder, no control
/// character, and an extension the decoder takes.
pub fn image_name(name: &str) -> bool {
    name.len() <= 255
        && !name.chars().any(char::is_control)
        && matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
        && Path::new(name).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
            ["jpg", "jpeg", "png"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        width > 0 && height > 0 && width <= MAX_EDGE && height <= MAX_EDGE && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "unsupported wallpaper dimensions {width}×{height}"
    );
    Ok(())
}

impl Wallpaper {
    /// The built-in default wallpaper for a screen of 'screen' pixels.
    pub fn default_for(screen: (u32, u32)) -> Result<Self> {
        Self::decode(DEFAULT_IMAGE, screen).context("decode the default wallpaper")
    }

    /// Decode a JPEG or PNG picture 'bytes' for a screen of 'screen'
    /// pixels, scaling it to cover the screen and keeping it within
    /// MAX_SAVED_WIDTH × MAX_SAVED_HEIGHT.
    pub fn decode(bytes: &[u8], screen: (u32, u32)) -> Result<Self> {
        ensure!(bytes.len() <= MAX_FILE, "wallpaper file is too large");
        ensure!(screen.0 > 0 && screen.1 > 0, "invalid screen size");
        let image = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let mut decoder = png::Decoder::new(Cursor::new(bytes));
            decoder.set_transformations(png::Transformations::normalize_to_color8());
            decoder.set_limits(png::Limits { bytes: 16 * 1024 * 1024 });
            let mut reader = decoder.read_info().context("read PNG header")?;
            let (width, height) = reader.info().size();
            check_size(width, height)?;
            let mut pixels = vec![0; reader.output_buffer_size()];
            let frame = reader.next_frame(&mut pixels).context("decode PNG")?;
            let channels = match frame.color_type {
                png::ColorType::Grayscale => 1,
                png::ColorType::GrayscaleAlpha => 2,
                png::ColorType::Rgb => 3,
                png::ColorType::Rgba => 4,
                png::ColorType::Indexed => bail!("PNG palette was not expanded"),
            };
            (frame.width, frame.height, pixels, channels, false)
        } else if bytes.starts_with(b"\xff\xd8") {
            let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
            decoder.set_max_decoding_buffer_size(MAX_PIXELS as usize * 4);
            decoder.read_info().context("read JPEG header")?;
            let info = decoder.info().context("missing JPEG dimensions")?;
            check_size(info.width.into(), info.height.into())?;
            let (width, height) = decoder.scale(screen.0.min(MAX_SAVED_WIDTH) as u16, screen.1.min(MAX_SAVED_HEIGHT) as u16)?;
            let pixels = decoder.decode().context("decode JPEG")?;
            match info.pixel_format {
                PixelFormat::L8 => (width.into(), height.into(), pixels, 1, false),
                PixelFormat::RGB24 => (width.into(), height.into(), pixels, 3, false),
                PixelFormat::CMYK32 => (width.into(), height.into(), pixels, 4, true),
                PixelFormat::L16 => bail!("16-bit JPEG wallpapers are not supported"),
            }
        } else {
            bail!("not a JPEG or PNG image");
        };

        let (source_width, source_height, bytes, channels, cmyk) = image;
        ensure!(bytes.len() >= source_width as usize * source_height as usize * channels, "incomplete wallpaper pixels");
        let scale = (MAX_SAVED_WIDTH as f64 / screen.0 as f64).min(MAX_SAVED_HEIGHT as f64 / screen.1 as f64).min(1.0);
        let (width, height) = (
            (screen.0 as f64 * scale).round().max(1.0) as u32,
            (screen.1 as f64 * scale).round().max(1.0) as u32,
        );
        let (xs, ys) = cover(source_width, source_height, width, height);
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in ys {
            for &x in &xs {
                let start = (y * source_width as usize + x) * channels;
                let sample = &bytes[start..start + channels];
                let rgba = match sample {
                    [grey] => [*grey, *grey, *grey, 255],
                    [grey, alpha] => [*grey, *grey, *grey, *alpha],
                    [red, green, blue] => [*red, *green, *blue, 255],
                    [cyan, magenta, yellow, black] if cmyk => {
                        let rgb = |ink: u8| ((255 - u16::from(ink)) * (255 - u16::from(*black)) / 255) as u8;
                        [rgb(*cyan), rgb(*magenta), rgb(*yellow), 255]
                    }
                    [red, green, blue, alpha] => [*red, *green, *blue, *alpha],
                    _ => unreachable!(),
                };
                pixels.extend_from_slice(&rgba);
            }
        }
        Ok(Self { width, height, pixels: pixels.into() })
    }

    /// Draw a bounded preview of the wallpaper on rows `top` to `top + height`
    /// of `canvas`, scaled to its width, without changing the page.
    pub fn paint_preview(&self, canvas: &mut Canvas, top: u32, height: u32) {
        if height == 0 || canvas.w == 0 {
            return;
        }
        let held = canvas.held();
        let width = canvas.w;
        let bottom = top.saturating_add(height).min(held.end);
        for y in top.max(held.start)..bottom {
            let source_y = ((y - top) as u64 * self.height as u64 / height as u64) as usize;
            canvas.paint_row(y, |x| {
                let source_x = (x as u64 * self.width as u64 / width as u64) as usize;
                let at = (source_y * self.width as usize + source_x) * 4;
                Rgba { r: self.pixels[at], g: self.pixels[at + 1], b: self.pixels[at + 2], a: 255 }
            });
        }
    }

    /// Blend the wallpaper's colours into the sampled field `field` on a
    /// screen of `screen` pixels, so the About page's field carries the
    /// chosen picture under its glow and cards.
    pub(crate) fn blend_into_field(&self, field: &mut crate::glow::Field, screen: (u32, u32), strength: f32) {
        if screen.0 == 0 || screen.1 == 0 || field.cols == 0 || field.rows == 0 {
            return;
        }
        let (xs, ys) = cover(self.width, self.height, screen.0, screen.1);
        let mix = strength.clamp(0.0, 1.0);
        for j in 0..field.rows {
            let y = (j * field.cell).min(screen.1 as usize - 1);
            for i in 0..field.cols {
                let x = (i * field.cell).min(screen.0 as usize - 1);
                let at = (ys[y] * self.width as usize + xs[x]) * 4;
                let pixel = &mut field.rgb[j * field.cols + i];
                for (channel, value) in pixel.iter_mut().zip([self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]]) {
                    *channel = *channel * (1.0 - mix) + f32::from(value) * mix;
                }
            }
        }
    }

    /// Write the wallpaper as an RGBA PNG.
    pub fn write_png(&self, output: impl Write) -> Result<()> {
        let mut encoder = png::Encoder::new(output, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }

    /// Paint the wallpaper under the page colour 'background', lightened
    /// or darkened to match the theme, over the page background 'canvas'
    /// holds. Pixels of another colour, such as cards and text, are left
    /// as they are.
    pub fn paint_background(&self, canvas: &mut Canvas, background: Rgba, dark: bool) {
        let mut cache = None;
        self.paint_background_cached(&mut cache, canvas, background, dark);
    }

    /// As Wallpaper::paint_background, keeping the prepared backdrop in
    /// 'cache' so successive frames of the same page only copy pixels.
    pub(crate) fn paint_background_cached(&self, cache: &mut Option<Backdrop>, canvas: &mut Canvas, background: Rgba, dark: bool) {
        debug_assert!(canvas.whole(), "the wallpaper is painted on the whole panel");
        let back = Backdrop::get(cache, self, canvas, background, dark);
        back.paint_background(canvas, background);
    }
}

impl Backdrop {
    /// The backdrop for 'source' on 'canvas' with 'background' and light
    /// or dark mode, made again when any of those changed.
    pub(crate) fn get<'cache>(cache: &'cache mut Option<Self>, source: &Wallpaper, canvas: &Canvas, background: Rgba, dark: bool) -> &'cache Self {
        let size = (canvas.w, canvas.h);
        let tint = (background.with_alpha(255), dark);
        if cache.as_ref().is_none_or(|old| old.size != size || old.tint != tint || !Arc::ptr_eq(&old.source.pixels, &source.pixels)) {
            let mut pixels = cache.take().map_or_else(Vec::new, |old| old.pixels);
            Self::prepare(&mut pixels, source, size, tint);
            *cache = Some(Self { source: source.clone(), size, tint, pixels });
        }
        cache.as_ref().expect("the wallpaper backdrop is prepared")
    }

    fn prepare(pixels: &mut Vec<u8>, source: &Wallpaper, size: (u32, u32), (background, dark): (Rgba, bool)) {
        let (xs, ys) = cover(source.width, source.height, size.0, size.1);
        let base = [background.r, background.g, background.b, 255];
        let strength = if dark { 115 } else { 100 };
        let stride = size.0 as usize * 4;
        pixels.resize(stride * size.1 as usize, 0);
        let mut previous = None;
        for (row, source_y) in ys.into_iter().enumerate() {
            let start = row * stride;
            if previous == Some(source_y) {
                pixels.copy_within(start - stride..start, start);
                continue;
            }
            previous = Some(source_y);
            let samples = &source.pixels.as_chunks::<4>().0[source_y * source.width as usize..];
            let row = pixels[start..start + stride].as_chunks_mut::<4>().0;
            for (pixel, &source_x) in row.iter_mut().zip(&xs) {
                let image = samples[source_x];
                let alpha = (u32::from(image[3]) * strength + 127) / 255;
                *pixel = flatten(image, base, alpha);
            }
        }
    }

    /// Replace the canvas's background pixels with the prepared backdrop,
    /// leaving anything drawn over it alone.
    fn paint_background(&self, canvas: &mut Canvas, background: Rgba) {
        let expected = [background.r, background.g, background.b, background.a];
        for (pixel, image) in canvas.data.as_chunks_mut::<4>().0.iter_mut().zip(self.pixels.as_chunks::<4>().0) {
            if *pixel == expected {
                pixel.copy_from_slice(image);
            }
        }
    }

    #[cfg(test)]
    fn paint(&self, canvas: &mut Canvas) {
        debug_assert!(canvas.whole() && self.size == (canvas.w, canvas.h));
        for (pixel, &back) in canvas.data.as_chunks_mut::<4>().0.iter_mut().zip(self.pixels.as_chunks::<4>().0) {
            match pixel[3] {
                0 => *pixel = back,
                255 => (),
                alpha => *pixel = flatten(*pixel, back, alpha.into()),
            }
        }
    }
}

#[inline]
fn flatten(surface: [u8; 4], backdrop: [u8; 4], alpha: u32) -> [u8; 4] {
    const LANES: u32 = 0x00ff_00ff;
    let surface = u32::from_le_bytes(surface);
    let backdrop = u32::from_le_bytes(backdrop);
    let mix = |front, back| {
        let sum: u32 = front * alpha + back * (255 - alpha) + 0x0080_0080;
        ((sum + ((sum >> 8) & LANES)) >> 8) & LANES
    };
    let red_blue = mix(surface & LANES, backdrop & LANES);
    let green = mix((surface >> 8) & 0xff, (backdrop >> 8) & 0xff) & 0xff;
    (red_blue | (green << 8) | 0xff00_0000).to_le_bytes()
}

fn cover(width: u32, height: u32, into_width: u32, into_height: u32) -> (Vec<usize>, Vec<usize>) {
    let scale = (into_width as f64 / width as f64).max(into_height as f64 / height as f64);
    let axis = |input: u32, output: u32| {
        let start = (input as f64 - output as f64 / scale) * 0.5;
        (0..output).map(|at| ((start + (at as f64 + 0.5) / scale) as usize).min(input as usize - 1)).collect()
    };
    (axis(width, into_width), axis(height, into_height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_accepts_only_image_basenames() {
        assert!(image_name("山水.JpEg"));
        assert!(image_name("paper.png"));
        for bad in ["../paper.png", "/paper.png", "dir/paper.jpg", "paper.webp", "paper\n.png"] {
            assert!(!image_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn png_round_trip_keeps_alpha_and_theme_masks_leave_foreground_intact() {
        let original = Wallpaper { width: 2, height: 1, pixels: Arc::from([220, 0, 0, 255, 220, 0, 0, 0]) };
        let mut png = Vec::new();
        original.write_png(&mut png).unwrap();
        let wallpaper = Wallpaper::decode(&png, (4, 2)).unwrap();
        assert!(Wallpaper::decode(&png[..12], (4, 2)).is_err());
        for (background, dark) in [(Rgba::rgb(243, 243, 243), false), (Rgba::rgb(0, 0, 0), true)] {
            let mut canvas = Canvas::new(4, 2);
            canvas.clear(background.with_alpha(0));
            let foreground = Rgba::rgb(13, 151, 61);
            canvas.fill_rect(1.0, 0.0, 1.0, 1.0, foreground);
            let previous = canvas.data.clone();
            Backdrop::get(&mut None, &wallpaper, &canvas, background, dark).paint(&mut canvas);
            assert_ne!(canvas.data[..4], previous[..4]);
            assert_eq!(canvas.data[4..8], previous[4..8]);
            assert_eq!(canvas.data[8..16], [background.r, background.g, background.b, 255].repeat(2));
        }
    }

    #[test]
    fn background_replacement_keeps_opaque_cards() {
        let wallpaper = Wallpaper { width: 2, height: 1, pixels: Arc::from([200, 140, 220, 255].repeat(2)) };
        let bg = Rgba::rgb(243, 243, 243);
        let card = Rgba::rgb(255, 255, 255);
        let mut canvas = Canvas::filled(2, 1, bg);
        canvas.fill_rect(1.0, 0.0, 1.0, 1.0, card);
        wallpaper.paint_background(&mut canvas, bg, false);
        assert_ne!(&canvas.data[..4], &[bg.r, bg.g, bg.b, bg.a]);
        assert_eq!(&canvas.data[4..8], &[card.r, card.g, card.b, card.a]);
    }

    #[test]
    fn cached_backdrop_matches_the_per_frame_composite() {
        let source = Wallpaper { width: 3, height: 5, pixels: (0..60).map(|index| (index * 41 + 3) as u8).collect() };
        let alternate = Wallpaper { pixels: Arc::from([80; 60]), ..source.clone() };
        let mut cache = None;
        for (paper, dark, background, height) in [
            (&source, false, Rgba::rgb(243, 243, 243), 17),
            (&source, false, Rgba::rgb(243, 243, 243), 17),
            (&source, false, Rgba::rgb(255, 255, 255), 17),
            (&source, true, Rgba::rgb(0, 0, 0), 17),
            (&alternate, true, Rgba::rgb(0, 0, 0), 17),
            (&alternate, true, Rgba::rgb(0, 0, 0), 21),
        ] {
            let width = 23;
            let mut canvas = Canvas::new(width, height);
            for (index, pixel) in canvas.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *pixel = [12, 231, index as u8, index as u8];
            }
            let mut expected = canvas.data.clone();
            let (xs, ys) = cover(paper.width, paper.height, width, height);
            for y in 2..height as usize - 1 {
                for (x, &source_x) in xs.iter().enumerate() {
                    let start = (ys[y] * paper.width as usize + source_x) * 4;
                    let image = &paper.pixels[start..start + 4];
                    let pixel = &mut expected[(y * width as usize + x) * 4..][..4];
                    let alpha = (u32::from(image[3]) * if dark { 115 } else { 100 } + 127) / 255;
                    let surface_alpha = u32::from(pixel[3]);
                    for (channel, base) in [background.r, background.g, background.b].into_iter().enumerate() {
                        let backdrop = (u32::from(base) * (255 - alpha) + u32::from(image[channel]) * alpha + 127) / 255;
                        pixel[channel] = ((u32::from(pixel[channel]) * surface_alpha + backdrop * (255 - surface_alpha) + 127) / 255) as u8;
                    }
                    pixel[3] = 255;
                }
            }
            let back = Backdrop::get(&mut cache, paper, &canvas, background, dark);
            let pixels = canvas.data.as_chunks_mut::<4>().0;
            for y in 2..height as usize - 1 {
                for x in 0..width as usize {
                    let at = y * width as usize + x;
                    let pixel = &mut pixels[at];
                    let behind: [u8; 4] = back.pixels[at * 4..at * 4 + 4].try_into().unwrap();
                    match pixel[3] {
                        0 => *pixel = behind,
                        255 => (),
                        alpha => *pixel = flatten(*pixel, behind, alpha.into()),
                    }
                }
            }
            assert_eq!(canvas.data, expected);
        }
    }

    #[test]
    fn a_preview_is_painted_only_on_the_rows_held() {
        let wallpaper = Wallpaper { width: 2, height: 1, pixels: Arc::from([10, 20, 30, 255, 40, 50, 60, 255]) };
        let mut canvas = Canvas::band(4, 6, 2..4, 0..4, Rgba::rgb(0, 0, 0));
        wallpaper.paint_preview(&mut canvas, 1, 4);
        assert_eq!(canvas.held(), 2..4);
        assert_eq!(&canvas.data[..4], &[10, 20, 30, 255]);
        assert_eq!(&canvas.data[4..8], &[10, 20, 30, 255]);
    }

    #[test]
    fn the_default_wallpaper_covers_a_phone_screen() {
        let screen = (1440, 3200);
        let wallpaper = Wallpaper::default_for(screen).unwrap();
        assert_eq!((wallpaper.width, wallpaper.height), (MAX_SAVED_WIDTH, MAX_SAVED_HEIGHT));
        assert!(wallpaper.pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn wallpaper_jpeg_import_survives_without_the_source() {
        let source = include_bytes!("../../../assets/hero.jpg");
        let screen = (1080, 2340);
        let wallpaper = Wallpaper::decode(source, screen).unwrap();
        assert!(wallpaper.width <= MAX_SAVED_WIDTH && wallpaper.height <= MAX_SAVED_HEIGHT);
        assert!(wallpaper.pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
        let mut saved = Vec::new();
        wallpaper.write_png(&mut saved).unwrap();
        assert_eq!(Wallpaper::decode(&saved, screen).unwrap(), wallpaper);
        assert!(Wallpaper::decode(&saved[..12], screen).is_err());
    }
}
