use super::*;

fn hidden(line: &str) -> Vec<&str> {
    let mut found: Vec<_> = private_text(line)
        .into_iter()
        .map(|range| &line[range])
        .collect();
    found.sort_unstable_by_key(|text| std::cmp::Reverse(text.len()));
    found
}

#[test]
fn finds_private_details() {
    for (line, expected) in [
        ("Contact: sam@example.com now", "sam@example.com"),
        ("Card 4111 1111 1111 1111 exp", "4111 1111 1111 1111"),
        ("Card 4111111111111111", "4111111111111111"),
        ("SSN 078-05-1120", "078-05-1120"),
        ("GB82 WEST 1234 5698 7654 32", "GB82 WEST 1234 5698 7654 32"),
        ("Host 192.0.2.44 up", "192.0.2.44"),
        ("at 00:00:5e:00:53:01", "00:00:5e:00:53:01"),
        ("via 2001:db8::8a2e:370:7334", "2001:db8::8a2e:370:7334"),
        ("Call (212) 555-0199 today", "(212) 555-0199"),
        ("NHS 943 476 5919", "943 476 5919"),
        ("CPF 529.982.247-25", "529.982.247-25"),
        ("Password: tulip harbor", "tulip harbor"),
        ("pin = 4821", "4821"),
        ("CVV: 123", "123"),
        ("Account number: 12-34", "12-34"),
        ("Date of birth: 1 May 1990", "1 May 1990"),
        (
            "key ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        ),
    ] {
        assert!(
            hidden(line).contains(&expected),
            "{line}: {:?}",
            hidden(line)
        );
    }
}

#[test]
fn leaves_ordinary_text_alone() {
    for line in [
        "Weekly planning notes",
        "Total $1,250.00 on 2026-12-30 at 14:05:33",
        "Version 2.14 build 310",
        "Pinned: three tabs",
        "Forgot password?",
        "incomprehensibilities-and-more",
        "Photos.app",
        "Read more at https://apple.com/news",
        "",
    ] {
        assert!(hidden(line).is_empty(), "{line}: {:?}", hidden(line));
    }
}

fn size(width: u32, height: u32) -> PixelSize {
    PixelSize { width, height }
}

#[test]
fn large_images_are_also_read_in_overlapping_tiles() {
    assert_eq!(tiles(size(3000, 2000)).len(), 1);
    let image = size(2560, 8000);
    let tiles = tiles(image);
    assert_eq!((tiles[0].width, tiles[0].height), (2560, 8000));
    assert!(tiles.iter().all(|tile| tile.fits(image)));
    let parts = &tiles[1..];
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[2].y + parts[2].height, 8000);
    for pair in parts.windows(2) {
        assert_eq!(pair[0].y + pair[0].height - pair[1].y, TILE_OVERLAP);
    }
}

#[test]
fn areas_cover_the_box_with_a_margin_inside_the_tile() {
    let tile = PixelRect {
        x: 1000,
        y: 500,
        width: 200,
        height: 100,
    };
    let found = FoundBox {
        left: 0.25,
        bottom: 0.7,
        width: 0.5,
        height: 0.1,
    };
    let area = PrivateArea::text(found, tile).unwrap();
    let expected = PixelRect {
        x: 1048,
        y: 518,
        width: 104,
        height: 14,
    };
    assert_eq!(area, PrivateArea::Details(expected));

    let everything = FoundBox {
        left: 0.0,
        bottom: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let code = PrivateArea::code(everything, tile);
    assert_eq!(code, Some(PrivateArea::Details(tile)));

    let outside = FoundBox { left: 1.5, ..found };
    assert_eq!(PrivateArea::text(outside, tile), None);
}

#[test]
fn faces_get_an_oval_that_leans_with_the_head() {
    let image = size(400, 400);
    let tile = tiles(image)[0];
    let found = FoundBox {
        left: 0.25,
        bottom: 0.25,
        width: 0.5,
        height: 0.5,
    };
    let oval = |tilt: f64| Oval::face(found, tilt, tile);
    let upright = oval(0.0);
    assert_eq!(
        (upright.center, upright.radii),
        ((200.0, 170.0), (140.0, 164.0))
    );
    let bounds = upright.bounds(image).unwrap();
    assert_eq!((bounds.x, bounds.width), (60, 280));
    assert_eq!((bounds.y, bounds.height), (6, 328));

    let lying = oval(std::f64::consts::FRAC_PI_2);
    assert!(lying.center.0 < 171.0 && (lying.center.1 - 200.0).abs() < 0.01);
    let bounds = lying.bounds(image).unwrap();
    assert!(bounds.width > bounds.height);
}

#[test]
fn smearing_keeps_the_face_colour_and_drops_the_detail() {
    let area = tiles(size(480, 480))[0];
    let oval = Oval {
        center: (240.0, 240.0),
        radii: (200.0, 240.0),
        tilt: 0.0,
    };
    let pixels: Vec<u8> = (0..SMEAR_SIDE * SMEAR_SIDE)
        .flat_map(|index| {
            let (x, y) = (index % SMEAR_SIDE, index / SMEAR_SIDE);
            let place = |index: usize| index as f64 * 10.0 + 5.0;
            if oval.distance(place(x), place(y)) > 1.0 {
                [255, 0, 0, 255]
            } else if (x + y) % 2 == 0 {
                [0, 0, 100, 255]
            } else {
                [0, 0, 200, 255]
            }
        })
        .collect();
    for pixel in oval.smear(area, &pixels).as_chunks::<4>().0 {
        assert_eq!((pixel[0], pixel[1], pixel[3]), (0, 0, 255));
        assert!(pixel[2].abs_diff(150) < 12, "{pixel:?}");
    }
}

fn rect(x: u32, y: u32, width: u32, height: u32) -> PixelRect {
    PixelRect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn bars_take_the_size_of_the_words_and_not_of_the_highlight() {
    let image = size(1000, 1000);
    let seen = Seen {
        faces: Vec::new(),
        lines: vec![
            vec![rect(100, 100, 80, 20), rect(190, 100, 100, 20)],
            vec![rect(100, 140, 200, 20)],
        ],
        codes: vec![rect(600, 600, 100, 100)],
    };
    let hide = |marked| hide_marked(marked, &seen, image);
    let bar = |x, y, width, height| PrivateArea::Details(rect(x, y, width, height));

    let first = bar(96, 96, 88, 28);
    assert_eq!(hide(rect(60, 80, 135, 50)), [first]);
    assert_eq!(hide(rect(110, 108, 60, 5)), [first]);
    assert_eq!(hide(rect(130, 104, 10, 10)), [first]);
    assert_eq!(hide(rect(120, 90, 160, 35)), [bar(96, 96, 198, 28)]);
    assert_eq!(
        hide(rect(90, 90, 300, 90)),
        [bar(96, 96, 198, 28), bar(96, 136, 208, 28)]
    );
    assert_eq!(hide(rect(620, 620, 40, 40)), [bar(580, 580, 140, 140)]);
}

#[test]
fn faces_are_blurred_beside_text_and_unknown_things_keep_the_highlight() {
    let image = size(1000, 1000);
    let face = Oval::inside(rect(100, 100, 200, 240));
    let seen = Seen {
        faces: vec![face],
        lines: vec![
            vec![rect(400, 200, 100, 40), rect(520, 200, 200, 40)],
            vec![rect(180, 200, 40, 20)],
        ],
        codes: Vec::new(),
    };
    let hide = |marked| hide_marked(marked, &seen, image);
    assert_eq!(hide(rect(120, 120, 160, 180)), [PrivateArea::Face(face)]);
    assert_eq!(
        hide(rect(80, 80, 430, 300)),
        [
            PrivateArea::Face(face),
            PrivateArea::Details(rect(392, 192, 116, 56))
        ]
    );
    let square = rect(700, 700, 100, 120);
    assert_eq!(hide(square), [PrivateArea::Face(Oval::inside(square))]);
    let wide = rect(700, 700, 200, 50);
    assert_eq!(hide(wide), [PrivateArea::Details(wide)]);
}

#[test]
fn surroundings_stay_inside_the_image() {
    let image = size(300, 200);
    let marked = PixelRect {
        x: 20,
        y: 100,
        width: 100,
        height: 60,
    };
    let around = surroundings(marked, image);
    assert_eq!((around.x, around.width), (0, 170));
    assert_eq!((around.y, around.height), (50, 150));
}
