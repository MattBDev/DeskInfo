//! # Pictures: loading, fitting on the screen, saving
//!
//! WIC works as a chain of small steps: a *decoder* reads the file, a *flip-rotator* turns it, a
//! *format converter* changes the pixel layout, a *clipper* cuts out a part, a *scaler* resizes.
//! Each step takes the previous one as its source, a bit like Java's
//! `new BufferedReader(new InputStreamReader(...))`. Nothing is computed until the end of the
//! chain is read.

use super::{Gfx, Target, to_d2d_rect};
use crate::config::Fit;
use crate::layout::{self, RectF};
use crate::win::to_hstring;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_EXTEND_MODE_WRAP, ID2D1Bitmap,
    ID2D1RenderTarget,
};
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppPBGRA,
    IWICBitmap, IWICBitmapFrameDecode, IWICBitmapSource, WICBitmapCacheOnLoad,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapLockWrite, WICBitmapPaletteTypeMedianCut, WICBitmapTransformOptions,
    WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Variant::VT_UI2;
use windows_core::{Interface, Result};

/// Where a photo's "which way up" number is stored. Phones often save photos sideways and set
/// this tag (number 274 in the EXIF standard) instead of turning the pixels.
const ORIENTATION_QUERIES: [&str; 2] = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"];

/// A picture loaded into memory, already turned the right way up.
#[derive(Clone)]
pub struct Image {
    source: IWICBitmapSource,
    pub width: u32,
    pub height: u32,
}

impl Gfx {
    /// Loads any picture Windows has a codec for: JPEG, PNG, BMP, GIF, TIFF, and HEIC, WebP or
    /// JPEG XR when their codecs are installed.
    pub fn load_image(&self, path: &str) -> Result<Image> {
        // SAFETY: each WIC call returns a new object or an error; `?` stops at the first error.
        unsafe {
            let decoder = self.wic.CreateDecoderFromFilename(
                &to_hstring(path),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let frame = decoder.GetFrame(0)?; // the first picture in the file
            // `cast` asks a COM object for another of its interfaces, like a Java cast.
            let mut source: IWICBitmapSource = frame.cast()?;

            if let Some(rotation) = rotation_for(&frame) {
                let rotator = self.wic.CreateBitmapFlipRotator()?;
                rotator.Initialize(&source, rotation)?;
                source = rotator.cast()?;
            }

            let converter = self.wic.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )?;
            // Decode the whole picture into memory now, so the file is closed and drawing it on
            // several monitors doesn't decode it again.
            let bitmap = self
                .wic
                .CreateBitmapFromSource(&converter, WICBitmapCacheOnLoad)?;
            let (mut width, mut height) = (0, 0);
            bitmap.GetSize(&mut width, &mut height)?;
            Ok(Image {
                source: bitmap.cast()?,
                width,
                height,
            })
        }
    }

    /// Loads a picture for the panel. `width_for` gets the picture's own width and returns the
    /// width to draw it at; the height keeps the picture's shape. The shrinking happens here, once, with the best (cubic) filter, so
    /// only the pixels actually drawn stay in memory: a 831×831 logo shown 189 wide keeps 189×189
    /// pixels.
    ///
    /// With `transparent`, pixels the colour of the top-left one become see-through. That's for
    /// logos saved without transparency, as every BgInfo logo is. Pictures that have their own
    /// transparency (PNG, WebP, GIF, TIFF) keep it either way: the pixel format below has alpha.
    pub(super) fn load_picture(
        &self,
        path: &str,
        width_for: impl Fn(u32) -> u32,
        transparent: bool,
    ) -> Result<Image> {
        let image = self.load_image(path)?;
        let width = width_for(image.width);
        // SAFETY: WIC calls on objects we own. The locked pixel buffer is only used while
        // `lock` is alive, and only inside the size `GetDataPointer` reported.
        unsafe {
            let mut source = image.source.clone();
            if transparent {
                // A copy we're allowed to change, in premultiplied BGRA.
                let bitmap = self
                    .wic
                    .CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
                let everything = WICRect {
                    X: 0,
                    Y: 0,
                    Width: image.width as i32,
                    Height: image.height as i32,
                };
                {
                    let lock = bitmap.Lock(&everything, WICBitmapLockWrite.0 as u32)?;
                    let stride = lock.GetStride()? as usize;
                    let (mut size, mut data) = (0u32, std::ptr::null_mut::<u8>());
                    lock.GetDataPointer(&mut size, &mut data)?;
                    let pixels = std::slice::from_raw_parts_mut(data, size as usize);
                    clear_background(pixels, stride, image.width as usize, image.height as usize);
                }
                source = bitmap.cast()?;
            }
            let (out_width, out_height) = if width == 0 || width == image.width {
                (image.width, image.height)
            } else {
                let height = (image.height as f32 * width as f32 / image.width as f32).round();
                (width, (height as u32).max(1))
            };
            if (out_width, out_height) != (image.width, image.height) {
                let scaler = self.wic.CreateBitmapScaler()?;
                scaler.Initialize(
                    &source,
                    out_width,
                    out_height,
                    WICBitmapInterpolationModeHighQualityCubic,
                )?;
                // Do the shrinking now and keep only the result.
                source = self
                    .wic
                    .CreateBitmapFromSource(&scaler, WICBitmapCacheOnLoad)?
                    .cast()?;
            }
            Ok(Image {
                source,
                width: out_width,
                height: out_height,
            })
        }
    }

    /// Makes a Direct2D bitmap of `image` for this canvas.
    ///
    /// # Safety
    /// `canvas` must be a live render target.
    pub(super) unsafe fn d2d_bitmap(
        &self,
        canvas: &ID2D1RenderTarget,
        image: &Image,
    ) -> Result<ID2D1Bitmap> {
        // SAFETY: see the function's safety note.
        unsafe { canvas.CreateBitmapFromWicBitmap(&image.source, None) }
    }

    /// Can Windows read this picture?
    pub fn can_decode(&self, path: &str) -> bool {
        self.load_image(path).is_ok()
    }

    /// Saves a finished bitmap as a PNG file.
    pub fn save_png(&self, bitmap: &IWICBitmap, path: &str) -> Result<()> {
        // SAFETY: the usual WIC encoder sequence: stream → encoder → frame → write → commit.
        // The null pointers mean "no extra options".
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromFilename(&to_hstring(path), GENERIC_WRITE.0)?;
            let encoder = self
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            let (mut width, mut height) = (0, 0);
            bitmap.GetSize(&mut width, &mut height)?;
            frame.SetSize(width, height)?;

            // A wallpaper has no see-through parts, so 24-bit colour (no alpha) makes a smaller
            // file. `SetPixelFormat` may change `format` if the encoder wants something else;
            // then we hand it the bitmap as it is and let WIC convert.
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format)?;
            if format == GUID_WICPixelFormat24bppBGR {
                let converter = self.wic.CreateFormatConverter()?;
                converter.Initialize(
                    bitmap,
                    &format,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeMedianCut,
                )?;
                frame.WriteSource(&converter, std::ptr::null())?;
            } else {
                frame.WriteSource(bitmap, std::ptr::null())?;
            }
            frame.Commit()?;
            encoder.Commit()?;
            Ok(())
        }
    }

    /// Draws `image` on the canvas, placed the way `fit` says.
    ///
    /// # Safety
    /// Must be called between the canvas's `BeginDraw` and `EndDraw`.
    pub(super) unsafe fn draw_image(
        &self,
        canvas: &ID2D1RenderTarget,
        image: &Image,
        fit: Fit,
        target: &Target,
    ) -> Result<()> {
        let screen = RectF::new(0.0, 0.0, target.width as f32, target.height as f32);
        if fit == Fit::Tile {
            // SAFETY: as for this function.
            return unsafe { draw_tiled(canvas, image, screen) };
        }
        let area = if fit == Fit::Span {
            target.span
        } else {
            screen
        };
        let placed = layout::fit_image(image.width as f32, image.height as f32, area, fit);

        // Only the part of the picture that lands on the screen is scaled: faster, and safe
        // for pictures much wider or taller than the screen.
        let visible_left = placed.x.max(0.0);
        let visible_top = placed.y.max(0.0);
        let visible_right = placed.right().min(screen.w);
        let visible_bottom = placed.bottom().min(screen.h);
        if visible_right <= visible_left || visible_bottom <= visible_top {
            return Ok(());
        }

        // The same area in the picture's own pixels.
        let scale_x = image.width as f32 / placed.w;
        let scale_y = image.height as f32 / placed.h;
        let x =
            (((visible_left - placed.x) * scale_x).floor() as i32).clamp(0, image.width as i32 - 1);
        let y =
            (((visible_top - placed.y) * scale_y).floor() as i32).clamp(0, image.height as i32 - 1);
        let crop = WICRect {
            X: x,
            Y: y,
            Width: (((visible_right - placed.x) * scale_x).ceil() as i32).min(image.width as i32)
                - x,
            Height: (((visible_bottom - placed.y) * scale_y).ceil() as i32)
                .min(image.height as i32)
                - y,
        };
        if crop.Width <= 0 || crop.Height <= 0 {
            return Ok(());
        }

        let out_width = (visible_right - visible_left).round().max(1.0) as u32;
        let out_height = (visible_bottom - visible_top).round().max(1.0) as u32;
        // SAFETY: WIC and Direct2D calls on objects we own; see the function's safety note.
        unsafe {
            let clipper = self.wic.CreateBitmapClipper()?;
            clipper.Initialize(&image.source, &crop)?;
            let source: IWICBitmapSource =
                if out_width as i32 == crop.Width && out_height as i32 == crop.Height {
                    clipper.cast()? // already the right size
                } else {
                    let scaler = self.wic.CreateBitmapScaler()?;
                    scaler.Initialize(
                        &clipper,
                        out_width,
                        out_height,
                        WICBitmapInterpolationModeHighQualityCubic,
                    )?;
                    scaler.cast()?
                };
            let bitmap = canvas.CreateBitmapFromWicBitmap(&source, None)?;
            let destination = RectF::new(
                visible_left.round(),
                visible_top.round(),
                out_width as f32,
                out_height as f32,
            );
            canvas.DrawBitmap(
                &bitmap,
                Some(&to_d2d_rect(destination)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        Ok(())
    }
}

/// Makes every pixel that has the top-left pixel's colour see-through. `pixels` are 4 bytes each
/// (blue, green, red, alpha), `stride` bytes per row. Premultiplied alpha means a see-through
/// pixel is all zeros.
fn clear_background(pixels: &mut [u8], stride: usize, width: usize, height: usize) {
    if pixels.len() < 4 {
        return;
    }
    let key = [pixels[0], pixels[1], pixels[2], pixels[3]];
    for y in 0..height {
        for x in 0..width {
            let at = y * stride + x * 4;
            if let Some(pixel) = pixels.get_mut(at..at + 4)
                && pixel == key
            {
                pixel.fill(0);
            }
        }
    }
}

/// The rotation a photo needs, from its EXIF orientation tag (if it has one).
fn rotation_for(frame: &IWICBitmapFrameDecode) -> Option<WICBitmapTransformOptions> {
    // SAFETY: a PROPVARIANT is a tagged union like VARIANT (see `sysinfo/wmi.rs`). We only read
    // `uiVal` after checking the tag says it holds an unsigned 16-bit number, and free it after.
    let orientation = unsafe {
        let reader = frame.GetMetadataQueryReader().ok()?;
        let mut value = PROPVARIANT::default();
        let found = ORIENTATION_QUERIES.iter().find_map(|query| {
            if reader
                .GetMetadataByName(&to_hstring(query), &mut value)
                .is_ok()
                && value.Anonymous.Anonymous.vt == VT_UI2
            {
                Some(value.Anonymous.Anonymous.Anonymous.uiVal)
            } else {
                None
            }
        });
        let _ = PropVariantClear(&mut value);
        found
    };
    // EXIF numbers: 1 = upright, 3 = upside down, 6 and 8 = on its side.
    match orientation {
        Some(3) => Some(WICBitmapTransformRotate180),
        Some(6) => Some(WICBitmapTransformRotate90),
        Some(8) => Some(WICBitmapTransformRotate270),
        _ => None,
    }
}

/// Repeats the picture across the whole screen, at its own size.
///
/// # Safety
/// Must be called between the canvas's `BeginDraw` and `EndDraw`.
unsafe fn draw_tiled(canvas: &ID2D1RenderTarget, image: &Image, screen: RectF) -> Result<()> {
    // A "bitmap brush" paints with a picture instead of a colour; WRAP makes it repeat.
    unsafe {
        let bitmap = canvas.CreateBitmapFromWicBitmap(&image.source, None)?;
        let properties = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        };
        let brush = canvas.CreateBitmapBrush(&bitmap, Some(&properties), None)?;
        canvas.FillRectangle(&to_d2d_rect(screen), &brush);
    }
    Ok(())
}
