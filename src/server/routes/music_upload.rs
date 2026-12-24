//! Reads a music request that came as a multipart form: its fields, and its audio files.

use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::Multipart;
use serde_json::{Map, Value};

use super::images::read_parts;
use crate::config::MediaConfig;
use crate::server::media::images::Rejected;
use crate::server::media::music::Engine;
use crate::server::media::music_loop::Pcm;
use crate::server::media::music_upload::decode;
use crate::server::media::video_convert::Ffmpeg;

/// The form fields that hold audio files, in the order the clips are used.
const CLIP_FIELDS: [&str; 2] = ["audio", "audio2"];
/// The form fields that are numbers in the JSON form of a request.
const NUMBERS: [&str; 10] = [
    "duration_seconds",
    "seed",
    "start",
    "end",
    "strength",
    "bpm",
    "temperature",
    "guidance",
    "bit_depth",
    "peak_dbfs",
];

/// The request's fields as the JSON they would have been, and its clips, decoded.
pub(super) async fn read_request(
    form: Result<Multipart, MultipartRejection>,
    media: &MediaConfig,
) -> Result<(Vec<u8>, Vec<Pcm>), Rejected> {
    if Engine::available(media).is_empty() {
        return Err(Rejected::NotConfigured);
    }
    let parts = read_parts(form).await.map_err(Rejected::Invalid)?;
    let (files, fields): (Vec<_>, Vec<_>) = parts
        .into_iter()
        .partition(|(name, _)| CLIP_FIELDS.contains(&name.as_str()));
    let fields = as_json(fields).map_err(Rejected::Invalid)?;
    let files = in_order(files).map_err(Rejected::Invalid)?;

    let mut clips = Vec::new();
    if !files.is_empty() {
        let ffmpeg = Ffmpeg::from_config(media).ok_or_else(|| {
            Rejected::Invalid(
                "working from an audio file needs ffmpeg, which is not set up on this server"
                    .into(),
            )
        })?;
        for file in files {
            clips.push(decode(&ffmpeg, file).await.map_err(Rejected::Invalid)?);
        }
    }
    Ok((fields, clips))
}

fn in_order(mut files: Vec<(String, Bytes)>) -> Result<Vec<Bytes>, String> {
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let names: Vec<_> = files.iter().map(|(name, _)| name.as_str()).collect();
    if !CLIP_FIELDS.starts_with(&names) {
        return Err("send one file in `audio`, and a second, if there is one, in `audio2`".into());
    }
    Ok(files.into_iter().map(|(_, file)| file).collect())
}

fn as_json(fields: Vec<(String, Bytes)>) -> Result<Vec<u8>, String> {
    let mut object = Map::new();
    for (name, content) in fields {
        let text = std::str::from_utf8(&content).map_err(|_| format!("`{name}` is not text"))?;
        let value = if NUMBERS.contains(&name.as_str()) {
            let number = text.trim().parse::<serde_json::Number>();
            Value::Number(number.map_err(|_| format!("`{name}` must be a number"))?)
        } else if name == "loop" {
            Value::Bool(match text.trim() {
                "true" => true,
                "false" => false,
                _ => return Err("`loop` must be true or false".into()),
            })
        } else {
            Value::String(text.to_string())
        };
        if object.insert(name.clone(), value).is_some() {
            return Err(format!("`{name}` was sent twice"));
        }
    }
    serde_json::to_vec(&object).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: &str) -> (String, Bytes) {
        (name.into(), Bytes::from(value.to_string()))
    }

    #[test]
    fn form_fields_become_the_json_request() {
        let json = as_json(vec![
            field("mode", "replace"),
            field("start", "10"),
            field("end", "20.5"),
            field("loop", "false"),
        ]);
        let value: Value = serde_json::from_slice(&json.unwrap()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"mode": "replace", "start": 10, "end": 20.5, "loop": false})
        );
    }

    #[test]
    fn a_number_field_has_to_be_a_number() {
        assert!(as_json(vec![field("start", "soon")]).is_err());
    }

    #[test]
    fn a_field_may_be_sent_once() {
        assert!(as_json(vec![field("mode", "extend"), field("mode", "merge")]).is_err());
    }

    #[test]
    fn the_first_clip_is_the_one_in_audio_whatever_order_they_arrive_in() {
        let files = in_order(vec![field("audio2", "b"), field("audio", "a")]).unwrap();
        assert_eq!(files, vec![Bytes::from("a"), Bytes::from("b")]);
        assert!(in_order(vec![field("audio2", "b")]).is_err());
        assert!(in_order(vec![field("audio", "a"), field("audio", "a")]).is_err());
    }
}
