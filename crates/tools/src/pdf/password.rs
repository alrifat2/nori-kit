use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use lopdf::{
    Document, EncryptionState, EncryptionVersion, Permissions,
    encryption::crypt_filters::{Aes256CryptFilter, CryptFilter},
};
use nori_core::{
    output::StagedOutputs,
    tool::{CancelToken, Outcome, Plan, Tool, ToolError},
};

use super::{load, only_whole, open, plan_copies, save_document, unusable};

const FILTER: &[u8] = b"StdCF";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordTask {
    Add,
    Remove,
}

#[derive(Clone)]
pub struct PasswordSource {
    pub paths: Vec<PathBuf>,
    pub task: PasswordTask,
}

pub fn load_password_source(inputs: &[PathBuf]) -> Result<PasswordSource, ToolError> {
    Ok(PasswordSource {
        paths: inputs.to_vec(),
        task: password_task(inputs)?,
    })
}

pub fn password_task(inputs: &[PathBuf]) -> Result<PasswordTask, ToolError> {
    if inputs.is_empty() {
        return Err(ToolError::NoInputs);
    }
    let mut locked = 0;
    for input in inputs {
        locked += usize::from(open(input)?.has_password());
    }
    match locked {
        0 => Ok(PasswordTask::Add),
        all if all == inputs.len() => Ok(PasswordTask::Remove),
        _ => Err(ToolError::Failed("Some are locked, some aren't".into())),
    }
}

pub struct ChangePassword {
    pub task: PasswordTask,
    pub password: String,
}

impl Tool for ChangePassword {
    fn id(&self) -> &str {
        "change-password"
    }

    fn name(&self) -> &str {
        "Password"
    }

    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        if password_task(inputs)? != self.task {
            return Err(ToolError::Failed("The PDF changed".into()));
        }
        if self.password.is_empty() {
            return Err(ToolError::Failed("Type a password".into()));
        }
        if self.task == PasswordTask::Add && !self.password.is_ascii() {
            return Err(ToolError::Failed("Use plain A–Z, 0–9 or symbols".into()));
        }
        if self.task == PasswordTask::Remove {
            for input in inputs {
                self.check_password(input)?;
            }
        }
        let suffix = match self.task {
            PasswordTask::Add => "locked",
            PasswordTask::Remove => "unlocked",
        };
        Ok(plan_copies(inputs, suffix))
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
            let input = &file.input;
            let failed = |error| unusable(input, error);
            let mut document = match self.task {
                PasswordTask::Add => self.locked(input)?,
                PasswordTask::Remove => {
                    self.check_password(input)?;
                    only_whole(
                        Document::load_with_password(input, &self.password).map_err(failed)?,
                    )?
                }
            };
            let temporary = outputs.stage(&file.output)?;
            save_document(&mut document, &temporary)?;
            self.check_saved(&temporary, input)?;
            progress((index + 1) as f32 / plan.files.len() as f32);
        }
        cancel.check()?;
        Ok(Outcome {
            outputs: outputs.publish()?,
            note: None,
        })
    }
}

impl ChangePassword {
    fn check_password(&self, input: &Path) -> Result<(), ToolError> {
        let file = open(input)?;
        let was_locked = file.is_locked();
        let is_right = file.accepts_password(&self.password)
            || was_locked
                && Document::load(input)
                    .map_err(|error| unusable(input, error))?
                    .authenticate_password(&self.password)
                    .is_ok();
        if is_right {
            Ok(())
        } else {
            Err(ToolError::Failed("Wrong password".into()))
        }
    }

    fn locked(&self, input: &Path) -> Result<Document, ToolError> {
        let mut document = load(input)?;
        let mut key = [0; 32];
        File::open("/dev/urandom")
            .and_then(|mut source| source.read_exact(&mut key))
            .map_err(|error| ToolError::io(input, error))?;
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(FILTER.to_vec(), filter)]),
            file_encryption_key: &key,
            stream_filter: FILTER.to_vec(),
            string_filter: FILTER.to_vec(),
            owner_password: &self.password,
            user_password: &self.password,
            permissions: Permissions::all(),
        })
        .map_err(|error| unusable(input, error))?;
        document
            .encrypt(&state)
            .map_err(|error| unusable(input, error))?;
        Ok(document)
    }

    fn check_saved(&self, output: &Path, input: &Path) -> Result<(), ToolError> {
        let saved = open(output)?;
        let is_right = match self.task {
            PasswordTask::Add => {
                saved.is_locked()
                    && !saved.accepts_password("")
                    && saved.accepts_password(&self.password)
            }
            PasswordTask::Remove => !saved.has_password(),
        };
        if !is_right || saved.page_count() != open(input)?.page_count() {
            return Err(ToolError::Failed("The password didn't take".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "password_test.rs"]
mod tests;
