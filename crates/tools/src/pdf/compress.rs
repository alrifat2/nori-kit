use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream};
use nori_core::{
    crop::PixelSize,
    output::{OutputNames, StagedOutputs},
    size::size_label,
    tool::{CancelToken, Outcome, Plan, PlannedFile, Tool, ToolError},
};
use nori_platform_macos::{
    image::{ShrunkImage, StoredImage, shrink_stored_image},
    pdf::PdfFile,
};

use super::{check_written, counted, jpeg::without_details, load, open_unlocked};
use crate::images::with_suffix;

const QUALITY: f64 = 0.6;
const DPI: f64 = 150.0;
const WORTHWHILE: f64 = 0.95;
const LARGEST_IMAGE: usize = 1 << 30;

pub struct CompressPdf;

impl Tool for CompressPdf {
    fn id(&self) -> &str {
        "compress-pdf"
    }

    fn name(&self) -> &str {
        "Compress"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        for input in inputs {
            open_unlocked(input)?;
        }
        let mut names = OutputNames::default();
        let mut files = Vec::new();
        let (mut before, mut after) = (0, 0);
        for input in inputs {
            let bytes = fs::metadata(input)
                .map_err(|error| ToolError::io(input, error))?
                .len();
            let estimate = compressed(input, &CancelToken::default())?.len() as u64;
            if estimate as f64 > bytes as f64 * WORTHWHILE {
                continue;
            }
            before += bytes;
            after += estimate;
            files.push(PlannedFile {
                input: input.clone(),
                output: names.beside(&with_suffix(input, "compressed"), "pdf"),
                estimated_bytes: Some(estimate),
            });
        }
        if files.is_empty() {
            return Err(ToolError::Failed("Already small".into()));
        }
        Ok(Plan {
            summary: format!(
                "{}, {} → {}",
                counted(files.len(), "PDF"),
                size_label(before),
                size_label(after)
            ),
            files,
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        for (index, file) in plan.files.iter().enumerate() {
            cancel.check()?;
            let pages = open_unlocked(&file.input)?.page_count();
            let temporary = outputs.stage(&file.output)?;
            fs::write(&temporary, compressed(&file.input, cancel)?)
                .map_err(|error| ToolError::io(&file.output, error))?;
            check_written(&temporary, pages)?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

fn compressed(input: &Path, cancel: &CancelToken) -> Result<Vec<u8>, ToolError> {
    let mut document = load(input)?;
    let longest_side = longest_side(&open_unlocked(input)?);
    let shrunk = shrink_images(&document, longest_side, cancel);
    cancel.check()?;
    for (id, image) in shrunk {
        if let Ok(Object::Stream(stream)) = document.get_object_mut(id) {
            stream.dict.remove(b"DecodeParms");
            stream.dict.set("Filter", "DCTDecode");
            stream.dict.set("BitsPerComponent", 8);
            stream.dict.set("Width", i64::from(image.size.width));
            stream.dict.set("Height", i64::from(image.size.height));
            stream.set_content(image.jpeg);
        }
    }
    document.prune_objects();
    document.compress();
    let options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .build();
    let mut bytes = Vec::new();
    document
        .save_with_options(&mut bytes, options)
        .map_err(|error| ToolError::io(input, error))?;
    Ok(bytes)
}

fn longest_side(file: &PdfFile) -> u32 {
    let points = (0..file.page_count())
        .filter_map(|index| file.page_points(index).ok())
        .map(|(width, height)| width.max(height))
        .fold(1.0, f64::max);
    (points / 72.0 * DPI).ceil() as u32
}

fn shrink_images(
    document: &Document,
    longest_side: u32,
    cancel: &CancelToken,
) -> Vec<(ObjectId, ShrunkImage)> {
    let masks: HashSet<_> = document
        .objects
        .values()
        .filter_map(|object| object.as_stream().ok()?.dict.get(b"SMask").ok())
        .filter_map(|mask| mask.as_reference().ok())
        .collect();
    let images: Vec<_> = document
        .objects
        .iter()
        .filter(|(id, _)| !masks.contains(id))
        .filter_map(|(id, object)| Some((*id, object.as_stream().ok()?)))
        .collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut shrunk = Vec::new();
        while let Some((id, stream)) = images.get(next.fetch_add(1, Ordering::Relaxed)) {
            if cancel.is_cancelled() {
                break;
            }
            shrunk.extend(shrink(document, stream, longest_side).map(|image| (*id, image)));
        }
        shrunk
    };
    let workers = thread::available_parallelism().map_or(1, |count| count.get().min(8));
    thread::scope(|scope| {
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap_or_default())
            .collect()
    })
}

fn shrink(document: &Document, stream: &Stream, longest_side: u32) -> Option<ShrunkImage> {
    let dict = &stream.dict;
    let is = |key: &[u8], expected: &[u8]| {
        let name = dict.get_deref(key, document).and_then(Object::as_name);
        name.is_ok_and(|name| name == expected)
    };
    let special = [&b"ImageMask"[..], b"Mask", b"Decode"];
    if !is(b"Subtype", b"Image")
        || special.iter().any(|key| dict.has(key))
        || has_matte(document, dict)
    {
        return None;
    }
    let number = |key: &[u8]| {
        let value = dict
            .get_deref(key, document)
            .and_then(Object::as_i64)
            .ok()?;
        u32::try_from(value).ok().filter(|value| *value > 0)
    };
    let size = PixelSize {
        width: number(b"Width")?,
        height: number(b"Height")?,
    };
    let channels = channels(document, dict)?;
    let filters = stream.filters().ok()?;
    let samples;
    let stored = match filters[..] {
        [b"DCTDecode"] => StoredImage::Jpeg(&stream.content),
        [b"FlateDecode" | b"LZWDecode"] if number(b"BitsPerComponent") == Some(8) => {
            samples = stream.decompressed_content_with_limit(LARGEST_IMAGE).ok()?;
            StoredImage::Samples {
                bytes: &samples,
                size,
                channels,
            }
        }
        _ => return None,
    };
    let mut image = shrink_stored_image(&stored, longest_side, QUALITY).ok()?;
    image.jpeg = without_details(&image.jpeg)?;
    let is_smaller = (image.jpeg.len() as f64) < stream.content.len() as f64 * WORTHWHILE;
    (image.channels == channels && is_smaller).then_some(image)
}

fn has_matte(document: &Document, dict: &Dictionary) -> bool {
    let mask = dict
        .get_deref(b"SMask", document)
        .and_then(Object::as_stream);
    mask.is_ok_and(|mask| mask.dict.has(b"Matte"))
}

fn channels(document: &Document, dict: &Dictionary) -> Option<usize> {
    let space = dict.get_deref(b"ColorSpace", document).ok()?;
    let (name, profile) = match space {
        Object::Array(parts) => (parts.first()?.as_name().ok()?, parts.get(1)),
        space => (space.as_name().ok()?, None),
    };
    match name {
        b"DeviceGray" | b"CalGray" => Some(1),
        b"DeviceRGB" | b"CalRGB" => Some(3),
        b"ICCBased" => {
            let (_, profile) = document.dereference(profile?).ok()?;
            let count = profile.as_stream().ok()?.dict.get(b"N").ok()?;
            usize::try_from(count.as_i64().ok()?).ok()
        }
        _ => None,
    }
    .filter(|channels| [1, 3].contains(channels))
}

#[cfg(test)]
#[path = "compress_test.rs"]
mod tests;
