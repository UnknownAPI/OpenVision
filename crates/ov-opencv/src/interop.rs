//! Conversions between OpenVision images and OpenCV matrices (see
//! `docs/image-interoperability.md` and ADR 0036).
//!
//! **Into OpenCV** an image is *lent*: [`lend`] builds a read-only matrix
//! header over the image's own buffer and passes it to a closure. The
//! header's lifetime is tied to the borrow of the image (`BoxedRef<'_, Mat>`),
//! so it cannot outlive the pixels, and only read-only (`&`) access is given
//! out, so a shared image is never written. The pixels are not copied when
//! the rows are packed and the buffer is aligned for the element type;
//! otherwise they are copied once into a private, packed matrix.
//!
//! Rows padded by a whole number of pixels can also be lent without a copy,
//! as a region of interest of a matrix spanning the full stride. OpenCV
//! treats such a view as part of its parent: functions that extend borders
//! (filters, morphology, derivatives) read the padding as if it were image
//! pixels. That view is therefore offered only by [`lend_pointwise`], for
//! operations that read each pixel by itself (thresholds, histograms, colour
//! conversions); [`lend`] copies padded rows. A generated test caught the
//! difference (padding bytes in a blurred border). [`Lending`] says which
//! path was taken.
//!
//! **Out of OpenCV** every result is copied into a new image
//! ([`image_from_mat`]): OpenCV owns the memory of the matrices it allocates,
//! and an [`Image`] owns its buffer. The matrix type must be the one of the
//! requested format exactly; nothing is converted on the way.
//!
//! Formats map one-to-one, channel order included: `rgb8` is lent as a
//! 3-channel matrix in red, green, blue order. OpenCV functions that assume
//! BGR (colour conversions, drawing colours, file I/O) must be given an
//! explicit conversion by the adapter that calls them; nothing here reorders
//! channels.

use opencv::boxed_ref::BoxedRef;
use opencv::core::{
    CV_8UC1, CV_8UC3, CV_8UC4, CV_16UC1, CV_32FC1, CV_32SC1, Mat, Rect, Vec3b, Vec4b,
};
use opencv::prelude::*;
use ov_core::{Image, NodeError, PixelFormat};

// The buffers of images are little endian; a matrix header over them is
// only correct on a little-endian machine.
const _: () = assert!(
    cfg!(target_endian = "little"),
    "ov-opencv lends image buffers to OpenCV as they are and needs a little-endian target"
);

/// How an image was given to OpenCV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lending {
    /// The matrix is a view of the image's own buffer, contiguous rows.
    Contiguous,
    /// The matrix is a view of the image's own buffer whose rows are
    /// padded (a region of interest of the full stride): only from
    /// [`lend_pointwise`].
    Strided,
    /// The rows were copied into a private, tightly packed buffer: they are
    /// padded (and the operation reads neighbours, or the padding is not a
    /// whole number of pixels) or the buffer is not aligned.
    Copied,
}

/// The OpenCV matrix type that holds pixels of `format` (`CV_8UC1` …).
pub fn mat_type(format: PixelFormat) -> i32 {
    match format {
        PixelFormat::Gray8 => CV_8UC1,
        PixelFormat::Rgb8 => CV_8UC3,
        PixelFormat::Rgba8 => CV_8UC4,
        PixelFormat::Gray16 => CV_16UC1,
        PixelFormat::Gray32S => CV_32SC1,
        PixelFormat::Gray32F => CV_32FC1,
    }
}

/// An error raised inside OpenCV, as a processing failure with a stable code.
pub fn opencv_error(error: opencv::Error) -> NodeError {
    NodeError::processing(format!("OpenCV: {}", error.message)).with_code("opencv-error")
}

fn dimension(value: u32, what: &str) -> Result<i32, NodeError> {
    i32::try_from(value).map_err(|_| {
        NodeError::invalid_input(format!(
            "the image is too {what} for OpenCV ({value} pixels)"
        ))
        .with_code("image-too-large")
    })
}

/// Requires `image` to be in one of `formats`; `node` names the node in the
/// message. The error has the code `unsupported-pixel-format`.
pub fn require_format(image: &Image, formats: &[PixelFormat], node: &str) -> Result<(), NodeError> {
    if formats.contains(&image.format()) {
        return Ok(());
    }
    let names: Vec<String> = formats.iter().map(ToString::to_string).collect();
    Err(NodeError::invalid_input(format!(
        "{node} takes {} images, not {}; convert the image first",
        names.join(" or "),
        image.format()
    ))
    .with_code("unsupported-pixel-format"))
}

/// Lends `image` to OpenCV as a read-only matrix and calls `work` with it
/// and the way it was lent: a view when the rows are packed, a packed copy
/// otherwise. Safe for every operation. See the module documentation.
pub fn lend<R>(
    image: &Image,
    work: impl FnOnce(&BoxedRef<'_, Mat>, Lending) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    lend_with(image, false, work)
}

/// Like [`lend`], but rows padded by whole pixels are lent as a view too
/// (a region of interest whose parent includes the padding). Only for
/// operations that read every pixel by itself and never extend borders.
pub fn lend_pointwise<R>(
    image: &Image,
    work: impl FnOnce(&BoxedRef<'_, Mat>, Lending) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    lend_with(image, true, work)
}

fn lend_with<R>(
    image: &Image,
    strided: bool,
    work: impl FnOnce(&BoxedRef<'_, Mat>, Lending) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    match image.format() {
        PixelFormat::Gray8 => lend_as::<u8, R>(image, strided, work),
        PixelFormat::Rgb8 => lend_as::<Vec3b, R>(image, strided, work),
        PixelFormat::Rgba8 => lend_as::<Vec4b, R>(image, strided, work),
        PixelFormat::Gray16 => lend_as::<u16, R>(image, strided, work),
        PixelFormat::Gray32S => lend_as::<i32, R>(image, strided, work),
        PixelFormat::Gray32F => lend_as::<f32, R>(image, strided, work),
    }
}

fn lend_as<T: DataType, R>(
    image: &Image,
    strided: bool,
    work: impl FnOnce(&BoxedRef<'_, Mat>, Lending) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    let rows = dimension(image.height(), "tall")?;
    let cols = dimension(image.width(), "wide")?;
    let pixel = std::mem::size_of::<T>();
    debug_assert_eq!(pixel, image.format().bytes_per_pixel());
    let data = image.data();
    let aligned = (data.as_ptr() as usize).is_multiple_of(std::mem::align_of::<T>());
    let stride = image.stride();
    if aligned && stride == image.row_bytes() {
        let mat = Mat::new_rows_cols_with_bytes::<T>(rows, cols, data).map_err(opencv_error)?;
        return work(&mat, Lending::Contiguous);
    }
    if strided && aligned && stride.is_multiple_of(pixel) {
        // The whole buffer, padding included, then the image's columns.
        let full_cols = i32::try_from(stride / pixel)
            .map_err(|_| NodeError::invalid_input("the image rows are too long for OpenCV"))?;
        let full =
            Mat::new_rows_cols_with_bytes::<T>(rows, full_cols, data).map_err(opencv_error)?;
        let view = Mat::roi(&full, Rect::new(0, 0, cols, rows)).map_err(opencv_error)?;
        return work(&view, Lending::Strided);
    }
    // A private, packed copy in a matrix OpenCV allocates (aligned for its
    // element type), filled from the image's rows.
    let mut owned = Mat::new_rows_cols_with_default(rows, cols, mat_type(image.format()), 0.into())
        .map_err(opencv_error)?;
    let target = owned.data_bytes_mut().map_err(opencv_error)?;
    for (chunk, row) in target.chunks_exact_mut(image.row_bytes()).zip(image.rows()) {
        chunk.copy_from_slice(row);
    }
    let view = Mat::roi(&owned, Rect::new(0, 0, cols, rows)).map_err(opencv_error)?;
    work(&view, Lending::Copied)
}

/// A matrix as a new image of `format`, copied (row by row when the matrix
/// is not contiguous). The matrix must be two-dimensional, not empty, and of
/// exactly the type of `format` ([`mat_type`]): a mismatch is an internal
/// error, never a conversion. The image has default spatial metadata; the
/// caller sets the frame, origin and source the operation defines.
pub fn image_from_mat(mat: &impl MatTraitConst, format: PixelFormat) -> Result<Image, NodeError> {
    if mat.dims() != 2 || mat.empty() || mat.typ() != mat_type(format) {
        return Err(NodeError::internal(format!(
            "OpenCV returned a {}-dimensional {}×{} matrix of type {} where {} ({}) was expected",
            mat.dims(),
            mat.cols(),
            mat.rows(),
            mat.typ(),
            format,
            mat_type(format)
        )));
    }
    let (width, height) = (mat.cols() as u32, mat.rows() as u32);
    let bytes = if mat.is_continuous() {
        mat.data_bytes().map_err(opencv_error)?.to_vec()
    } else {
        let mut bytes =
            Vec::with_capacity(width as usize * height as usize * format.bytes_per_pixel());
        for y in 0..mat.rows() {
            let row = mat.row(y).map_err(opencv_error)?;
            bytes.extend_from_slice(row.data_bytes().map_err(opencv_error)?);
        }
        bytes
    };
    Image::from_vec(width, height, format, bytes).map_err(|e| NodeError::internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use opencv::core::{self, Scalar};

    use super::*;

    fn bytes_of(format: PixelFormat, width: u32, height: u32, stride: usize) -> Vec<u8> {
        let row = width as usize * format.bytes_per_pixel();
        (0..height as usize * stride)
            .map(|i| {
                if i % stride < row {
                    (i * 7 % 251) as u8
                } else {
                    0xEE
                }
            })
            .collect()
    }

    const ALL: [PixelFormat; 6] = [
        PixelFormat::Gray8,
        PixelFormat::Rgb8,
        PixelFormat::Rgba8,
        PixelFormat::Gray16,
        PixelFormat::Gray32S,
        PixelFormat::Gray32F,
    ];

    #[test]
    fn every_format_round_trips_exactly_whatever_its_stride() {
        for format in ALL {
            let pixel = format.bytes_per_pixel();
            for padding in [0, pixel, 1, 3] {
                let (w, h) = (5, 3);
                let stride = w as usize * pixel + padding;
                let image = Image::from_vec_with_stride(
                    w,
                    h,
                    format,
                    stride,
                    bytes_of(format, w, h, stride),
                )
                .unwrap();
                for pointwise in [false, true] {
                    let check = |mat: &BoxedRef<'_, Mat>, lending| {
                        assert_eq!((mat.cols(), mat.rows()), (5, 3));
                        assert_eq!(mat.typ(), mat_type(format));
                        Ok((image_from_mat(mat, format)?, lending))
                    };
                    let (back, lending) = if pointwise {
                        lend_pointwise(&image, check)
                    } else {
                        lend(&image, check)
                    }
                    .unwrap();
                    let expected = if padding == 0 {
                        Lending::Contiguous
                    } else if pointwise && padding % pixel == 0 {
                        Lending::Strided
                    } else {
                        Lending::Copied
                    };
                    assert_eq!(
                        lending, expected,
                        "{format} with {padding} bytes of padding, pointwise {pointwise}"
                    );
                    for y in 0..h as usize {
                        assert_eq!(
                            back.row(y),
                            image.row(y),
                            "{format}, padding {padding}, row {y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_lent_image_is_a_view_of_its_own_buffer() {
        let image =
            Image::from_vec_with_stride(3, 2, PixelFormat::Gray8, 4, vec![1, 2, 3, 0, 4, 5, 6, 0])
                .unwrap();
        lend_pointwise(&image, |mat, lending| {
            assert_eq!(lending, Lending::Strided);
            assert!(!mat.is_continuous());
            assert_eq!(mat.data(), image.data().as_ptr());
            assert_eq!(mat.step1(0).unwrap(), 4);
            Ok(())
        })
        .unwrap();
    }

    /// Why `lend` copies padded rows: OpenCV extends the border of a region
    /// of interest with its parent's pixels, here the padding.
    #[test]
    fn a_neighbourhood_operation_never_sees_row_padding() {
        // A uniform 4 × 3 image whose rows carry a 255 of padding.
        let image = Image::from_vec_with_stride(4, 3, PixelFormat::Gray8, 5, {
            [[10, 10, 10, 10, 255]; 3].concat()
        })
        .unwrap();
        let dilate = |mat: &BoxedRef<'_, Mat>, _| {
            let kernel = Mat::new_rows_cols_with_default(3, 3, CV_8UC1, Scalar::all(1.0))
                .map_err(opencv_error)?;
            let mut out = Mat::default();
            opencv::imgproc::dilate(
                mat,
                &mut out,
                &kernel,
                core::Point::new(-1, -1),
                1,
                core::BORDER_REFLECT_101,
                Scalar::default(),
            )
            .map_err(opencv_error)?;
            image_from_mat(&out, PixelFormat::Gray8)
        };
        let safe = lend(&image, dilate).unwrap();
        assert!(safe.rows().all(|row| row == [10, 10, 10, 10]));
        // The view leaks the padding into the last column.
        let leaked = lend_pointwise(&image, dilate).unwrap();
        assert_eq!(leaked.row(0)[3], 255);
    }

    #[test]
    fn opencv_never_writes_into_a_lent_image() {
        let image = Image::from_vec(4, 4, PixelFormat::Gray8, (0..16).collect()).unwrap();
        let before = image.data().to_vec();
        let out = lend(&image, |mat, _| {
            // An operation that would write in place if it were allowed to:
            // the output is a new matrix.
            let mut out = Mat::default();
            core::add(mat, &Scalar::all(100.0), &mut out, &core::no_array(), -1)
                .map_err(opencv_error)?;
            image_from_mat(&out, PixelFormat::Gray8)
        })
        .unwrap();
        assert_eq!(image.data(), before.as_slice());
        assert_eq!(out.row(0), [100, 101, 102, 103]);
    }

    #[test]
    fn a_matrix_of_another_type_is_refused_not_converted() {
        let mat = Mat::new_rows_cols_with_default(2, 2, CV_32FC1, Scalar::all(1.5)).unwrap();
        let error = image_from_mat(&mat, PixelFormat::Gray8).unwrap_err();
        assert_eq!(error.kind, ov_core::NodeErrorKind::Internal);
        let field = image_from_mat(&mat, PixelFormat::Gray32F).unwrap();
        assert_eq!(field.float_at(1, 1), Some(1.5));
    }

    #[test]
    fn a_non_contiguous_result_is_copied_row_by_row() {
        let mat = Mat::new_rows_cols_with_default(4, 6, CV_16UC1, Scalar::all(1000.0)).unwrap();
        let part = Mat::roi(&mat, Rect::new(1, 1, 3, 2)).unwrap();
        assert!(!part.is_continuous());
        let image = image_from_mat(&part, PixelFormat::Gray16).unwrap();
        assert_eq!((image.width(), image.height()), (3, 2));
        assert_eq!(image.u16_at(2, 1), Some(1000));
    }

    #[test]
    fn the_wrong_format_names_what_is_accepted() {
        let image = Image::from_vec(1, 1, PixelFormat::Rgb8, vec![1, 2, 3]).unwrap();
        let error =
            require_format(&image, &[PixelFormat::Gray8, PixelFormat::Gray16], "Test").unwrap_err();
        assert_eq!(error.code.as_deref(), Some("unsupported-pixel-format"));
        assert!(
            error.message.contains("gray8 or gray16"),
            "{}",
            error.message
        );
    }
}
