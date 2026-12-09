// SPDX-License-Identifier: GPL-3.0-or-later

//! First page of a PDF as an image, rendered by the PDF engine built into Windows
//! (`Windows.Data.Pdf`, Windows 10 and later). Linux uses the system thumbnailers instead.

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use image::DynamicImage;
use windows::{
    core::{Interface, HSTRING},
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Foundation::{AsyncStatus, IAsyncInfo},
    Storage::{
        StorageFile,
        Streams::{DataReader, InMemoryRandomAccessStream},
    },
};

/// The size of a page of `width` × `height` that fits in `max_dimension`, at least 1 × 1.
fn fit_page(width: f32, height: f32, max_dimension: u32) -> (u32, u32) {
    let longest = width.max(height);

    if !longest.is_finite() || longest <= 0.0 {
        return (max_dimension, max_dimension);
    }

    let scale = max_dimension as f32 / longest;
    let fit = |side: f32| ((side * scale).round() as u32).clamp(1, max_dimension);

    (fit(width), fit(height))
}

// A slow network drive or a PDF that never finishes must not block a thumbnail job for good.
const RENDER_TIMEOUT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(5);

fn error(step: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |error| format!("PDF {step}: {error}")
}

/// Waits until `operation` has finished; cancels it once `deadline` has passed.
fn wait_until(
    operation: &impl Interface,
    deadline: Instant,
    step: &'static str,
) -> Result<(), String> {
    let info: IAsyncInfo = operation.cast().map_err(error(step))?;

    while info.Status().map_err(error(step))? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = info.Cancel();
            return Err(format!("PDF {step}: timed out"));
        }
        thread::sleep(POLL_INTERVAL);
    }

    Ok(())
}

/// Renders page 1 of the PDF at `path` so that its longer side is `max_dimension` pixels.
/// Password-protected and broken files, and files that take longer than `RENDER_TIMEOUT`,
/// return an error.
pub fn render_first_page(path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let deadline = Instant::now() + RENDER_TIMEOUT;
    // StorageFile rejects forward slashes, which the frontend uses on Windows too.
    let windows_path = path.to_string_lossy().replace('/', "\\");
    let opening =
        StorageFile::GetFileFromPathAsync(&HSTRING::from(windows_path)).map_err(error("open"))?;
    wait_until(&opening, deadline, "open")?;
    let file = opening.GetResults().map_err(error("open"))?;
    let loading = PdfDocument::LoadFromFileAsync(&file).map_err(error("load"))?;
    wait_until(&loading, deadline, "load")?;
    let document = loading.GetResults().map_err(error("load"))?;
    let page = document.GetPage(0).map_err(error("page"))?;
    let page_size = page.Size().map_err(error("page size"))?;
    let (width, height) = fit_page(page_size.Width, page_size.Height, max_dimension);

    // The background stays the default white, like paper.
    let options = PdfPageRenderOptions::new().map_err(error("options"))?;
    options
        .SetDestinationWidth(width)
        .map_err(error("options"))?;
    options
        .SetDestinationHeight(height)
        .map_err(error("options"))?;

    let stream = InMemoryRandomAccessStream::new().map_err(error("stream"))?;
    let rendering = page
        .RenderWithOptionsToStreamAsync(&stream, &options)
        .map_err(error("render"))?;
    wait_until(&rendering, deadline, "render")?;
    rendering.GetResults().map_err(error("render"))?;

    let byte_count = u32::try_from(stream.Size().map_err(error("stream"))?)
        .map_err(|_| "PDF render: image too large".to_string())?;
    let reader =
        DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(error("stream"))?)
            .map_err(error("stream"))?;
    reader
        .LoadAsync(byte_count)
        .and_then(|operation| operation.get())
        .map_err(error("read"))?;
    let mut bytes = vec![0; byte_count as usize];
    reader.ReadBytes(&mut bytes).map_err(error("read"))?;

    // Windows writes PNG by default; the format is detected so another encoder works too.
    image::load_from_memory(&bytes).map_err(|error| format!("PDF decode: {error}"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{fit_page, render_first_page};

    /// A 200 × 100 pt page whose left half is filled black.
    fn half_black_pdf() -> Vec<u8> {
        let content = "0 0 100 100 re f";
        let objects = [
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_string(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>".to_string(),
            format!(
                "<</Length {}>>\nstream\n{content}\nendstream",
                content.len()
            ),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();

        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).bytes());
        }

        let xref_offset = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());

        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }

        pdf.extend(
            format!(
                "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref_offset}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    #[test]
    fn renders_the_first_page_to_fit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page.pdf");
        std::fs::write(&path, half_black_pdf()).unwrap();

        // The frontend sends paths with forward slashes.
        let frontend_path = path.to_string_lossy().replace('\\', "/");
        let page = render_first_page(Path::new(&frontend_path), 100)
            .unwrap()
            .to_rgb8();

        assert_eq!(page.dimensions(), (100, 50));
        assert!(page.get_pixel(20, 25).0.iter().all(|&channel| channel < 40));
        assert!(page
            .get_pixel(80, 25)
            .0
            .iter()
            .all(|&channel| channel > 215));
    }

    #[test]
    fn fails_for_a_file_that_is_not_a_pdf() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("broken.pdf");
        std::fs::write(&path, b"not a pdf").unwrap();

        assert!(render_first_page(&path, 100).is_err());
    }

    #[test]
    fn fits_portrait_and_landscape_pages() {
        assert_eq!(fit_page(612.0, 792.0, 384), (297, 384));
        assert_eq!(fit_page(792.0, 612.0, 384), (384, 297));
    }

    #[test]
    fn keeps_at_least_one_pixel() {
        assert_eq!(fit_page(10_000.0, 1.0, 384), (384, 1));
    }

    #[test]
    fn falls_back_to_a_square_for_empty_sizes() {
        assert_eq!(fit_page(0.0, 0.0, 384), (384, 384));
    }
}
