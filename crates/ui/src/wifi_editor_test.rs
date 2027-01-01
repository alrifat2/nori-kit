use std::time::Instant;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::*;

fn network(name: Option<&str>, security: WifiSecurity) -> Option<WifiNetwork> {
    Some(WifiNetwork {
        name: name.map(str::to_owned),
        security,
    })
}

fn open(
    network: Option<WifiNetwork>,
    cx: &mut TestAppContext,
) -> (Entity<WifiEditor>, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.add_window_view(|window, cx| WifiEditor::new(network, false, window, cx))
}

fn code(view: &Entity<WifiEditor>, cx: &mut VisualTestContext) -> Option<QrCode> {
    let started = Instant::now();
    loop {
        cx.run_until_parked();
        let found = view.read_with(cx, |view, _| view.code().cloned());
        if found.is_some() || started.elapsed() > Duration::from_secs(1) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn status(view: &Entity<WifiEditor>, cx: &VisualTestContext) -> SharedString {
    view.read_with(cx, |view, _| view.status())
}

fn found(password: &str) -> io::Result<SavedPassword> {
    Ok(SavedPassword::Found(password.into()))
}

#[gpui::test]
fn the_password_is_hidden_until_asked_for_and_then_makes_the_code(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Home"), WifiSecurity::Personal), cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.name(), "Home");
        assert_eq!(view.shown_password(), "••••••••");
        assert!(view.can_show_password());
        assert_eq!(view.details(), None);
    });
    assert_eq!(code(&view, cx), None);
    view.update(cx, |view, cx| {
        view.read_password("Home", found("sunny day"), cx)
    });
    assert_eq!(
        code(&view, cx),
        QrCode::new("WIFI:T:WPA;S:Home;P:sunny day;;")
    );
    view.read_with(cx, |view, _| {
        assert_eq!(view.shown_password(), "sunny day");
        assert_eq!(
            view.details().as_deref(),
            Some("Wi-Fi Name: Home\nPassword: sunny day")
        );
        assert!(!view.can_show_password());
    });
}

#[gpui::test]
fn nothing_can_be_typed(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Home"), WifiSecurity::Personal), cx);
    cx.simulate_input("other");
    view.read_with(cx, |view, _| {
        assert_eq!(view.name(), "Home");
        assert_eq!(view.shown_password(), "••••••••");
    });
}

#[gpui::test]
fn open_networks_need_no_password(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Cafe"), WifiSecurity::Open), cx);
    assert_eq!(code(&view, cx), QrCode::new("WIFI:T:nopass;S:Cafe;;"));
    view.read_with(cx, |view, _| {
        assert_eq!(view.shown_password(), "No password needed");
        assert!(!view.can_show_password());
    });
}

#[gpui::test]
fn joining_another_network_forgets_the_old_password(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Home"), WifiSecurity::Personal), cx);
    view.update(cx, |view, cx| {
        view.read_password("Home", found("sunny day"), cx);
        view.show_network(network(Some("Work"), WifiSecurity::Personal), cx);
        view.read_password("Home", found("sunny day"), cx);
    });
    view.read_with(cx, |view, _| {
        assert_eq!(view.name(), "Work");
        assert_eq!(view.shown_password(), "••••••••");
    });
    assert_eq!(code(&view, cx), None);
}

#[gpui::test]
fn missing_names_and_connections_are_explained(cx: &mut TestAppContext) {
    let (view, cx) = open(network(None, WifiSecurity::Personal), cx);
    assert_eq!(status(&view, cx), "Allow Location to see the name");
    view.read_with(cx, |view, _| {
        assert_eq!(view.name(), "Hidden by macOS");
        assert!(!view.can_show_password());
    });
    view.update(cx, |view, cx| view.show_network(None, cx));
    assert_eq!(view.read_with(cx, |view, _| view.name()), "Not connected");
    assert_eq!(status(&view, cx), "");
}

#[gpui::test]
fn work_networks_cannot_be_shared(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Work"), WifiSecurity::Enterprise), cx);
    assert_eq!(code(&view, cx), None);
    view.read_with(cx, |view, _| {
        assert!(view.code_message().starts_with("Work and school"));
        assert!(!view.can_show_password());
    });
}

#[gpui::test]
fn a_password_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
    let (view, cx) = open(network(Some("Home"), WifiSecurity::Personal), cx);
    for (result, message) in [
        (Ok(SavedPassword::Missing), "No saved password on this Mac"),
        (Ok(SavedPassword::Refused), ""),
        (
            Err(io::ErrorKind::Other.into()),
            "macOS didn't share the password",
        ),
    ] {
        view.update(cx, |view, cx| view.read_password("Home", result, cx));
        assert_eq!(status(&view, cx), message);
        assert!(view.read_with(cx, |view, _| view.can_show_password()));
    }
}
