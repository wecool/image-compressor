use std::fs::File;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngDecoder, PngEncoder};
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::imageops::FilterType;
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageError, ImageFormat, ImageResult, Limits,
    RgbaImage,
};

const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Format {
    Jpeg,
    Png,
    Webp,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG",
            Self::Png => "PNG",
            Self::Webp => "WebP",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Jpeg => &["jpg", "jpeg"],
            Self::Png => &["png"],
            Self::Webp => &["webp"],
        }
    }
}

pub struct Source {
    pub path: PathBuf,
    pub format: Format,
    original: Arc<Vec<u8>>,
    pixels: DynamicImage,
}

impl Source {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let read_error = |error| format!("无法读取图片。{error}");
        let file = File::open(&path).map_err(read_error)?;
        if file.metadata().map_err(read_error)?.len() > MAX_FILE_BYTES {
            return Err("图片文件大于 512 MiB，无法打开。".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(read_error)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err("图片文件大于 512 MiB，无法打开。".into());
        }

        let data = Cursor::new(bytes.as_slice());
        let animated = "这张图片包含动画，请选择静态图片。";
        let (format, pixels) = match image::guess_format(&bytes) {
            Ok(ImageFormat::Jpeg) => {
                let decoder = JpegDecoder::new(data).map_err(decode_error)?;
                (Format::Jpeg, decode(decoder).map_err(decode_error)?)
            }
            Ok(ImageFormat::Png) => {
                let decoder =
                    PngDecoder::with_limits(data, Limits::default()).map_err(decode_error)?;
                if decoder.is_apng().map_err(decode_error)? {
                    return Err(animated.into());
                }
                (Format::Png, decode(decoder).map_err(decode_error)?)
            }
            Ok(ImageFormat::WebP) => {
                let decoder = WebPDecoder::new(data).map_err(decode_error)?;
                if decoder.has_animation() {
                    return Err(animated.into());
                }
                (Format::Webp, decode(decoder).map_err(decode_error)?)
            }
            _ => return Err("请选择 JPG、PNG 或 WebP 静态图片。".into()),
        };

        Ok(Self {
            path,
            format,
            original: Arc::new(bytes),
            pixels,
        })
    }

    pub fn len(&self) -> usize {
        self.original.len()
    }

    pub fn dimensions(&self) -> [u32; 2] {
        [self.pixels.width(), self.pixels.height()]
    }

    pub fn thumbnail(&self) -> RgbaImage {
        const EDGE: u32 = 960;
        if self.pixels.width().max(self.pixels.height()) > EDGE {
            self.pixels
                .resize(EDGE, EDGE, FilterType::Triangle)
                .into_rgba8()
        } else {
            self.pixels.to_rgba8()
        }
    }

    pub fn suggested_name(&self) -> String {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let extensions = self.format.extensions();
        let actual_extension = self.path.extension().unwrap_or_default().to_string_lossy();
        let extension = extensions
            .iter()
            .copied()
            .find(|ext| ext.eq_ignore_ascii_case(&actual_extension))
            .unwrap_or(extensions[0]);

        let first = format!("{stem}_压缩.{extension}");
        if !self.path.with_file_name(&first).exists() {
            return first;
        }
        for index in 2.. {
            let name = format!("{stem}_压缩_{index}.{extension}");
            if !self.path.with_file_name(&name).exists() {
                return name;
            }
        }
        unreachable!()
    }
}

fn decode(mut decoder: impl ImageDecoder) -> ImageResult<DynamicImage> {
    let mut limits = Limits::default();
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn decode_error(error: ImageError) -> String {
    match error {
        ImageError::Limits(_) => "图片解码所需内存过大，请选择分辨率较低的图片。".into(),
        _ => format!("无法解码图片。{error}"),
    }
}

pub struct Output {
    pub bytes: Arc<Vec<u8>>,
    pub dimensions: [u32; 2],
}

pub fn compress(source: &Source, target: usize) -> Result<Output, String> {
    let original = source.dimensions();
    if source.len() <= target {
        return Ok(Output {
            bytes: Arc::clone(&source.original),
            dimensions: original,
        });
    }

    let longest = original[0].max(original[1]);
    let mut edge = longest;
    loop {
        let dimensions = original.map(|side| {
            ((u64::from(side) * u64::from(edge) + u64::from(longest / 2)) / u64::from(longest))
                .max(1) as u32
        });
        let resized;
        let pixels = if dimensions == original {
            &source.pixels
        } else {
            resized =
                source
                    .pixels
                    .resize_exact(dimensions[0], dimensions[1], FilterType::Triangle);
            &resized
        };

        let bytes = match source.format {
            Format::Jpeg => fit_jpeg(pixels, target, if edge == 1 { 1 } else { 40 }),
            _ => encode_lossless(pixels, source.format),
        }
        .map_err(|error| format!("无法编码图片。{error}"))?;

        if bytes.len() <= target {
            return Ok(Output {
                bytes: Arc::new(bytes),
                dimensions,
            });
        }
        if edge == 1 {
            return Err(format!(
                "目标太小。当前编码的最小图片需要 {} 字节，请调大目标。",
                bytes.len()
            ));
        }

        let scale = (target as f64 / bytes.len() as f64)
            .sqrt()
            .clamp(0.25, 0.96);
        edge = ((f64::from(edge) * scale) as u32).clamp(1, edge - 1);
    }
}

fn fit_jpeg(pixels: &DynamicImage, target: usize, minimum: u8) -> ImageResult<Vec<u8>> {
    let encode = |quality| {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(pixels)?;
        Ok::<_, ImageError>(bytes)
    };

    let mut best = encode(minimum)?;
    if best.len() > target {
        return Ok(best);
    }

    let (mut low, mut high) = (minimum + 1, 95);
    while low <= high {
        let quality = low + (high - low) / 2;
        let bytes = encode(quality)?;
        if bytes.len() <= target {
            best = bytes;
            low = quality + 1;
        } else {
            high = quality - 1;
        }
    }
    Ok(best)
}

fn encode_lossless(pixels: &DynamicImage, format: Format) -> ImageResult<Vec<u8>> {
    let mut bytes = Vec::new();
    let color = pixels.color().into();
    let (width, height) = (pixels.width(), pixels.height());
    match format {
        Format::Png => {
            PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, PngFilter::Adaptive)
                .write_image(pixels.as_bytes(), width, height, color)?
        }
        Format::Webp => WebPEncoder::new_lossless(&mut bytes).write_image(
            pixels.as_bytes(),
            width,
            height,
            color,
        )?,
        Format::Jpeg => unreachable!("JPEG uses the quality search"),
    }
    Ok(bytes)
}

pub fn save(path: &Path, output: &[u8]) -> Result<(), String> {
    fn save_file(path: &Path, output: &[u8]) -> io::Result<()> {
        let directory = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(output)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|error| error.error)?;
        Ok(())
    }

    save_file(path, output).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            "该文件名已存在，请换个名字保存。".into()
        } else {
            format!("无法保存图片。{error}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(format: Format) -> Source {
        let mut noise = 123_u32;
        let pixels = RgbaImage::from_fn(160, 100, |_, _| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba(noise.to_le_bytes())
        });
        let pixels = DynamicImage::ImageRgba8(pixels);
        let original = match format {
            Format::Jpeg => {
                let mut bytes = Vec::new();
                JpegEncoder::new_with_quality(&mut bytes, 95)
                    .encode_image(&pixels)
                    .unwrap();
                bytes
            }
            _ => encode_lossless(&pixels, format).unwrap(),
        };
        let folder = tempfile::tempdir().unwrap();
        let path = folder
            .path()
            .join(format!("test.{}", format.extensions()[0]));
        std::fs::write(&path, &original).unwrap();
        Source::open(path).unwrap()
    }

    #[test]
    fn exports_valid_images_within_the_byte_limit() {
        for (format, image_format) in [
            (Format::Jpeg, ImageFormat::Jpeg),
            (Format::Png, ImageFormat::Png),
            (Format::Webp, ImageFormat::WebP),
        ] {
            let source = example(format);
            let target = source.len() / 4;
            let output = compress(&source, target).unwrap();
            assert!(output.bytes.len() <= target);
            assert_eq!(image::guess_format(&output.bytes).unwrap(), image_format);
            let decoded = image::load_from_memory(&output.bytes).unwrap();
            assert_eq!([decoded.width(), decoded.height()], output.dimensions);
            assert_eq!(decoded.color().has_alpha(), !matches!(format, Format::Jpeg));
        }
    }

    #[test]
    fn copies_a_file_that_already_fits_and_rejects_an_impossible_limit() {
        let source = example(Format::Jpeg);
        let output = compress(&source, source.len()).unwrap();
        assert!(Arc::ptr_eq(&source.original, &output.bytes));
        assert!(compress(&source, 1).err().unwrap().contains("目标太小"));
    }

    #[test]
    fn saves_into_a_new_file_without_overwriting_an_existing_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("compressed.png");
        save(&path, b"original result").unwrap();
        assert!(save(&path, b"new result").is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"original result");
    }
}
