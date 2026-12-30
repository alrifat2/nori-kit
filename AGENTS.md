# AGENTS.md

# Nori

Nori is an open-source, privacy-first, context-aware radial menu for macOS, built with Rust and [GPUI](https://github.com/zed-industries/gpui).

Drag a file and press `⌥` (or `⌘+⌥` with nothing selected) and a ring of relevant tools opens under the cursor.

Everything runs on-device. No uploads, accounts, analytics or telemetry. Ever.

This is an original implementation. Do not copy the name, icons, copy or assets of any commercial product.

---

## Architecture

### Workspace

- `crates/core`: Tool trait, registry, ring/config model, UTI/context matching, job engine, polar geometry. Pure Rust, no UI, no OS calls. Most tests live here.
- `crates/platform-macos`: The only place with `unsafe`/`objc2-*`: input and drag detection, focus, window backdrop, permissions, Apple-framework wrappers.
- `crates/ui`: GPUI application, radial menu, shelf, settings, overlays and reusable UI components. Keep business logic out.
- `crates/tools`: All tool implementations, with one folder per group inside `src`, e.g. `src/images/convert.rs`. Groups: images, video, audio, pdf, files, starter. Add a group's folder with its first tool.

### Dependency boundaries

- `core` must not depend on GPUI, macOS frameworks or platform-specific code.
- `platform-macos` may depend on `core` and Apple frameworks.
- `ui` may depend on `core` and `platform-macos`.
- `tools` may depend on `core`, `platform-macos` and required processing libraries. `ui` may depend on `tools`.
- Avoid circular dependencies.
- Keep GPUI-specific code inside `crates/ui`.
- Do not introduce platform-specific dependencies into the core.

---

## GPUI: Rules for Working With It

GPUI is actively developed. Its API may change.

1. **Read first.** Inspect the actual GPUI version pinned by the project before writing UI code. Use the corresponding source and examples as the authority.
2. **Verify APIs.** Do not invent GPUI methods, types, traits or event-handling patterns from memory. Search the pinned source and existing project usage.
3. **Pin dependencies.** Keep GPUI and related Zed crates on compatible, explicitly pinned revisions or versions. Avoid floating Git branches for reproducible builds.
4. **Follow existing conventions.** Prefer established GPUI patterns for entities, views, actions, event handling, focus, windows, rendering and state updates.
5. **Keep views thin.** GPUI views render state and forward user actions. Tool execution, context matching, geometry and business logic belong elsewhere.
6. **Use GPUI state correctly.** Follow its entity, model, subscription and notification patterns. Do not introduce ad-hoc shared mutable state when GPUI already provides an appropriate mechanism.
7. **Keep expensive work off the UI thread.** File processing, metadata extraction and other long-running work must execute asynchronously or on worker threads.
8. **Do not block rendering.** UI updates should remain responsive while tools execute, cancel or report progress.
9. **Verify UI changes.** Build the application, run available automated UI tests and inspect screenshots or rendered output when supported by the environment.
10. **Check upstream changes before dependency bumps.** Do not perform blanket dependency updates that unexpectedly change GPUI or related crates.

### GPUI UI architecture

- The radial menu is a native floating overlay, not a conventional application window.
- Use GPUI's window and platform integration capabilities where appropriate.
- Keep native window configuration and macOS-specific behavior in `platform-macos` wherever possible.
- Use GPUI for rendering, event handling and UI state.
- The UI must not own the ring's selection geometry.
- Use core's pure geometry functions to determine the selected slice.
- Use explicit messages or state updates to communicate between platform events, jobs and views.
- Never mutate GPUI view state directly from background threads.
- Use the supported GPUI mechanisms for dispatching updates back to the UI thread.
- Open the ring as `WindowKind::PopUp` with `focus: false`. This keeps the current app active and works across Spaces and over fullscreen apps.
- Keep the ring window `Transparent` and attach the circular glass from `platform-macos` (`NSGlassEffectView`, with a masked `NSVisualEffectView` before macOS 26). GPUI's own `Blurred` background is rectangular.
- GPUI activates the app on every file drop. Always hand focus back to the previously active app.
- Use [Lucide](https://lucide.dev) for icons and keep its license beside them.

### GPUI verification

Before considering UI work complete:

- Confirm the application builds against the pinned GPUI version.
- Verify rendering and event handling.
- Exercise relevant keyboard and pointer interactions.
- Test state updates and view lifecycle behavior.
- Inspect visual output where possible.
- Document anything that cannot be verified in the sandbox.

Do not assume that a successful build proves native macOS overlay behavior.

---

## Tool Design (Non-Negotiable)

Every tool is two-phase so a preview is guaranteed by the framework.

### Phase 1: Plan

`plan(inputs) -> Plan`

- Must have no side effects.
- Returns a preview describing the proposed operation.
- May include estimated output size, destination paths and files affected.
- Must validate inputs before execution.
- Must not modify or delete user data.

### Phase 2: Run

`run(plan, progress, cancel) -> Outcome`

- Executes the previously generated plan.
- Reports progress.
- Supports cancellation.
- Returns an Outcome listing the created files.
- Must handle errors without leaving partially written or corrupted outputs where reasonably possible.

Destructive or size-changing tools (compress, resize, organize, uninstall) must always produce a Plan before running.

### File safety

- Never overwrite originals.
- Write outputs beside originals in the same folder.
- Use collision-safe output filenames.
- Deleting means moving to Trash.
- Never silently discard user data.
- Clean up incomplete temporary outputs after failures or cancellation.

### Processing libraries

Prefer Apple frameworks:

- Vision
- ImageIO
- AVFoundation
- PDFKit
- UniformTypeIdentifiers

A bundled binary (e.g. ffmpeg) is an optional, separately downloaded sidecar because of GPL.

Do not bundle GPL or AGPL dependencies into the application without explicit approval.

---

## macOS Integration Rules

### Unsafe code

- All `unsafe` and `objc2-*` stay in `platform-macos`.
- Keep each `unsafe` block small.
- Avoid unsafe code when a safe API exists.
- Keep Apple framework wrappers small and isolated.

### Drag detection

- Detect Option-modified file drags by polling `NSEvent` button and modifier state together with the drag pasteboard's change count. This needs no permissions, so do not replace it with an event tap.
- The drag pasteboard keeps old contents. Only a changed count means a new drag.

### Permissions

Ask only when a feature needs it. Handle these permissions at runtime:

- Input Monitoring
- Accessibility
- Screen Recording

Requirements:

- Detect permission state.
- Degrade gracefully when permission is unavailable.
- Show clear guidance explaining how to grant permissions.
- Never attempt to bypass, pre-approve or script around TCC.
- Never assume permission has been granted.
- Do not repeatedly prompt users unnecessarily.

### Pasteboard privacy

Respect:

- `org.nspasteboard.ConcealedType`
- Transient pasteboard types
- Other privacy-sensitive pasteboard metadata

Never persist concealed or transient pasteboard content.

Inspect only the minimum pasteboard information needed to identify the dragged files.

### Credentials

Never commit:

- Certificates
- Private keys
- Notarization credentials
- Apple IDs
- Signing credentials

Do not read credential files, keychains, `~/.ssh`, `.env` or similar locations.

If signing or notarization is needed, ask the user to perform the operation.

---

## Threading and Concurrency

- GPUI view functions and UI state updates run on the UI thread.
- Background workers must never directly mutate UI state.
- Event monitors, pasteboard watchers and long-running jobs operate independently.
- Communicate through channels, messages or appropriate GPUI dispatch mechanisms.
- Return UI updates through the supported GPUI mechanisms.
- Never block the UI thread on file operations.
- Support cancellation for long-running operations.
- Ensure worker shutdown and application termination are handled safely.

---

## Testing

### Test files

- Put unit tests in their own file beside the source, named `{file_name}_test.rs`, e.g. `job.rs` and `job_test.rs`.
- Declare it at the end of the source file with `#[cfg(test)]`, `#[path = "job_test.rs"]` and `mod tests;`.
- Keep tests in the source file only when the main code is a few lines and there are just 1-2 tests.

### Core

Unit-test all pure logic:

- Tool registry.
- Context matching.
- UTI matching.
- Ring configuration parsing and validation.
- Polar geometry.
- Slice hit-testing.
- Plan generation.
- Job lifecycle.
- Cancellation.

Use fixture files in `tests/fixtures`.

### Tools

Every tool must have tests for its `plan` implementation.

Test:

- Valid inputs.
- Invalid inputs.
- Unsupported file types.
- Output estimation.
- Destination paths.
- Filename collisions.
- Cancellation where applicable.
- Error handling.

### UI

Test where supported:

- Ring rendering.
- Slice selection.
- Keyboard interactions.
- Pointer interactions.
- State updates.
- Settings and configuration changes.
- Shelf behavior.
- Loading and error states.

Use GPUI's available testing and rendering capabilities. Inspect screenshots or rendered output when possible.

### macOS integration

Agents cannot verify the following in a sandbox:

- Event taps.
- Finder drags.
- Native permission prompts.
- Spaces.
- Fullscreen behavior.
- Actual macOS window activation and focus behavior.

Do not claim these work without manual verification on a real Mac.

End integration tasks with a short manual checklist for the human, describing what to do and what to expect.

### Test data

- Commit no private data.
- No real card numbers, SSNs or account numbers.
- Use synthetic fixtures.
- Never use real user files as test fixtures.

---

## Commands

Run the app:

```bash
cargo run             # Option-drag a file to open the ring
cargo run -- --show   # Open the ring at the cursor right away, for UI work
```

Before reporting any change as complete, run:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All three must pass.

Also:

- Build the GPUI application using the project's configured build command.
- Run relevant UI tests.
- Inspect visual output when available. The UI tests render the ring to `target/tmp/ring.png`.

Do not report a command as passing unless it was actually executed successfully.

If a command cannot run because of the environment, report that explicitly.

---

## Scope Discipline

- Make the smallest change that solves the task.
- No speculative abstractions.
- No unrelated refactors.
- No code comments of any kind (`//`, `///`, `//!`, `/* */`). Use clear names instead.
- Do not add dependencies without checking license and maintenance status.
- Prefer MIT, Apache-2.0 and BSD-compatible dependencies.
- Flag GPL/AGPL dependencies before introducing them.
- Explain why new dependencies are necessary.
- Do not silently change public APIs.
- Do not introduce network dependencies into core functionality.

### Out of scope for now

- Video editing UI.
- Office-to-PDF conversion.
- Lock-screen lyrics.

---

## Definition of Done

A task is complete only when:

1. The implementation matches the requested scope.
2. Workspace builds successfully.
3. Formatting passes.
4. Clippy passes with warnings denied.
5. Workspace tests pass.
6. Relevant tool plans have unit tests.
7. UI changes have been verified to the highest level available.
8. No original files are overwritten.
9. Privacy requirements remain intact.
10. Unverified native macOS behavior is explicitly documented.
11. Any necessary manual verification steps are provided.

Never claim native macOS behavior has been verified when only sandbox or simulated testing was possible.

**Nori's guiding principle: Fast, native, private.**
