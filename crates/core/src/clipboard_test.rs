use super::*;

fn text(text: &str) -> Clip {
    Clip::Text(text.into())
}

fn picture(length: usize, first: u8) -> Clip {
    let mut bytes = vec![0; length];
    bytes[0] = first;
    Clip::Picture {
        format: PictureFormat::Png,
        bytes: bytes.into(),
    }
}

fn now(clip: Clip) -> Copied {
    Copied::new(clip, SystemTime::UNIX_EPOCH)
}

fn from(name: &str, clip: Clip) -> Copied {
    Copied {
        source: Some(Source {
            name: name.into(),
            app: format!("/Applications/{name}.app").into(),
        }),
        ..now(clip)
    }
}

fn files(paths: &[&str]) -> Clip {
    Clip::Files(paths.iter().map(PathBuf::from).collect())
}

fn clips(history: &ClipHistory, search: &str) -> Vec<Clip> {
    let found = history.search(search, None);
    found.into_iter().map(|copied| copied.clip).collect()
}

fn titles(history: &ClipHistory, search: &str) -> Vec<String> {
    clips(history, search).iter().map(Clip::title).collect()
}

#[test]
fn the_newest_copy_comes_first_and_repeats_move_up() {
    let mut history = ClipHistory::default();
    for word in ["one", "two", "three", "one"] {
        history.add(now(text(word)));
    }
    assert_eq!(titles(&history, ""), ["one", "three", "two"]);
}

#[test]
fn blank_and_huge_copies_are_skipped() {
    let mut history = ClipHistory::default();
    history.add(now(text(" \n\t")));
    history.add(now(Clip::Files([].into())));
    history.add(now(picture(LARGEST_CLIP + 1, 1)));
    assert!(clips(&history, "").is_empty());
}

#[test]
fn old_copies_make_room_for_new_ones() {
    let mut history = ClipHistory::default();
    for number in 0..MOST_CLIPS + 5 {
        history.add(now(text(&format!("copy {number}"))));
    }
    let kept = titles(&history, "");
    assert_eq!(kept.len(), MOST_CLIPS);
    assert_eq!(kept.last().unwrap(), "copy 5");

    for first in 1..=5 {
        history.add(now(picture(LARGEST_CLIP, first)));
    }
    let kept = clips(&history, "");
    assert_eq!(kept.len(), MOST_BYTES / LARGEST_CLIP);
    assert_eq!(kept[0], picture(LARGEST_CLIP, 5));
}

#[test]
fn search_ignores_case_and_looks_at_whole_texts_and_file_names() {
    let mut history = ClipHistory::default();
    let long = format!("{}Needle", "hay ".repeat(200));
    history.add(now(text(&long)));
    history.add(now(Clip::Files(
        [
            PathBuf::from("/Photos/Lisbon.heic"),
            PathBuf::from("/b.txt"),
        ]
        .into(),
    )));
    history.add(now(picture(4, 1)));
    assert_eq!(clips(&history, " NEEDLE "), [text(&long)]);
    assert_eq!(titles(&history, "lisbon"), ["Lisbon.heic, b.txt"]);
    assert_eq!(titles(&history, "photos"), Vec::<String>::new());
    assert_eq!(titles(&history, "picture"), ["Picture"]);
}

#[test]
fn titles_fit_on_one_line() {
    assert_eq!(text("  one\n\ttwo  three ").title(), "one two three");
    assert_eq!(text(&"é".repeat(500)).title().chars().count(), 120);
}

#[test]
fn clearing_forgets_everything() {
    let mut history = ClipHistory::default();
    history.add(now(text("one")));
    history.clear();
    assert!(clips(&history, "").is_empty());
}

#[test]
fn passwords_and_passing_copies_are_private() {
    assert!(is_private([
        "public.utf8-plain-text",
        "org.nspasteboard.ConcealedType"
    ]));
    assert!(is_private(["org.nspasteboard.TransientType"]));
    assert!(!is_private(["public.utf8-plain-text", "public.html"]));
}

#[test]
fn copies_are_sorted_into_kinds_that_can_be_filtered() {
    let mut history = ClipHistory::default();
    let all = [
        (text("Buy milk"), ClipKind::Note),
        (text("see https://example.com"), ClipKind::Note),
        (text(" https://example.com/a\n"), ClipKind::Link),
        (picture(4, 1), ClipKind::Image),
        (files(&["/a.PNG", "/b.heic"]), ClipKind::Image),
        (files(&["/a.png", "/b.pdf"]), ClipKind::File),
    ];
    for (clip, kind) in &all {
        assert_eq!(clip.kind(), *kind, "{clip:?}");
        history.add(now(clip.clone()));
    }
    let found = |words, kind| history.search(words, Some(kind)).len();
    assert_eq!(found("", ClipKind::Note), 2);
    assert_eq!(found("milk", ClipKind::Note), 1);
    assert_eq!(found("milk", ClipKind::Link), 0);
    assert_eq!(found("", ClipKind::Image), 2);
    assert_eq!(found("", ClipKind::File), 1);
}

#[test]
fn every_copy_says_what_it_is() {
    let home = Path::new("/Users/me");
    let shot = Copied {
        name: Some("Screenshot 9.41.png".into()),
        ..now(picture(1_800_000, 1))
    };
    for (copied, bytes, title, details) in [
        (
            from("Notes", text("Invoice 42\nfor March")),
            None,
            "“Invoice 42 for March”",
            "Text · Notes · now",
        ),
        (now(text("hi")), None, "“hi”", "Text · now"),
        (
            from("Safari", text("https://example.com/buy/")),
            None,
            "example.com/buy",
            "Link · Safari · now",
        ),
        (shot, None, "Screenshot 9.41.png", "Image · 1.8 MB · now"),
        (
            from("Safari", picture(2_000, 1)),
            None,
            "Picture from Safari",
            "Image · 2 KB · now",
        ),
        (
            now(files(&["/Users/me/Desktop/a.png"])),
            Some(5_000),
            "a.png",
            "Image · 5 KB · now",
        ),
        (
            now(files(&["/Users/me/Documents/Taxes.pdf"])),
            None,
            "Taxes.pdf",
            "File · ~/Documents · now",
        ),
        (
            now(files(&["/Users/me/a.pdf"])),
            None,
            "a.pdf",
            "File · ~ · now",
        ),
        (
            now(files(&["/Users/meow/a.pdf", "/b.zip"])),
            None,
            "a.pdf, b.zip",
            "2 files · /Users/meow · now",
        ),
    ] {
        assert_eq!(copied.title(), title);
        assert_eq!(copied.details(bytes, home, "now"), details);
    }
}

#[test]
fn copying_again_keeps_the_name_and_first_app_but_not_the_time() {
    let mut history = ClipHistory::default();
    let named = Copied {
        name: Some("Shot.png".into()),
        ..from("Nori", picture(4, 1))
    };
    history.add(named);
    let later = SystemTime::UNIX_EPOCH + Duration::from_secs(9);
    history.add(Copied {
        time: later,
        ..from("Safari", picture(4, 1))
    });
    let found = history.search("shot", None);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].source.as_ref().unwrap().name.as_ref(), "Nori");
    assert_eq!(found[0].time, later);
}

#[test]
fn ages_turn_into_yesterday_and_then_a_date() {
    let day = |year, month, day| Date { year, month, day };
    let today = day(2026, 3, 9);
    for (seconds, copied, label) in [
        (0, today, "just now"),
        (59, today, "just now"),
        (60, today, "1 min ago"),
        (HOUR - 1, today, "59 min ago"),
        (HOUR, today, "1 h ago"),
        (DAY - 1, day(2026, 3, 8), "23 h ago"),
        (DAY, day(2026, 3, 8), "Yesterday"),
        (DAY + HOUR, day(2026, 3, 7), "03/07/2026"),
        (DAY * 90, day(2025, 12, 9), "12/09/2025"),
    ] {
        let age = age_label(Duration::from_secs(seconds), copied, today);
        assert_eq!(age, label);
    }
}
