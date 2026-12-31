use std::{fmt::Write, path::PathBuf};

use lopdf::{Document, Object, ObjectId, Stream, dictionary};
use nori_core::{
    crop::CropFrame,
    output::StagedOutputs,
    signature::{InkStyle, Signature},
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};
use nori_platform_macos::pdf::PdfFile;

use super::{check_written, counted, load, open_one, plan_copies, save_document, unusable};

#[derive(Debug, Clone, PartialEq)]
pub struct SignedPlace {
    pub page: usize,
    pub share: CropFrame,
    pub ink: Signature,
}

pub struct SignPdf {
    pub places: Vec<SignedPlace>,
}

impl Tool for SignPdf {
    fn id(&self) -> &str {
        "sign-pdf"
    }

    fn name(&self) -> &str {
        "Sign"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let (input, file) = open_one(inputs)?;
        let count = file.page_count();
        if self.places.iter().any(|place| place.page >= count) {
            return Err(ToolError::Failed("No such page".into()));
        }
        Ok(Plan {
            summary: match &self.places[..] {
                [] => return Err(ToolError::Failed("No pages signed".into())),
                [place] => format!("Page {}", place.page + 1),
                places => counted(places.len(), "place"),
            },
            ..plan_copies([input], "signed")
        })
    }

    fn run(
        &self,
        plan: &Plan,
        progress: &dyn Fn(f32),
        cancel: &CancelToken,
    ) -> Result<Outcome, ToolError> {
        cancel.check()?;
        let file = plan.files.first().ok_or(ToolError::NoInputs)?;
        let (input, pdf) = open_one(std::slice::from_ref(&file.input))?;
        let mut document = load(input)?;
        let pages: Vec<_> = document.page_iter().collect();
        for place in &self.places {
            cancel.check()?;
            let page = *pages
                .get(place.page)
                .ok_or_else(|| ToolError::Failed("No such page".into()))?;
            let ink = place
                .written(&pdf)
                .map_err(|error| ToolError::io(input, error))?;
            draw_over(&mut document, page, ink).map_err(|error| unusable(input, error))?;
        }
        let mut outputs = StagedOutputs::default();
        let temporary = outputs.stage(&file.output)?;
        save_document(&mut document, &temporary)?;
        check_written(&temporary, pdf.page_count())?;
        progress(1.0);
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

impl SignedPlace {
    fn written(&self, file: &PdfFile) -> std::io::Result<String> {
        let share = self.share;
        let (width, height) = file.page_points(self.page)?;
        let [a, b, c, d, right, up] = file.shown_to_page(self.page)?;
        let scale = f64::from(share.width) * width / f64::from(self.ink.width);
        let place = |(x, y): (f32, f32)| {
            let x = f64::from(share.x) * width + f64::from(x) * scale;
            let y = height - f64::from(share.y) * height - f64::from(y) * scale;
            (a * x + c * y + right, b * x + d * y + up)
        };
        let (setup, finish) = match self.ink.style {
            InkStyle::Pen(pen) => {
                let pen = f64::from(pen) * scale;
                (format!("0 0 0 RG 1 J 1 j [] 0 d {pen:.3} w"), "S")
            }
            InkStyle::Filled => ("0 0 0 rg".into(), "f"),
        };
        let mut ink = format!("q {setup}\n");
        for stroke in &self.ink.strokes {
            let start = place(stroke.start);
            let _ = writeln!(ink, "{:.3} {:.3} m", start.0, start.1);
            for curve in &stroke.curves {
                let (first, second) = (place(curve.first), place(curve.second));
                let end = place(curve.end);
                let _ = writeln!(
                    ink,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                    first.0, first.1, second.0, second.1, end.0, end.1
                );
            }
        }
        let _ = writeln!(ink, "{finish}\nQ");
        Ok(ink)
    }
}

fn draw_over(document: &mut Document, page: ObjectId, ink: String) -> lopdf::Result<()> {
    let existing = match document.get_dictionary(page)?.get(b"Contents") {
        Ok(contents) => {
            let (id, contents) = document.dereference(contents)?;
            match (contents, id) {
                (Object::Array(parts), _) => parts.clone(),
                (Object::Stream(_), Some(id)) => vec![Object::Reference(id)],
                _ => Vec::new(),
            }
        }
        Err(_) => Vec::new(),
    };
    let mut add = |content: String| {
        let mut stream = Stream::new(dictionary! {}, content.into_bytes());
        let _ = stream.compress();
        Object::Reference(document.add_object(stream))
    };
    let mut contents = vec![add("q\n".into())];
    contents.extend(existing);
    contents.push(add(format!("\nQ\n{ink}")));
    document
        .get_object_mut(page)?
        .as_dict_mut()?
        .set("Contents", contents);
    Ok(())
}

#[cfg(test)]
#[path = "sign_test.rs"]
mod tests;
