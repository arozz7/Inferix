//! Selecting things in a picture: what a request must look like, and what is made of the masks.

use axum::body::Bytes;
use base64::Engine;
use image::{GrayImage, ImageFormat, Luma};
use serde_json::json;

use super::segment::{
    bbox_of, choose, edit_mask_png, grow, matte_png, parse_request, read_answer, subject_found,
    union, Found, Output, Point, Prompt,
};

/// A PNG of `width` by `height`, for a request's `image` part.
fn picture(width: u32, height: u32) -> Bytes {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(width, height))
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
    out.into_inner().into()
}

fn parts(extra: &[(&str, &str)]) -> Vec<(String, Bytes)> {
    let mut parts = vec![("image".to_string(), picture(100, 80))];
    parts.extend(
        extra
            .iter()
            .map(|(name, value)| (name.to_string(), Bytes::from(value.to_string()))),
    );
    parts
}

fn refusal(extra: &[(&str, &str)]) -> String {
    parse_request(parts(extra)).expect_err("request must be refused")
}

/// A mask of `width` by `height` with the pixels in `inside` set.
fn mask(width: u32, height: u32, inside: &[(u32, u32)]) -> GrayImage {
    let mut mask = GrayImage::new(width, height);
    for &(x, y) in inside {
        mask.put_pixel(x, y, Luma([255]));
    }
    mask
}

fn set(mask: &GrayImage) -> Vec<(u32, u32)> {
    mask.enumerate_pixels()
        .filter(|(_, _, p)| p[0] > 127)
        .map(|(x, y, _)| (x, y))
        .collect()
}

// ---- the request

#[test]
fn a_name_is_the_whole_request_and_the_defaults_make_an_edit_mask() {
    let request = parse_request(parts(&[("name", "the knight's helmet")])).unwrap();

    assert_eq!(request.prompt, Prompt::Name("the knight's helmet".into()));
    assert_eq!((request.width, request.height), (100, 80));
    assert_eq!(request.output, Output::EditMask);
    assert_eq!(request.grow, 8);
    assert_eq!(request.candidate, None);
}

#[test]
fn exactly_one_kind_of_prompt_is_needed() {
    let none = refusal(&[]);
    assert!(
        none.contains("name") && none.contains("box") && none.contains("point"),
        "{none}"
    );

    let two = refusal(&[("name", "helmet"), ("box", "1,1,5,5")]);
    assert!(two.contains("only one"), "{two}");
    assert!(refusal(&[("name", "  ")]).contains("`name`"));
}

#[test]
fn a_box_must_make_sense_and_lie_inside_the_picture() {
    let ok = parse_request(parts(&[("box", "10, 20, 60.5, 70")])).unwrap();
    assert_eq!(ok.prompt, Prompt::Box([10.0, 20.0, 60.5, 70.0]));

    for bad in [
        "10,20,60",
        "a,b,c,d",
        "60,20,10,70",
        "10,70,60,20",
        "0,0,101,80",
        "-1,0,5,5",
    ] {
        assert!(refusal(&[("box", bad)]).contains("`box`"), "{bad}");
    }
}

#[test]
fn points_are_positive_unless_labelled_zero_and_the_first_kind_is_needed() {
    let request = parse_request(parts(&[
        ("point", "10,20"),
        ("point", "30,40,0"),
        ("point", "5,6,1"),
    ]))
    .unwrap();

    assert_eq!(
        request.prompt,
        Prompt::Points(vec![
            Point {
                x: 10.0,
                y: 20.0,
                positive: true
            },
            Point {
                x: 30.0,
                y: 40.0,
                positive: false
            },
            Point {
                x: 5.0,
                y: 6.0,
                positive: true
            },
        ])
    );
    assert!(refusal(&[("point", "30,40,0")]).contains("at least one"));
    assert!(refusal(&[("point", "101,40")]).contains("`point`"));
    assert!(refusal(&[("point", "10,10,2")]).contains("`point`"));
    assert!(refusal(&[("point", "10")]).contains("`point`"));
    let many: Vec<(&str, &str)> = vec![("point", "1,1"); 17];
    assert!(refusal(&many).contains("at most 16"));
}

#[test]
fn grow_defaults_to_room_for_an_edit_and_nothing_for_the_other_outputs() {
    let matte = parse_request(parts(&[("name", "x"), ("output", "matte")])).unwrap();
    assert_eq!((matte.output, matte.grow), (Output::Matte, 0));
    let json = parse_request(parts(&[("name", "x"), ("output", "json")])).unwrap();
    assert_eq!((json.output, json.grow), (Output::Json, 0));
    let explicit =
        parse_request(parts(&[("name", "x"), ("output", "matte"), ("grow", "12")])).unwrap();
    assert_eq!(explicit.grow, 12);
    let none = parse_request(parts(&[("name", "x"), ("grow", "0")])).unwrap();
    assert_eq!(none.grow, 0);

    assert!(refusal(&[("name", "x"), ("grow", "65")]).contains("0 to 64"));
    assert!(refusal(&[("name", "x"), ("grow", "-1")]).contains("`grow`"));
    assert!(refusal(&[("name", "x"), ("output", "png")]).contains("edit-mask"));
}

#[test]
fn a_candidate_is_a_small_number() {
    let request = parse_request(parts(&[("point", "5,5"), ("candidate", "2")])).unwrap();
    assert_eq!(request.candidate, Some(2));
    assert!(refusal(&[("point", "5,5"), ("candidate", "3")]).contains("`candidate`"));
}

#[test]
fn fields_must_be_known_and_unrepeated_and_the_picture_a_picture() {
    assert!(refusal(&[("name", "x"), ("colour", "red")]).contains("unknown field"));
    assert!(refusal(&[("name", "x"), ("name", "y")]).contains("twice"));
    let no_picture = parse_request(vec![("name".into(), Bytes::from("x"))]).unwrap_err();
    assert!(no_picture.contains("`image`"), "{no_picture}");
    let not_a_picture = parse_request(vec![
        ("image".into(), Bytes::from("not a picture")),
        ("name".into(), Bytes::from("x")),
    ])
    .unwrap_err();
    assert!(not_a_picture.contains("`image`"), "{not_a_picture}");
}

// ---- the masks

#[test]
fn growing_by_zero_changes_nothing() {
    let one = mask(9, 9, &[(4, 4)]);
    assert_eq!(set(&grow(&one, 0)), vec![(4, 4)]);
}

#[test]
fn growing_makes_a_disc_of_the_radius() {
    let grown = grow(&mask(11, 11, &[(5, 5)]), 2);
    let expected: Vec<(u32, u32)> = (0..11)
        .flat_map(|y| (0..11).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let (dx, dy) = (x as i32 - 5, y as i32 - 5);
            dx * dx + dy * dy <= 4
        })
        .collect();

    assert_eq!(set(&grown), expected);
    assert_eq!(expected.len(), 13);
}

#[test]
fn growing_stops_at_the_edge_and_leaves_the_inside_alone() {
    let corner = grow(&mask(6, 6, &[(0, 0)]), 3);
    assert!(set(&corner).contains(&(3, 0)) && set(&corner).contains(&(0, 3)));
    assert!(!set(&corner).contains(&(3, 3)));
    let block = mask(6, 6, &[(2, 2), (3, 2), (2, 3), (3, 3)]);
    for pixel in set(&block) {
        assert!(set(&grow(&block, 1)).contains(&pixel));
    }
}

#[test]
fn an_empty_mask_stays_empty() {
    assert!(set(&grow(&mask(8, 8, &[]), 5)).is_empty());
}

#[test]
fn the_edit_mask_is_transparent_where_the_object_is() {
    let png = edit_mask_png(&mask(4, 3, &[(1, 1)])).unwrap();
    let rgba = image::load_from_memory(&png).unwrap().to_rgba8();

    assert_eq!(rgba.dimensions(), (4, 3));
    assert_eq!(rgba.get_pixel(1, 1)[3], 0);
    assert_eq!(rgba.get_pixel(0, 0)[3], 255);
    assert_eq!(rgba.get_pixel(3, 2)[3], 255);
}

#[test]
fn the_matte_is_white_where_the_object_is() {
    let png = matte_png(&mask(4, 3, &[(1, 1)])).unwrap();
    let gray = image::load_from_memory(&png).unwrap().to_luma8();

    assert_eq!(gray.dimensions(), (4, 3));
    assert_eq!(gray.get_pixel(1, 1)[0], 255);
    assert_eq!(gray.get_pixel(0, 0)[0], 0);
}

#[test]
fn masks_are_combined_and_measured() {
    let both = union(&[mask(5, 5, &[(0, 0)]), mask(5, 5, &[(4, 4), (0, 0)])]);
    assert_eq!(set(&both), vec![(0, 0), (4, 4)]);
    assert_eq!(bbox_of(&both), Some([0, 0, 4, 4]));
    assert_eq!(bbox_of(&mask(5, 5, &[])), None);
}

// ---- the worker's answer

fn encoded(mask: &GrayImage) -> String {
    base64::engine::general_purpose::STANDARD.encode(matte_png(mask).unwrap())
}

#[test]
fn the_answer_is_read_best_first_with_masks_the_size_of_the_picture() {
    let low = mask(6, 4, &[(0, 0)]);
    let high = mask(6, 4, &[(3, 2), (4, 2)]);
    let answer = json!({"masks": [
        {"score": 0.4, "png": encoded(&low)},
        {"score": 0.9, "png": encoded(&high)},
    ]});

    let found = read_answer(&answer, 6, 4).unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].score, 0.9);
    assert_eq!(set(&found[0].mask), vec![(3, 2), (4, 2)]);
    assert_eq!(found[0].bbox, [3, 2, 4, 2]);
    assert_eq!(found[1].score, 0.4);
}

#[test]
fn a_mask_of_the_wrong_size_or_an_unreadable_answer_is_an_error() {
    let wrong = json!({"masks": [{"score": 0.9, "png": encoded(&mask(3, 3, &[(1, 1)]))}]});
    assert!(read_answer(&wrong, 6, 4)
        .unwrap_err()
        .to_string()
        .contains("size"));
    assert!(read_answer(&json!({"nope": 1}), 6, 4).is_err());
    assert!(read_answer(&json!({"masks": [{"score": 0.9, "png": "!!"}]}), 6, 4).is_err());
}

fn found(score: f64, inside: &[(u32, u32)]) -> Found {
    let mask = mask(8, 8, inside);
    Found {
        score,
        bbox: bbox_of(&mask).unwrap_or([0, 0, 0, 0]),
        mask,
    }
}

#[test]
fn a_name_selects_every_instance_unless_one_is_asked_for() {
    let all = vec![found(0.9, &[(1, 1)]), found(0.8, &[(6, 6)])];
    let prompt = Prompt::Name("helmet".into());

    let everything = choose(&all, &prompt, None).unwrap();
    assert_eq!(set(&everything), vec![(1, 1), (6, 6)]);
    let second = choose(&all, &prompt, Some(1)).unwrap();
    assert_eq!(set(&second), vec![(6, 6)]);
    assert!(choose(&all, &prompt, Some(2))
        .unwrap_err()
        .contains("only 2"));
}

#[test]
fn a_click_or_a_box_selects_the_best_candidate_unless_another_is_asked_for() {
    let candidates = vec![found(0.95, &[(1, 1), (2, 1)]), found(0.7, &[(1, 1)])];
    let click = Prompt::Points(vec![Point {
        x: 1.0,
        y: 1.0,
        positive: true,
    }]);

    assert_eq!(
        set(&choose(&candidates, &click, None).unwrap()),
        vec![(1, 1), (2, 1)]
    );
    assert_eq!(
        set(&choose(&candidates, &click, Some(1)).unwrap()),
        vec![(1, 1)]
    );
}

#[test]
fn nothing_found_is_said_in_words() {
    let error = choose(&[], &Prompt::Name("helmet".into()), None).unwrap_err();
    assert!(error.contains("helmet"), "{error}");
    let click = choose(&[], &Prompt::Box([0.0, 0.0, 1.0, 1.0]), None).unwrap_err();
    assert!(click.contains("nothing"), "{click}");
}

#[test]
fn a_mode_is_a_prompt_of_its_own() {
    let subject = parse_request(parts(&[("mode", "subject")])).unwrap();
    assert_eq!(subject.prompt, Prompt::Subject);
    assert!(subject.prompt.is_whole_picture());
    let background = parse_request(parts(&[("mode", " background ")])).unwrap();
    assert_eq!(background.prompt, Prompt::Background);

    assert!(refusal(&[("mode", "everything")]).contains("subject or background"));
    assert!(refusal(&[("mode", "subject"), ("name", "dog")]).contains("only one"));
    assert!(refusal(&[("mode", "subject"), ("candidate", "1")]).contains("`candidate`"));
    assert!(!Prompt::Name("dog".into()).is_whole_picture());
}

/// A cut-out of `width` by `height` that is opaque only at `inside`.
fn cut_out(width: u32, height: u32, inside: &[(u32, u32)]) -> Vec<u8> {
    let mut picture = image::RgbaImage::new(width, height);
    for &(x, y) in inside {
        picture.put_pixel(x, y, image::Rgba([10, 20, 30, 255]));
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[test]
fn the_subject_is_where_the_cut_out_is_opaque_and_the_background_is_the_rest() {
    let cut = cut_out(4, 3, &[(1, 1), (2, 1)]);

    let subject = subject_found(&cut, &Prompt::Subject, 4, 3).unwrap();
    assert_eq!(set(&subject[0].mask), vec![(1, 1), (2, 1)]);
    assert_eq!(subject[0].bbox, [1, 1, 2, 1]);

    let background = subject_found(&cut, &Prompt::Background, 4, 3).unwrap();
    assert_eq!(set(&background[0].mask).len(), 12 - 2);
    assert!(!set(&background[0].mask).contains(&(1, 1)));
}

#[test]
fn no_subject_or_no_background_is_nothing_found() {
    let empty = cut_out(4, 3, &[]);
    assert!(subject_found(&empty, &Prompt::Subject, 4, 3)
        .unwrap()
        .is_empty());
    let everything: Vec<_> = (0..4).flat_map(|x| (0..3).map(move |y| (x, y))).collect();
    let full = cut_out(4, 3, &everything);
    assert!(subject_found(&full, &Prompt::Background, 4, 3)
        .unwrap()
        .is_empty());

    assert!(choose(&[], &Prompt::Subject, None)
        .unwrap_err()
        .contains("subject"));
    assert!(choose(&[], &Prompt::Background, None)
        .unwrap_err()
        .contains("background"));
}

#[test]
fn a_cut_out_of_the_wrong_size_is_an_error() {
    let cut = cut_out(4, 3, &[]);
    assert!(subject_found(&cut, &Prompt::Subject, 5, 3).is_err());
    assert!(subject_found(b"nope", &Prompt::Subject, 4, 3).is_err());
}
