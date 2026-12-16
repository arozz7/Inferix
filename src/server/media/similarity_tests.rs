use std::io::Cursor;

use axum::body::Bytes;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::json;

use super::images::Rejected;
use super::similarity::{compare, prepare, read_scores, Scorer, SimilarityJob};
use crate::config::{MediaConfig, SimilarityConfig};

fn picture(shade: u8) -> Bytes {
    let picture = DynamicImage::from(RgbaImage::from_pixel(8, 8, Rgba([shade, 9, 9, 255])));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn media() -> MediaConfig {
    MediaConfig {
        similarity: SimilarityConfig {
            python: Some("python".into()),
            model: Some("model.onnx".into()),
            ..SimilarityConfig::default()
        },
        ..MediaConfig::default()
    }
}

fn form(images: usize, candidates: usize) -> Vec<(String, Bytes)> {
    let part = |name: &str| (name.to_string(), picture(1));
    let mut parts: Vec<_> = (0..images).map(|_| part("image")).collect();
    parts.extend((0..candidates).map(|_| part("candidate")));
    parts
}

fn refusal(parts: Vec<(String, Bytes)>) -> String {
    match prepare(parts, &media()) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn candidates_keep_the_order_they_were_sent_in() {
    let parts = vec![
        ("candidate".to_string(), picture(2)),
        ("image".to_string(), picture(1)),
        ("candidate".to_string(), picture(3)),
    ];
    let job = prepare(parts, &media()).unwrap();
    assert_eq!(job.reference, picture(1));
    assert_eq!(job.candidates, [picture(2), picture(3)]);
}

#[test]
fn a_reference_picture_is_required_and_only_one() {
    assert!(refusal(form(0, 1)).contains("`image` is required"));
    assert!(refusal(form(2, 1)).contains("one `image`"));
}

#[test]
fn there_must_be_one_to_32_candidates() {
    assert!(refusal(form(1, 0)).contains("`candidate`"));
    assert!(refusal(form(1, 33)).contains("32"));
    assert!(prepare(form(1, 32), &media()).is_ok());
}

#[test]
fn a_file_that_is_no_picture_is_named() {
    let mut parts = form(1, 1);
    parts.push(("candidate".to_string(), Bytes::from_static(b"hello")));
    assert!(refusal(parts).starts_with("candidate 1:"));
}

#[test]
fn unknown_fields_are_refused() {
    let mut parts = form(1, 1);
    parts.push(("threshold".to_string(), Bytes::from_static(b"0.5")));
    assert!(refusal(parts).contains("threshold"));
}

#[test]
fn without_settings_there_is_no_comparing() {
    let refused = prepare(form(1, 1), &MediaConfig::default());
    assert!(matches!(refused, Err(Rejected::NotConfigured)));
}

#[test]
fn scores_are_read_and_kept_within_the_range_of_a_cosine() {
    let scores = read_scores(b"[0.5, -0.25, 1.0000002]\n", 3).unwrap();
    assert_eq!(scores, [0.5, -0.25, 1.0]);
}

#[test]
fn an_answer_that_is_not_one_number_per_candidate_is_refused() {
    for answer in [
        &b"[0.5]"[..],
        b"[0.5, 0.4, 0.3]",
        b"[0.5, NaN]",
        b"[0.5, null]",
        b"sorry",
    ] {
        assert!(read_scores(answer, 2).is_err());
    }
}

struct Fake(Vec<f32>);

impl Scorer for Fake {
    async fn score(&self, _job: &SimilarityJob) -> anyhow::Result<Vec<f32>> {
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn the_reply_pairs_each_score_with_its_candidate() {
    let job = prepare(form(1, 2), &media()).unwrap();
    let reply = compare(&Fake(vec![0.875, 0.25]), &job, "dino")
        .await
        .unwrap();
    assert_eq!(
        reply,
        json!({"model": "dino", "data": [
            {"index": 0, "similarity": 0.875},
            {"index": 1, "similarity": 0.25},
        ]})
    );
}

#[tokio::test]
#[ignore = "needs Python with onnxruntime and the model"]
async fn real_model_scores_a_picture_as_the_same_as_itself() {
    let (Ok(python), Ok(model), Ok(picture)) = (
        std::env::var("INFERIX_TEST_SIM_PYTHON"),
        std::env::var("INFERIX_TEST_SIM_MODEL"),
        std::env::var("INFERIX_TEST_SIM_PICTURE"),
    ) else {
        panic!("set INFERIX_TEST_SIM_PYTHON, INFERIX_TEST_SIM_MODEL and INFERIX_TEST_SIM_PICTURE");
    };
    let mut config = media().similarity;
    config.python = Some(python.into());
    config.model = Some(model.into());
    let picture = Bytes::from(std::fs::read(picture).unwrap());
    let job = SimilarityJob {
        reference: picture.clone(),
        candidates: vec![picture],
    };

    let scorer = super::similarity_process::Dino::from_config(&config).unwrap();
    let scores = scorer.score(&job).await.unwrap();

    assert!(scores[0] > 0.999, "{scores:?}");
}
