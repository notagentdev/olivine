use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::time::Duration;

use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use rten::Model;
use tempfile::NamedTempFile;
use ureq::Agent;

use crate::{ExtractError, unreadable};

const MODELS_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com/";
/// More than a model has, in bytes: a longer answer is not the model.
const MODEL_MAX: u64 = 50 * 1024 * 1024;

pub struct Ocr {
    engine: OcrEngine,
}

impl Ocr {
    pub const MODEL_FILES: [&'static str; 2] = ["text-detection.onnx", "text-recognition.onnx"];

    pub fn present(dir: &Path) -> bool {
        Self::MODEL_FILES.iter().all(|name| dir.join(name).is_file())
    }

    pub fn load(dir: &Path) -> Result<Self, ExtractError> {
        if !Self::present(dir) {
            return Err(ExtractError::NoModels);
        }
        let [detection, recognition] = Self::MODEL_FILES;
        let engine = OcrEngine::new(OcrEngineParams {
            detection_model: Some(Model::load_file(dir.join(detection)).map_err(unreadable)?),
            recognition_model: Some(Model::load_file(dir.join(recognition)).map_err(unreadable)?),
            ..Default::default()
        })
        .map_err(unreadable)?;
        Ok(Self { engine })
    }

    pub fn download(dir: &Path, progress: &dyn Fn(u64, u64)) -> Result<(), ExtractError> {
        fs::create_dir_all(dir)?;
        let agent: Agent = Agent::config_builder().timeout_global(Some(Duration::from_secs(120))).build().into();
        let mut responses = Vec::new();
        let mut total = 0;
        for name in Self::MODEL_FILES {
            let response =
                agent.get(format!("{MODELS_URL}{name}")).call().map_err(|error| download_error(name, error))?;
            if response.status() != 200 {
                return Err(download_error(name, response.status()));
            }
            let body = response.into_body();
            let length = body
                .content_length()
                .filter(|len| (1..=MODEL_MAX).contains(len))
                .ok_or_else(|| download_error(name, "missing or invalid Content-Length"))?;
            total += length;
            responses.push((name, body));
        }

        let mut downloaded = 0;
        progress(downloaded, total);
        for (name, body) in responses {
            let mut reader = BufReader::new(body.into_reader());
            let mut file = NamedTempFile::new_in(dir)?;
            loop {
                let bytes = reader.fill_buf().map_err(|error| download_error(name, error))?;
                if bytes.is_empty() {
                    break;
                }
                file.write_all(bytes)?;
                let len = bytes.len();
                reader.consume(len);
                downloaded += len as u64;
                progress(downloaded, total);
            }
            file.as_file().sync_all()?;
            file.persist(dir.join(name)).map_err(|error| error.error)?;
        }
        Ok(())
    }

    pub(crate) fn extract(&self, bytes: &[u8]) -> Result<String, ExtractError> {
        let image = image::load_from_memory(bytes).map_err(unreadable)?.into_rgb8();
        let source = ImageSource::from_bytes(image.as_raw(), image.dimensions()).map_err(unreadable)?;
        let input = self.engine.prepare_input(source).map_err(unreadable)?;
        self.engine.get_text(&input).map_err(unreadable)
    }
}

fn download_error(name: &str, error: impl std::fmt::Display) -> ExtractError {
    ExtractError::Download(format!("{name}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_model_pair_is_not_missing() {
        let dir = tempfile::tempdir().unwrap();
        for name in Ocr::MODEL_FILES {
            fs::write(dir.path().join(name), b"not ONNX").unwrap();
        }
        assert!(matches!(Ocr::load(dir.path()), Err(ExtractError::Unreadable(_))));
    }

    #[test]
    fn local_models_return_empty_text_for_a_blank_image() {
        // Minimal ONNX graph: Relu(x) -> y, both float tensors [1, 1, 32, 32].
        // A black input produces an empty detection mask, so recognition is never needed.
        const MODEL: &[u8] = b"\x08\x08\x42\x02\x10\x0d\x3a\x4b\
            \x0a\x0c\x0a\x01x\x12\x01y\x22\x04Relu\x12\x01g\
            \x5a\x1b\x0a\x01x\x12\x16\x0a\x14\x08\x01\x12\x10\x0a\x02\x08\x01\x0a\x02\x08\x01\x0a\x02\x08\x20\x0a\x02\x08\x20\
            \x62\x1b\x0a\x01y\x12\x16\x0a\x14\x08\x01\x12\x10\x0a\x02\x08\x01\x0a\x02\x08\x01\x0a\x02\x08\x20\x0a\x02\x08\x20";
        let dir = tempfile::tempdir().unwrap();
        for name in Ocr::MODEL_FILES {
            fs::write(dir.path().join(name), MODEL).unwrap();
        }
        let ocr = Ocr::load(dir.path()).unwrap();
        let path = dir.path().join("blank.png");
        image::RgbImage::new(32, 32).save(&path).unwrap();
        assert_eq!(crate::extract(&path, crate::Kind::Image, Some(&ocr)).unwrap(), "");
    }

    #[test]
    fn download_error_identifies_the_failed_model() {
        let error = download_error("recognition.onnx", "missing length");
        assert!(matches!(error, ExtractError::Download(reason) if reason == "recognition.onnx: missing length"));
    }

    #[test]
    fn truncated_png_is_unreadable_before_recognition() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("图 1.png");
        fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        let ocr = Ocr { engine: OcrEngine::new(OcrEngineParams::default()).unwrap() };
        assert!(matches!(crate::extract(&path, crate::Kind::Image, Some(&ocr)), Err(ExtractError::Unreadable(_))));
    }
}
