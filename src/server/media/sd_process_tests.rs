use std::path::Path;

use super::sd_process::sd_server_command;

fn arguments(model_args: &[&str]) -> Vec<String> {
    let model_args: Vec<String> = model_args.iter().map(ToString::to_string).collect();
    let command = sd_server_command(
        Path::new("sd-server"),
        &model_args,
        7434,
        Path::new("out-dir"),
    );
    command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn sd_server_is_told_not_to_write_metadata_into_pictures_or_videos() {
    assert!(arguments(&[]).contains(&"--disable-image-metadata".to_string()));
}

#[test]
fn the_metadata_switch_stays_when_the_model_has_its_own_arguments() {
    let args = arguments(&["--diffusion-model", "m.gguf", "--vae", "v.safetensors"]);

    assert!(args.contains(&"--disable-image-metadata".to_string()));
    assert!(args.contains(&"m.gguf".to_string()));
}

#[test]
fn sd_server_listens_on_loopback_only_on_the_given_port() {
    let args = arguments(&[]);

    let at = args.iter().position(|a| a == "--listen-ip").expect("flag");
    assert_eq!(args[at + 1], "127.0.0.1");
    let at = args
        .iter()
        .position(|a| a == "--listen-port")
        .expect("flag");
    assert_eq!(args[at + 1], "7434");
}
