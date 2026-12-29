use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
};

use super::*;
use crate::{
    output::{OutputNames, StagedOutputs},
    test_dir::TestDir,
    tool::PlannedFile,
    undo::UndoToken,
};

struct Copy;

impl Tool for Copy {
    fn id(&self) -> &str {
        "copy"
    }
    fn name(&self) -> &str {
        "Copy"
    }
    fn plan(&self, inputs: &[PathBuf]) -> Result<Plan, ToolError> {
        let mut names = OutputNames::default();
        Ok(Plan {
            summary: "Copy".into(),
            files: inputs
                .iter()
                .map(|input| PlannedFile {
                    input: input.clone(),
                    output: names.beside(input, "copy"),
                    estimated_bytes: None,
                })
                .collect(),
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
            let contents = fs::read_to_string(&file.input)
                .map_err(|error| ToolError::io(&file.input, error))?;
            let temporary = outputs.stage(&file.output)?;
            fs::write(&temporary, &contents).map_err(|error| ToolError::io(&temporary, error))?;
            progress((index + 1) as f32 / plan.files.len() as f32);
            assert_ne!(contents, "panic");
            if contents == "wait" {
                loop {
                    cancel.check()?;
                    thread::yield_now();
                }
            }
        }
        Ok(Outcome::created(outputs.publish()?))
    }
}

fn start(inputs: &[PathBuf]) -> (Job, Receiver<JobEvent>) {
    let (sender, events) = mpsc::channel();
    let plan = Copy.plan(inputs).unwrap();
    let job = Job::start(Arc::new(Copy), plan, move |event| {
        sender.send(event).unwrap();
    })
    .unwrap();
    (job, events)
}

#[test]
fn reports_progress_then_the_outcome() {
    let dir = TestDir::new();
    let (job, events) = start(&[dir.file("a.txt", "a"), dir.file("b.txt", "b")]);
    job.wait();
    let events: Vec<_> = events.iter().collect();
    let [
        JobEvent::Progress(first),
        JobEvent::Progress(second),
        JobEvent::Finished(Ok(outcome)),
    ] = events.as_slice()
    else {
        panic!("unexpected events: {events:?}");
    };
    assert_eq!((*first, *second), (0.5, 1.0));
    assert_eq!(
        outcome.outputs,
        [dir.path().join("a.copy"), dir.path().join("b.copy")]
    );
    assert_eq!(outcome.undo, UndoToken::created(outcome.outputs.clone()));
}

#[test]
fn cancelling_leaves_only_the_originals() {
    let dir = TestDir::new();
    let (job, events) = start(&[dir.file("a.txt", "a"), dir.file("b.txt", "wait")]);
    assert!(matches!(events.recv(), Ok(JobEvent::Progress(_))));
    job.cancel();
    job.wait();
    assert!(matches!(
        events.iter().last(),
        Some(JobEvent::Finished(Err(ToolError::Cancelled)))
    ));
    assert_eq!(dir.names(), ["a.txt", "b.txt"]);
}

#[test]
fn a_panicking_tool_fails_and_cleans_up() {
    let dir = TestDir::new();
    let (job, events) = start(&[dir.file("a.txt", "panic")]);
    job.wait();
    assert!(matches!(
        events.iter().last(),
        Some(JobEvent::Finished(Err(ToolError::Failed(_))))
    ));
    assert_eq!(dir.names(), ["a.txt"]);
}
