use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use nori_core::{
    context::FileKind,
    crop::PixelSize,
    privacy::PrivateArea,
    tool::{Tool, ToolError},
};
use nori_platform_macos::{image::image_info, kind::file_kind, pdf::PdfFile, privacy::CleanImage};

use crate::{
    images::{format_of, privacy::ProtectImage},
    pdf::{open_unlocked, privacy::ProtectPdf},
};

#[derive(Clone)]
pub struct PrivacySource {
    pub path: PathBuf,
    pub pages: Vec<PixelSize>,
    image: Option<Arc<CleanImage>>,
}

pub fn load_privacy_source(inputs: &[PathBuf]) -> Result<PrivacySource, ToolError> {
    let path = match inputs {
        [] => return Err(ToolError::NoInputs),
        [path] => path,
        _ => return Err(ToolError::Failed("One file only".into())),
    };
    if file_kind(path) == FileKind::Pdf {
        load_pdf(path)
    } else {
        load_image(path)
    }
}

fn load_pdf(path: &Path) -> Result<PrivacySource, ToolError> {
    let file = open_unlocked(path)?;
    let pages = (0..file.page_count())
        .map(|index| file.page_pixels(index))
        .collect::<Result<_, _>>()
        .map_err(|error| ToolError::io(path, error))?;
    Ok(PrivacySource {
        path: path.to_owned(),
        pages,
        image: None,
    })
}

fn load_image(path: &Path) -> Result<PrivacySource, ToolError> {
    let info = image_info(path).ok_or_else(|| ToolError::Unsupported(path.to_owned()))?;
    format_of(&info)?;
    let image = CleanImage::open(path).map_err(|error| ToolError::io(path, error))?;
    Ok(PrivacySource {
        path: path.to_owned(),
        pages: vec![image.size()],
        image: Some(Arc::new(image)),
    })
}

impl PrivacySource {
    pub fn page(&self, index: usize) -> io::Result<Arc<CleanImage>> {
        match &self.image {
            Some(image) => Ok(image.clone()),
            None => {
                let file = PdfFile::open(&self.path)?;
                CleanImage::page(&file, index).map(Arc::new)
            }
        }
    }

    pub fn tool(&self, chosen: Vec<Vec<PrivateArea>>) -> Arc<dyn Tool> {
        if self.image.is_some() {
            Arc::new(ProtectImage {
                chosen: Some(chosen.concat()),
            })
        } else {
            Arc::new(ProtectPdf {
                chosen: Some(chosen),
            })
        }
    }
}

#[cfg(test)]
#[path = "privacy_test.rs"]
mod tests;
