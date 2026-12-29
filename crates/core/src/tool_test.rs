use super::*;

struct Named(&'static str, &'static str);

impl Tool for Named {
    fn id(&self) -> &str {
        self.0
    }
    fn name(&self) -> &str {
        self.1
    }
    fn plan(&self, _: &[PathBuf]) -> Result<Plan, ToolError> {
        Err(ToolError::NoInputs)
    }
    fn run(&self, _: &Plan, _: &dyn Fn(f32), _: &CancelToken) -> Result<Outcome, ToolError> {
        Err(ToolError::Cancelled)
    }
}

#[test]
fn registry_finds_tools_and_rejects_duplicate_ids() {
    let mut registry = ToolRegistry::default();
    assert!(registry.register(Arc::new(Named("a", "First"))));
    assert!(!registry.register(Arc::new(Named("a", "Second"))));
    assert_eq!(registry.get("a").unwrap().name(), "First");
    assert!(registry.get("b").is_none());
}
