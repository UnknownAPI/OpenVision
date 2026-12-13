//! Label images: rasters whose pixel values are names, not brightness.
//!
//! A palette image is read as its indices, not as the colours a viewer
//! shows; 16-bit values are kept.

use std::collections::BTreeMap;

use ov_core::data::DataError;
use ov_core::{Mask, mask::Span};

use crate::files::{Result, error};

pub(super) struct LabelImage {
    pub width: u32,
    pub height: u32,
    pub values: Vec<u16>,
}

/// VOC's colour of a value: its bits spread over red, green and blue.
fn voc_color(value: u16) -> [u8; 3] {
    let mut color = [0u8; 3];
    let mut left = value;
    for bit in (0..8).rev() {
        for (c, channel) in color.iter_mut().enumerate() {
            *channel |= (((left >> c) & 1) as u8) << bit;
        }
        left >>= 3;
    }
    color
}

impl LabelImage {
    pub(super) fn read(bytes: &[u8], place: &str) -> Result<Self> {
        if bytes.starts_with(b"\x89PNG") {
            return Self::read_png(bytes, place);
        }
        if bytes.starts_with(&[0xff, 0xd8]) {
            return error(
                "invalid-mask",
                format!(
                    "`{place}` is a JPEG: its compression changes pixel values, so it is no label image"
                ),
            );
        }
        let image = crate::import::decode_image(bytes, place)?;
        let (width, height) = (image.width(), image.height());
        let channels = image.format().bytes_per_pixel();
        let data = image.rows().flatten();
        Self::from_samples(width, height, channels, data.map(|v| u16::from(*v)), place)
    }

    fn read_png(bytes: &[u8], place: &str) -> Result<Self> {
        let wrong = |e: png::DecodingError| {
            DataError::new("invalid-mask", format!("`{place}` is not a PNG image: {e}"))
        };
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        // Neither the palette nor small depths are expanded.
        decoder.set_transformations(png::Transformations::IDENTITY);
        let mut reader = decoder.read_info().map_err(wrong)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| DataError::new("invalid-mask", format!("`{place}` is too large")))?;
        let mut buffer = vec![0; size];
        let frame = reader.next_frame(&mut buffer).map_err(wrong)?;
        let (width, height) = (frame.width, frame.height);
        let channels = frame.color_type.samples();
        let depth = frame.bit_depth as usize;
        let row = width as usize * channels;
        let samples = buffer[..frame.buffer_size()]
            .chunks_exact(frame.line_size)
            .flat_map(|line| {
                (0..row).map(move |i| match depth {
                    8 => u16::from(line[i]),
                    16 => u16::from_be_bytes([line[2 * i], line[2 * i + 1]]),
                    _ => {
                        let bit = i * depth;
                        let shift = 8 - depth - bit % 8;
                        u16::from(line[bit / 8] >> shift) & ((1 << depth) - 1)
                    }
                })
            });
        Self::from_samples(width, height, channels, samples, place)
    }

    /// Takes the only channel, or colours that are gray or VOC's.
    fn from_samples(
        width: u32,
        height: u32,
        channels: usize,
        samples: impl Iterator<Item = u16>,
        place: &str,
    ) -> Result<Self> {
        let all: Vec<u16> = samples.collect();
        let values = if channels == 1 {
            all
        } else {
            let colors = if channels < 3 { 1 } else { 3 };
            let gray = all
                .chunks_exact(channels)
                .all(|p| p[..colors].iter().all(|v| *v == p[0]));
            if gray {
                all.chunks_exact(channels).map(|p| p[0]).collect()
            } else {
                let table: BTreeMap<[u8; 3], u16> = (0..256).map(|v| (voc_color(v), v)).collect();
                all.chunks_exact(channels)
                    .map(|p| {
                        let color = [p[0], p[1], p[2]].map(|v| u8::try_from(v).unwrap_or(255));
                        table.get(&color).copied()
                    })
                    .collect::<Option<Vec<u16>>>()
                    .ok_or_else(|| {
                        DataError::new(
                            "invalid-mask",
                            format!("`{place}` has colours that name no value"),
                        )
                    })?
            }
        };
        Ok(Self {
            width,
            height,
            values,
        })
    }

    /// The pixels of every value.
    pub(super) fn masks(&self) -> Result<BTreeMap<u16, Mask>> {
        let mut spans: BTreeMap<u16, Vec<Span>> = BTreeMap::new();
        for (row, line) in self
            .values
            .chunks_exact(self.width.max(1) as usize)
            .enumerate()
        {
            let mut start = 0;
            for run in line.chunk_by(|a, b| a == b) {
                spans.entry(run[0]).or_default().push(Span {
                    row: row as u32,
                    start,
                    end: start + run.len() as u32,
                });
                start += run.len() as u32;
            }
        }
        spans
            .into_iter()
            .map(|(value, spans)| {
                Mask::from_spans(self.width, self.height, spans)
                    .map(|mask| (value, mask))
                    .map_err(|e| DataError::new("invalid-mask", e.to_string()))
            })
            .collect()
    }

    pub(super) fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            values: vec![0; width as usize * height as usize],
        }
    }

    /// Writes a value; tells how many other values it replaced.
    pub(super) fn set(&mut self, mask: &Mask, value: u16) -> u64 {
        let mut replaced = 0;
        for s in mask.spans() {
            let row = s.row as usize * self.width as usize;
            for v in &mut self.values[row + s.start as usize..row + s.end as usize] {
                replaced += u64::from(*v != 0 && *v != value);
                *v = value;
            }
        }
        replaced
    }

    /// As a gray PNG of 8 or, where needed, 16 bits.
    pub(super) fn png(&self) -> Result<Vec<u8>> {
        let deep = self.values.iter().any(|v| *v > 255);
        let data: Vec<u8> = if deep {
            self.values.iter().flat_map(|v| v.to_be_bytes()).collect()
        } else {
            self.values.iter().map(|v| *v as u8).collect()
        };
        self.encode(&data, deep, png::ColorType::Grayscale)
    }

    /// As VOC's palette PNG; values are at most 255.
    pub(super) fn palette_png(&self) -> Result<Vec<u8>> {
        let data: Vec<u8> = self.values.iter().map(|v| (*v).min(255) as u8).collect();
        self.encode(&data, false, png::ColorType::Indexed)
    }

    fn encode(&self, data: &[u8], deep: bool, color: png::ColorType) -> Result<Vec<u8>> {
        let failed = |e: png::EncodingError| DataError::new("internal", e.to_string());
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(color);
        encoder.set_depth(if deep {
            png::BitDepth::Sixteen
        } else {
            png::BitDepth::Eight
        });
        if color == png::ColorType::Indexed {
            encoder.set_palette((0..256).flat_map(voc_color).collect::<Vec<u8>>());
        }
        let mut writer = encoder.write_header().map_err(failed)?;
        writer.write_image_data(data).map_err(failed)?;
        writer.finish().map_err(failed)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn voc_colours_are_the_published_ones() {
        // From the development kit's colour map: aeroplane, bicycle, void.
        assert_eq!(voc_color(0), [0, 0, 0]);
        assert_eq!(voc_color(1), [128, 0, 0]);
        assert_eq!(voc_color(2), [0, 128, 0]);
        assert_eq!(voc_color(15), [192, 128, 128]);
        assert_eq!(voc_color(255), [224, 224, 192]);
    }

    #[test]
    fn values_survive_every_encoding() {
        let mut image = LabelImage::empty(5, 3);
        image.values = vec![0, 1, 1, 2, 255, 0, 0, 0, 2, 2, 7, 7, 0, 0, 0];
        for bytes in [image.png().unwrap(), image.palette_png().unwrap()] {
            let back = LabelImage::read(&bytes, "x").unwrap();
            assert_eq!((back.width, back.height), (5, 3));
            assert_eq!(back.values, image.values);
        }
        image.values[4] = 40_000;
        let back = LabelImage::read(&image.png().unwrap(), "x").unwrap();
        assert_eq!(back.values, image.values);
        let masks = back.masks().unwrap();
        assert_eq!(masks[&2].area(), 3);
        assert!(masks[&40_000].contains(4, 0));
    }

    #[test]
    fn colours_that_are_no_values_are_refused() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[128, 0, 0, 0, 128, 0]).unwrap();
        writer.finish().unwrap();
        assert_eq!(LabelImage::read(&bytes, "x").unwrap().values, [1, 2]);
        let at = bytes.len();
        let mut other = Vec::with_capacity(at);
        let mut encoder = png::Encoder::new(&mut other, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[1, 2, 3]).unwrap();
        writer.finish().unwrap();
        assert!(LabelImage::read(&other, "x").is_err());
    }
}
