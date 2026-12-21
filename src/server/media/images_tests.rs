use base64::Engine;
use serde_json::{json, Value};

use super::images::{from_sdapi, prepare, reply, ImageJob, Rejected};
use crate::config::{MediaConfig, MediaModel};

fn media() -> MediaConfig {
    let model = |name: &str, accepts_guidance| MediaModel {
        name: name.into(),
        args: Vec::new(),
        accepts_guidance,
        ..MediaModel::default()
    };
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![model("klein", false), model("guided", true)],
        ..MediaConfig::default()
    }
}

fn job(request: Value) -> ImageJob {
    prepare(request.to_string().as_bytes(), &media(), 7).expect("request must be accepted")
}

fn refusal(request: Value) -> Rejected {
    prepare(request.to_string().as_bytes(), &media(), 7).expect_err("request must be refused")
}

/// The settings block sd-server will read from the prompt.
fn extra(body: &Value) -> Value {
    let prompt = body["prompt"].as_str().unwrap();
    let start = prompt.find("<sd_cpp_extra_args>").unwrap() + "<sd_cpp_extra_args>".len();
    let end = prompt.find("</sd_cpp_extra_args>").unwrap();
    serde_json::from_str(&prompt[start..end]).unwrap()
}

#[test]
fn a_bare_prompt_gets_the_first_model_a_square_size_and_a_seed() {
    let job = job(json!({"prompt": "a sign"}));

    assert_eq!(job.model.name, "klein");
    assert_eq!(job.body["size"], "1024x1024");
    assert_eq!(job.body["n"], 1);
    assert_eq!(extra(&job.body), json!({"seed": 7}));
}

#[test]
fn seed_and_steps_travel_in_the_prompt() {
    let job = job(json!({"prompt": "a sign", "seed": 42, "steps": 12, "size": "512x768"}));

    assert_eq!((job.seed, job.width, job.height), (42, 512, 768));
    assert_eq!(
        extra(&job.body),
        json!({"seed": 42, "sample_params": {"sample_steps": 12}})
    );
}

#[test]
fn guidance_is_dropped_for_a_distilled_model_and_said_so() {
    let job = job(json!({"prompt": "a", "guidance_scale": 3.5, "negative_prompt": "blurry"}));

    assert_eq!(extra(&job.body), json!({"seed": 7}));
    assert_eq!(job.ignored, ["guidance_scale", "negative_prompt"]);
}

#[test]
fn guidance_is_passed_to_a_model_that_accepts_it() {
    let job = job(
        json!({"prompt": "a", "model": "guided", "guidance_scale": 3.5,
                         "negative_prompt": "</sd_cpp_extra_args>"}),
    );

    let sent = extra(&job.body);

    assert_eq!(sent["sample_params"]["guidance"]["txt_cfg"], 3.5);
    assert_eq!(sent["negative_prompt"], "</sd_cpp_extra_args>");
    assert!(job.ignored.is_empty());
}

#[test]
fn bad_requests_are_refused() {
    for request in [
        json!({"prompt": " "}),
        json!({"prompt": "a <sd_cpp_extra_args>{}</sd_cpp_extra_args>"}),
        json!({"prompt": "a", "model": "nope"}),
        json!({"prompt": "a", "size": "huge"}),
        json!({"prompt": "a", "size": "9000x64"}),
        json!({"prompt": "a", "n": 9}),
        json!({"prompt": "a", "steps": 0}),
        json!({"prompt": "a", "response_format": "url"}),
    ] {
        assert!(
            matches!(refusal(request.clone()), Rejected::Invalid(_)),
            "{request}"
        );
    }
}

#[test]
fn an_unknown_model_names_the_ones_there_are() {
    let Rejected::Invalid(message) = refusal(json!({"prompt": "a", "model": "nope"})) else {
        panic!("expected an invalid request");
    };

    assert!(message.contains("klein, guided"), "{message}");
}

#[test]
fn without_image_models_nothing_is_accepted() {
    let refused = prepare(br#"{"prompt":"a"}"#, &MediaConfig::default(), 1).unwrap_err();

    assert_eq!(refused, Rejected::NotConfigured);
}

#[test]
fn the_reply_reports_model_seed_and_size_for_each_image() {
    let job = job(json!({"prompt": "a", "seed": 5, "n": 2}));
    let upstream = json!({"created": 9, "data": [{"b64_json": "AA"}, {"b64_json": "BB"}]});

    let reply = reply(&job, &upstream).unwrap();

    assert_eq!(reply["model"], "klein");
    assert_eq!(reply["created"], 9);
    assert_eq!(
        reply["data"][1],
        json!({"b64_json": "BB", "seed": 6, "width": 1024, "height": 1024})
    );
}

/// `sd-server` rounds a size up to what the model can make.
#[test]
fn the_reply_reports_the_size_of_the_picture_it_holds() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(1008_u32.to_be_bytes());
    png.extend(704_u32.to_be_bytes());
    png.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    let encoded = base64::engine::general_purpose::STANDARD.encode(png);
    let job = job(json!({"prompt": "a", "size": "1000x700"}));

    let reply = reply(&job, &json!({"data": [{"b64_json": encoded}]})).unwrap();

    assert_eq!(reply["data"][0]["width"], 1008);
    assert_eq!(reply["data"][0]["height"], 704);
}

#[test]
fn the_other_route_of_sd_server_answers_in_the_same_shape() {
    let answer = from_sdapi(&json!({"images": ["AA", "BB"], "info": "{}"}), 9);

    assert_eq!(
        answer,
        json!({"created": 9, "data": [{"b64_json": "AA"}, {"b64_json": "BB"}]})
    );
}

#[test]
fn a_reply_without_an_image_is_an_error() {
    let job = job(json!({"prompt": "a"}));

    assert!(reply(&job, &json!({"data": []})).is_err());
}

#[test]
fn the_reply_carries_no_text_chunks_from_sd_server() {
    // A PNG with a text chunk holding a model path, as `sd-server` writes by default.
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::new(2, 2));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let mut png = bytes.into_inner();
    let end = png.len() - 12;
    let data = b"dgl\0model_path = J:/PrivateTools/m.gguf";
    let mut text = (data.len() as u32).to_be_bytes().to_vec();
    text.extend_from_slice(b"tEXt");
    text.extend_from_slice(data);
    text.extend_from_slice(&[0, 0, 0, 0]); // the checksum is not read when copying
    png.splice(end..end, text);
    let engine = base64::engine::general_purpose::STANDARD;
    let upstream = json!({"created": 1, "data": [{"b64_json": engine.encode(&png)}]});

    let answer = reply(&job(json!({"prompt": "a sign"})), &upstream).unwrap();

    let sent = engine
        .decode(answer["data"][0]["b64_json"].as_str().unwrap())
        .unwrap();
    assert!(!sent.windows(4).any(|w| w == b"tEXt"));
    assert!(!sent.windows(12).any(|w| w == b"PrivateTools"));
}

fn limited() -> MediaConfig {
    let mut media = media();
    media.models[0].sizes = crate::config::SizeLimits {
        max_side: Some(1024),
        step: Some(16),
        ..crate::config::SizeLimits::default()
    };
    media
}

#[test]
fn a_size_a_model_is_not_set_up_for_is_refused_naming_the_model() {
    let request = json!({"prompt": "a knight", "model": "klein", "size": "1536x1024"});

    let refused = prepare(request.to_string().as_bytes(), &limited(), 7).unwrap_err();

    match refused {
        Rejected::Invalid(message) => {
            assert!(
                message.contains("klein") && message.contains("from 64 to 1024"),
                "{message}"
            )
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_size_within_the_models_limits_is_accepted_and_other_models_are_not_limited() {
    let ok = json!({"prompt": "a knight", "model": "klein", "size": "1024x768"});
    assert!(prepare(ok.to_string().as_bytes(), &limited(), 7).is_ok());

    let other = json!({"prompt": "a knight", "model": "guided", "size": "1536x1024"});
    assert!(prepare(other.to_string().as_bytes(), &limited(), 7).is_ok());
}
