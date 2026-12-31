use std::{
    io,
    path::{Path, PathBuf},
};

use lopdf::Object;
use nori_core::{
    output::StagedOutputs,
    privacy::PrivateArea,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::{pdf::PdfFile, pdf_writer::PdfWriter, privacy::CleanImage};

use super::{
    check_written, jpeg::without_details, load, open_unlocked, plan_copies, save_document, unusable,
};

const EVERYTHING: [i64; 4] = [-14_400, -14_400, 14_400, 14_400];

#[derive(Debug, Default)]
pub struct ProtectPdf {
    pub chosen: Option<Vec<Vec<PrivateArea>>>,
}

impl Tool for ProtectPdf {
    fn id(&self) -> &str {
        "protect-pdf"
    }

    fn name(&self) -> &str {
        "Privacy"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if inputs.is_empty() {
            return Err(ToolError::NoInputs);
        }
        for input in inputs {
            let count = open_unlocked(input)?.page_count();
            if let Some(chosen) = &self.chosen
                && (inputs.len() > 1 || chosen.len() != count)
            {
                return Err(ToolError::Failed("One PDF only".into()));
            }
        }
        Ok(plan_copies(inputs, "private"))
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        let mut outputs = StagedOutputs::default();
        let mut covered = 0;
        for (index, file) in plan.files.iter().enumerate() {
            let failed = |error| ToolError::io(&file.input, error);
            let pdf = open_unlocked(&file.input)?;
            let count = pdf.page_count();
            if self.chosen.as_ref().is_some_and(|all| all.len() != count) {
                return Err(ToolError::Failed("The PDF changed".into()));
            }
            let uncropped = uncropped(&file.input)?;
            let temporary = outputs.stage(&file.output)?;
            let writer = PdfWriter::create(&temporary).map_err(failed)?;
            let mut hides = false;
            for page in 0..count {
                cancel.check()?;
                let hides_content = pdf.is_trimmed(page).map_err(failed)?
                    || letters(&uncropped, page).map_err(failed)?
                        > letters(&pdf, page).map_err(failed)?;
                let known = self.chosen.as_ref().map(|all| all[page].clone());
                let image = match &known {
                    Some(areas) if areas.is_empty() && !hides_content => None,
                    _ => Some(CleanImage::page(&pdf, page).map_err(failed)?),
                };
                let areas = match (known, &image) {
                    (Some(areas), _) => areas,
                    (None, Some(image)) => image.private_areas().map_err(failed)?,
                    (None, None) => Vec::new(),
                };
                match image.filter(|_| hides_content || !areas.is_empty()) {
                    Some(image) => {
                        let points = pdf.page_points(page).map_err(failed)?;
                        writer.covered_page(&image, &areas, points)
                    }
                    None => writer.page(&pdf, page),
                }
                .map_err(failed)?;
                hides |= !areas.is_empty();
                let part = (page + 1) as f32 / count as f32;
                progress((index as f32 + part) / plan.files.len() as f32);
            }
            writer.finish();
            remove_details(&temporary)?;
            check_written(&temporary, count)?;
            covered += usize::from(hides);
        }
        cancel.check()?;
        let note = match (covered, plan.files.len()) {
            (0, _) => "Only metadata removed".into(),
            (1, 1) => "Hidden, double-check it".into(),
            (covered, all) => format!("Hidden in {covered} of {all}, double-check"),
        };
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: Some(note),
        })
    }
}

fn uncropped(input: &Path) -> Result<PdfFile, ToolError> {
    let mut document = load(input)?;
    let pages: Vec<_> = document.page_iter().collect();
    for page in pages {
        let page = document
            .get_object_mut(page)
            .and_then(Object::as_dict_mut)
            .map_err(|error| unusable(input, error))?;
        for key in ["MediaBox", "CropBox"] {
            page.set(key, EVERYTHING.map(Object::Integer).to_vec());
        }
    }
    let mut bytes = Vec::new();
    document
        .save_to(&mut bytes)
        .and_then(|()| PdfFile::from_data(&bytes))
        .map_err(|error| ToolError::io(input, error))
}

fn letters(file: &PdfFile, page: usize) -> io::Result<usize> {
    let text = file.text(page)?;
    let letters = text.chars().filter(|letter| !letter.is_whitespace());
    Ok(letters.count())
}

fn remove_details(path: &Path) -> Result<(), ToolError> {
    let mut document = load(path)?;
    document.trailer.remove(b"Info");
    for object in document.objects.values_mut() {
        match object {
            Object::Dictionary(dict) => {
                dict.remove(b"Metadata");
            }
            Object::Stream(stream) => {
                stream.dict.remove(b"Metadata");
                if stream
                    .filters()
                    .is_ok_and(|filters| filters == [b"DCTDecode"])
                    && let Some(clean) = without_details(&stream.content)
                {
                    stream.set_content(clean);
                }
            }
            _ => {}
        }
    }
    document.prune_objects();
    save_document(&mut document, path)
}

#[cfg(test)]
#[path = "privacy_test.rs"]
mod tests;
