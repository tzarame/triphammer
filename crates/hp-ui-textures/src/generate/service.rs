//! Talks to the image service the user chose. The requests go through the `curl` program (part of Windows 10 and of
//! every Linux), as the update check does, so no TLS library is needed.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use hp_app::settings::ImageService;
use image::RgbaImage;
use serde_json::{Value, json};

const MAX_REPLY: u64 = 64 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const TIMEOUT_SECS: u32 = 600;

#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub service: ImageService,
    pub url: String,
    pub key: String,
    pub model: String,
    pub workflow: Option<String>,
    pub prompt: String,
    pub size: u32,
    pub seed: u32,
    pub tileable: bool,
}

pub(crate) fn run(job: &Job, stop: &Arc<AtomicBool>) -> Result<RgbaImage, String> {
    let prompt = if job.tileable {
        format!("{}, seamless tileable texture, flat front view, even light, no shadows, no text", job.prompt)
    } else {
        job.prompt.clone()
    };
    let bytes = match job.service {
        ImageService::OpenAi => open_ai(job, &prompt, stop)?,
        ImageService::ComfyUi => comfy_ui(job, &prompt, stop)?,
    };
    let picture = decode(&bytes)?;
    Ok(if job.tileable { make_tileable(&picture) } else { picture })
}

/// A key is only sent over https, or to a service on this computer.
pub(crate) fn key_is_safe(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else { return url.starts_with("https://") };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = if authority.starts_with('[') {
        authority.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn base_url(job: &Job) -> Result<String, String> {
    let url = job.url.trim().trim_end_matches('/');
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("the address must start with http:// or https://".to_owned());
    }
    if !job.key.is_empty() && !key_is_safe(url) {
        return Err("the key is not sent over http:// to another computer: use https:// or clear the key".to_owned());
    }
    Ok(url.to_owned())
}

fn open_ai(job: &Job, prompt: &str, stop: &Arc<AtomicBool>) -> Result<Vec<u8>, String> {
    let url = format!("{}/images/generations", base_url(job)?);
    let mut body = json!({ "prompt": prompt, "n": 1, "size": format!("{0}x{0}", job.size) });
    if !job.model.trim().is_empty() {
        body["model"] = json!(job.model.trim());
    }
    let reply = parse(&fetch(&url, &job.key, Some(&body), stop)?)?;
    let first = &reply["data"][0];
    if let Some(data) = first["b64_json"].as_str() {
        return base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("bad picture data: {e}"));
    }
    match first["url"].as_str() {
        Some(link) if link.starts_with("https://") || key_is_safe(link) => fetch(link, "", None, stop),
        _ => Err(service_error(&reply)),
    }
}

fn comfy_ui(job: &Job, prompt: &str, stop: &Arc<AtomicBool>) -> Result<Vec<u8>, String> {
    let base = base_url(job)?;
    let mut graph = match &job.workflow {
        Some(text) => serde_json::from_str(text).map_err(|e| format!("the workflow file is not JSON: {e}"))?,
        None => default_workflow(job.model.trim(), job.size)?,
    };
    if !graph.as_object().is_some_and(|g| !g.is_empty() && g.values().all(|n| n["class_type"].is_string())) {
        return Err("the workflow was not saved for the API: use \"Export (API)\" in ComfyUI".to_owned());
    }
    if fill_workflow(&mut graph, prompt, job.seed) == 0 {
        return Err("the workflow has no %prompt% in a text field".to_owned());
    }
    let reply = parse(&fetch(&format!("{base}/prompt"), &job.key, Some(&json!({ "prompt": graph })), stop)?)?;
    let id = reply["prompt_id"].as_str().filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let Some(id) = id else { return Err(service_error(&reply)) };
    for _ in 0..TIMEOUT_SECS * 2 {
        let history = parse(&fetch(&format!("{base}/history/{id}"), &job.key, None, stop)?)?;
        let done = &history[id];
        if done["status"]["status_str"] == "error" {
            return Err(service_error(&done["status"]));
        }
        let picture = done["outputs"]
            .as_object()
            .and_then(|nodes| nodes.values().find_map(|n| n["images"].as_array().and_then(|i| i.first())));
        if let Some(p) = picture {
            let part = |k: &str| encode(p[k].as_str().unwrap_or(""));
            let query = format!("filename={}&subfolder={}&type={}", part("filename"), part("subfolder"), part("type"));
            return fetch(&format!("{base}/view?{query}"), &job.key, None, stop);
        }
        if done["status"]["completed"] == true {
            return Err("the workflow ended without a picture".to_owned());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("the service did not finish in time".to_owned())
}

fn default_workflow(model: &str, size: u32) -> Result<Value, String> {
    if model.is_empty() {
        return Err("write the checkpoint file name in Model, or choose a workflow file".to_owned());
    }
    Ok(json!({
        "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": model } },
        "2": { "class_type": "CLIPTextEncode", "inputs": { "text": "%prompt%", "clip": ["1", 1] } },
        "3": { "class_type": "CLIPTextEncode", "inputs": { "text": "text, watermark, blurry", "clip": ["1", 1] } },
        "4": { "class_type": "EmptyLatentImage", "inputs": { "width": size, "height": size, "batch_size": 1 } },
        "5": { "class_type": "KSampler", "inputs": {
            "model": ["1", 0], "positive": ["2", 0], "negative": ["3", 0], "latent_image": ["4", 0],
            "seed": 0, "steps": 25, "cfg": 7.0, "sampler_name": "euler", "scheduler": "normal", "denoise": 1.0
        } },
        "6": { "class_type": "VAEDecode", "inputs": { "samples": ["5", 0], "vae": ["1", 2] } },
        "7": { "class_type": "SaveImage", "inputs": { "images": ["6", 0], "filename_prefix": "triphammer" } }
    }))
}

/// Puts the prompt and the seed in; returns how many text fields took the prompt.
fn fill_workflow(graph: &mut Value, prompt: &str, seed: u32) -> usize {
    let mut filled = 0;
    let inputs = graph.as_object_mut().into_iter().flat_map(|g| g.values_mut());
    for (name, value) in inputs.filter_map(|n| n["inputs"].as_object_mut()).flatten() {
        if let Some(text) = value.as_str().filter(|t| t.contains("%prompt%")) {
            *value = json!(text.replace("%prompt%", prompt));
            filled += 1;
        } else if (name == "seed" || name == "noise_seed") && value.is_number() {
            *value = json!(seed);
        }
    }
    filled
}

fn encode(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
    text.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn parse(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| {
        let text: String = String::from_utf8_lossy(bytes).chars().take(200).collect();
        format!("unexpected answer: {text}")
    })
}

fn service_error(reply: &Value) -> String {
    let message = [&reply["error"]["message"], &reply["error"], &reply["message"], &reply["detail"]]
        .into_iter()
        .find_map(Value::as_str)
        .map_or_else(|| reply.to_string(), str::to_owned);
    message.chars().take(400).collect()
}

/// A value for curl's config file, which goes in through stdin: the key never shows up in the list of processes.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn fetch(url: &str, key: &str, body: Option<&Value>, stop: &Arc<AtomicBool>) -> Result<Vec<u8>, String> {
    let mut config = format!("url = {}\n", quoted(url));
    if !key.is_empty() {
        config.push_str(&format!("header = {}\n", quoted(&format!("Authorization: Bearer {key}"))));
    }
    if let Some(body) = body {
        config.push_str("header = \"Content-Type: application/json\"\n");
        config.push_str(&format!("data-raw = {}\n", quoted(&body.to_string())));
    }
    let mut cmd = Command::new("curl");
    // -q comes first: it keeps the user's own curl settings out.
    cmd.args(["-q", "-sS", "--proto", "=http,https", "--max-time", &TIMEOUT_SECS.to_string(), "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    let written = child.stdin.take().map(|mut pipe| pipe.write_all(config.as_bytes()));
    let Some(stdout) = child.stdout.take() else { return Err("curl: no output".to_owned()) };
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        stdout.take(MAX_REPLY + 1).read_to_end(&mut out).map(|_| out)
    });
    while !reader.is_finished() {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("stopped".to_owned());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let out = reader.join().map_err(|_| "curl: reading failed".to_owned())?.map_err(|e| format!("curl: {e}"))?;
    if out.len() as u64 > MAX_REPLY {
        let _ = child.kill();
        let _ = child.wait();
        return Err("the answer is too big".to_owned());
    }
    let mut complaint = String::new();
    if let Some(err) = child.stderr.take() {
        let _ = err.take(4096).read_to_string(&mut complaint);
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    if !ok || !matches!(written, Some(Ok(()))) {
        return Err(complaint.trim().trim_start_matches("curl: ").to_owned());
    }
    Ok(out)
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("not a picture: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    if reader.format().is_none() {
        return Err(match parse(bytes) {
            Ok(reply) => service_error(&reply),
            Err(e) => e,
        });
    }
    reader.decode().map(|p| p.to_rgba8()).map_err(|e| format!("not a picture: {e}"))
}

/// Near its border the picture fades into itself moved by half its size, so opposite borders meet without a seam.
pub(crate) fn make_tileable(picture: &RgbaImage) -> RgbaImage {
    let fade = |picture: &RgbaImage, along_x: bool| {
        let (w, h) = picture.dimensions();
        let side = if along_x { w } else { h };
        let band = (side as f32 / 6.0).max(1.0);
        RgbaImage::from_fn(w, h, |x, y| {
            let at = if along_x { x } else { y };
            let edge = at.min(side - 1 - at) as f32;
            let t = (edge / band).min(1.0);
            let keep = t * t * (3.0 - 2.0 * t);
            let far = (at + side / 2) % side;
            let (a, b) =
                (picture.get_pixel(x, y), if along_x { picture.get_pixel(far, y) } else { picture.get_pixel(x, far) });
            image::Rgba(std::array::from_fn(|i| {
                (f32::from(a[i]) * keep + f32::from(b[i]) * (1.0 - keep)).round() as u8
            }))
        })
    };
    if picture.width() == 0 || picture.height() == 0 {
        return picture.clone();
    }
    fade(&fade(picture, true), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    fn png(side: u32) -> Vec<u8> {
        let p = RgbaImage::from_fn(side, side, |x, y| {
            image::Rgba([(x * 255 / side) as u8, (y * 255 / side) as u8, 9, 255])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        p.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Answers each request with the next reply and gives back what it was asked.
    fn server(replies: Vec<Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for reply in replies {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let (mut head, mut length) = (String::new(), 0usize);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                asked.push(head + &String::from_utf8(body).unwrap());
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len())
                    .unwrap();
                socket.write_all(&reply).unwrap();
            }
            asked
        });
        (url, handle)
    }

    fn job(service: ImageService, url: String) -> Job {
        Job {
            service,
            url,
            key: "secret\"\\key".to_owned(),
            model: "m1".to_owned(),
            workflow: None,
            prompt: "old \"red\" brick\nwall \\ цегла".to_owned(),
            size: 64,
            seed: 77,
            tileable: false,
        }
    }

    #[test]
    fn open_ai_service() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(png(8));
        let (url, asked) = server(vec![json!({ "data": [{ "b64_json": b64 }] }).to_string().into_bytes()]);
        let job = job(ImageService::OpenAi, format!("{url}/v1/"));
        let picture = run(&job, &Arc::default()).unwrap();
        assert_eq!(picture.dimensions(), (8, 8));
        let asked = asked.join().unwrap().remove(0);
        assert!(asked.starts_with("POST /v1/images/generations "), "{asked}");
        assert!(asked.contains("Authorization: Bearer secret\"\\key\r\n"), "{asked}");
        let body: Value = serde_json::from_str(&asked[asked.find('{').unwrap()..]).unwrap();
        assert_eq!(body["prompt"], job.prompt.as_str());
        assert_eq!((&body["model"], &body["size"]), (&json!("m1"), &json!("64x64")));
    }

    #[test]
    fn comfy_ui_service() {
        let done = json!({ "a-1": { "status": { "completed": true },
            "outputs": { "7": { "images": [{ "filename": "tri hammer.png", "subfolder": "", "type": "output" }] } } } });
        let (url, asked) =
            server(vec![br#"{"prompt_id":"a-1"}"#.to_vec(), b"{}".to_vec(), done.to_string().into_bytes(), png(16)]);
        let picture = run(&job(ImageService::ComfyUi, url), &Arc::default()).unwrap();
        assert_eq!(picture.dimensions(), (16, 16));
        let asked = asked.join().unwrap();
        let body: Value = serde_json::from_str(&asked[0][asked[0].find('{').unwrap()..]).unwrap();
        assert_eq!(body["prompt"]["2"]["inputs"]["text"], "old \"red\" brick\nwall \\ цегла");
        assert_eq!(body["prompt"]["5"]["inputs"]["seed"], 77);
        assert!(asked[3].starts_with("GET /view?filename=tri%20hammer.png&subfolder=&type=output "), "{}", asked[3]);
    }

    #[test]
    fn errors_of_the_service_reach_the_user() {
        let (url, _asked) = server(vec![br#"{"error":{"message":"no credit left"}}"#.to_vec()]);
        assert_eq!(run(&job(ImageService::OpenAi, url), &Arc::default()).unwrap_err(), "no credit left");
        let mut own = job(ImageService::ComfyUi, "http://127.0.0.1:9".to_owned());
        own.workflow = Some(r#"{"nodes":[]}"#.to_owned());
        assert!(run(&own, &Arc::default()).unwrap_err().contains("Export (API)"));
        own.workflow = Some(r#"{"1":{"class_type":"X","inputs":{"text":"fixed"}}}"#.to_owned());
        assert!(run(&own, &Arc::default()).unwrap_err().contains("%prompt%"));
    }

    #[test]
    fn a_key_never_leaves_in_the_clear() {
        for safe in ["https://api.example.com/v1", "http://127.0.0.1:8188", "http://localhost", "http://[::1]:80/x"] {
            assert!(key_is_safe(safe), "{safe}");
        }
        for open in [
            "http://192.168.1.5:8188",
            "http://example.com",
            "http://localhost.evil.com",
            "http://127.0.0.1@evil.com",
            "ftp://x",
        ] {
            assert!(!key_is_safe(open), "{open}");
        }
        assert!(
            run(&job(ImageService::OpenAi, "http://example.com".to_owned()), &Arc::default())
                .unwrap_err()
                .contains("key")
        );
    }

    #[test]
    fn tileable_borders_meet() {
        let side = 96;
        let ramp = RgbaImage::from_fn(side, side, |x, y| image::Rgba([(x * 2) as u8, (y * 2) as u8, 0, 255]));
        let out = make_tileable(&ramp);
        assert_eq!(out.get_pixel(48, 48), ramp.get_pixel(48, 48), "the middle stays");
        for i in 0..side {
            let (l, r) = (out.get_pixel(0, i)[0], out.get_pixel(side - 1, i)[0]);
            let (t, b) = (out.get_pixel(i, 0)[1], out.get_pixel(i, side - 1)[1]);
            assert!(l.abs_diff(r) <= 4 && t.abs_diff(b) <= 4, "{i}: {l} {r} {t} {b}");
        }
    }
}
