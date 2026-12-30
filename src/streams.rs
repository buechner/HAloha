//! Pictures from the web, and cameras that send one picture after the other (MJPEG).
//!
//! A stream only hands out a picture when the app has asked for the next one,
//! and never faster than the device can draw them. When nobody asks any more,
//! because another page is open, the connection ends by itself.

use crate::pictures::{self, Pixels, Request};
use anyhow::{Context, Result, anyhow, bail};
use std::io::{BufRead, BufReader, Read};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::error::TryRecvError;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

const MAX_BYTES: usize = 30 * 1024 * 1024;
/// For a picture that is not a stream.
const PATIENCE: Duration = Duration::from_secs(30);
/// At most five pictures a second.
const PACE: Duration = Duration::from_millis(200);
/// How many times longer than its work a stream rests.
const REST: u32 = 4;
/// Without a question for that long, nobody looks at a stream any more.
const UNUSED: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(1);

/// What `load` answers for a web page, which cannot be shown.
pub const PAGE: &str = "a web page";

#[cfg(not(target_os = "android"))]
fn roots() -> RootCerts {
    RootCerts::PlatformVerifier
}

#[cfg(target_os = "android")]
fn roots() -> RootCerts {
    crate::trust::certificates().iter().map(|c| ureq::tls::Certificate::from_der(c).to_owned()).collect::<Vec<_>>().into()
}

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(PATIENCE))
        // A camera may be silent while nothing changes.
        .timeout_per_read(Some(PATIENCE))
        .tls_config(TlsConfig::builder().root_certs(roots()).build())
        .build()
        .into()
});

/// Loads a picture and shows it. A stream goes on with each further request
/// for the same address. Blocks, so call it on a thread of its own.
pub fn load(address: &str, mut request: Request, mut next: UnboundedReceiver<Request>, show: impl Fn(Request, Result<Pixels>)) {
    let mut running = false;
    loop {
        let (kind, mut body) = match open(address) {
            Ok(answer) => answer,
            Err(error) => {
                drop(next);
                return show(request, Err(error));
            }
        };
        let Some(boundary) = boundary(&kind) else {
            let bytes = if is_page(&kind) { Err(anyhow!(PAGE)) } else { whole(&mut body) };
            let pixels = bytes.and_then(|b| pictures::decode(b, request.width, request.colors, request.fit.as_ref()));
            // From now on, another request needs another connection.
            drop(next);
            return show(request, pixels);
        };
        let mut frames = Frames { body: BufReader::with_capacity(64 * 1024, body), boundary };
        match follow(&mut frames, request, &mut next, &show) {
            Ended::Unused => return,
            Ended::Broken(waiting, shown) if shown || running => {
                // The camera ended the connection, so open another one.
                running = shown;
                if !shown {
                    drop(next);
                    return show(waiting, Err(anyhow!("the stream has ended")));
                }
                std::thread::sleep(AGAIN);
                request = waiting;
            }
            Ended::Broken(waiting, _) => {
                drop(next);
                return show(waiting, Err(anyhow!("the stream has no pictures")));
            }
        }
    }
}

enum Ended {
    /// Nobody waits for a picture.
    Unused,
    /// This request has no answer yet. Whether there were pictures before it.
    Broken(Request, bool),
}

fn follow(frames: &mut Frames<impl Read>, first: Request, next: &mut UnboundedReceiver<Request>, show: &impl Fn(Request, Result<Pixels>)) -> Ended {
    let mut waiting = Some(first);
    let mut asked = Instant::now();
    let mut due = asked;
    let mut shown = false;
    loop {
        // Pictures that nobody waits for are read, too. Otherwise they would arrive late.
        let frame = frames.next();
        if waiting.is_none() {
            waiting = match next.try_recv() {
                Ok(request) => Some(request),
                Err(TryRecvError::Disconnected) => return Ended::Unused,
                Err(TryRecvError::Empty) if frame.is_ok() && asked.elapsed() < UNUSED => None,
                Err(TryRecvError::Empty) => {
                    // The last chance: later requests open another connection.
                    next.close();
                    match next.try_recv() {
                        Ok(request) => return Ended::Broken(request, shown),
                        Err(_) => return Ended::Unused,
                    }
                }
            };
            if waiting.is_some() {
                asked = Instant::now();
            }
        }
        let Ok(frame) = frame else {
            return waiting.map_or(Ended::Unused, |request| Ended::Broken(request, shown));
        };
        let Some(request) = waiting.take_if(|_| Instant::now() >= due) else { continue };
        let start = Instant::now();
        match pictures::decode(frame, request.width, request.colors, request.fit.as_ref()) {
            Ok(mut pixels) => {
                pixels.live = true;
                shown = true;
                due = start + PACE.max(start.elapsed() * (REST + 1));
                asked = Instant::now();
                show(request, Ok(pixels));
            }
            // A damaged picture. The next one may be good.
            Err(_) => {
                due = start + PACE;
                if !shown && asked.elapsed() > PATIENCE {
                    return Ended::Broken(request, false);
                }
                waiting = Some(request);
            }
        }
    }
}

/// The content type, and the content.
fn open(address: &str) -> Result<(String, impl Read + use<>)> {
    // The address may contain a token, so it does not appear in messages.
    let response = AGENT.get(address).call().map_err(|error| match error {
        ureq::Error::StatusCode(code) => anyhow!("the server answered {code}"),
        _ => anyhow!("the server cannot be reached"),
    })?;
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    Ok((kind, response.into_body().into_reader()))
}

fn is_page(kind: &str) -> bool {
    let kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(kind.as_str(), "text/html" | "application/xhtml+xml" | "application/pdf")
}

/// What separates the pictures of a stream. Some cameras write its dashes here, too.
fn boundary(kind: &str) -> Option<String> {
    let mut parts = kind.split(';').map(str::trim);
    if !parts.next()?.eq_ignore_ascii_case("multipart/x-mixed-replace") {
        return None;
    }
    let name = parts.find_map(|p| p.split_once('=').filter(|(key, _)| key.trim().eq_ignore_ascii_case("boundary")));
    Some(name.map_or("", |(_, name)| name.trim().trim_matches('"').trim_start_matches('-')).to_string())
}

fn whole(body: &mut impl Read) -> Result<Vec<u8>> {
    let start = Instant::now();
    let mut bytes = vec![];
    let mut part = vec![0; 64 * 1024];
    loop {
        let length = body.read(&mut part).context("the image is incomplete")?;
        if length == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&part[..length]);
        if bytes.len() > MAX_BYTES || start.elapsed() > PATIENCE {
            bail!("the image is too large or takes too long");
        }
    }
}

struct Frames<R> {
    body: BufReader<R>,
    boundary: String,
}

impl<R: Read> Frames<R> {
    fn line(&mut self) -> Result<String> {
        let mut line = vec![];
        (&mut self.body).take(8192).read_until(b'\n', &mut line)?;
        if line.last() != Some(&b'\n') {
            bail!("the stream has ended");
        }
        Ok(String::from_utf8_lossy(&line).trim().to_string())
    }

    /// The next picture, without what surrounds it.
    fn next(&mut self) -> Result<Vec<u8>> {
        let mut length = None;
        let mut headers = false;
        // Between two pictures there are empty lines, the boundary, and headers up to an empty line.
        loop {
            let line = self.line()?;
            if let Some((name, value)) = line.split_once(':') {
                headers = true;
                if name.trim().eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().ok();
                }
            } else if line.is_empty() && headers {
                break;
            }
        }
        match length {
            Some(length) if length > MAX_BYTES => bail!("the image is too large"),
            Some(length) => {
                let mut bytes = vec![];
                (&mut self.body).take(length as u64).read_to_end(&mut bytes)?;
                if bytes.len() < length { bail!("the stream has ended") } else { Ok(bytes) }
            }
            None => self.until_boundary(),
        }
    }

    fn until_boundary(&mut self) -> Result<Vec<u8>> {
        let end = format!("--{}", self.boundary).into_bytes();
        let mut bytes = vec![];
        loop {
            let start = bytes.len();
            let read = (&mut self.body).take(MAX_BYTES as u64).read_until(b'\n', &mut bytes)?;
            if read == 0 {
                bail!("the stream has ended");
            }
            // The boundary has a line of its own.
            let line = &bytes[start..];
            if line.starts_with(&end) || (line.starts_with(b"--") && line[2..].starts_with(&end)) {
                bytes.truncate(start);
                return Ok(bytes);
            }
            if bytes.len() > MAX_BYTES {
                bail!("the image is too large");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn frames(kind: &str, body: &[u8]) -> Vec<Vec<u8>> {
        let mut frames = Frames { body: BufReader::with_capacity(7, body), boundary: boundary(kind).unwrap() };
        std::iter::from_fn(|| frames.next().ok()).collect()
    }

    #[test]
    fn knows_what_an_address_leads_to() {
        assert!(is_page("text/html; charset=utf-8") && is_page("Application/PDF") && !is_page("image/png") && !is_page(""));
        assert_eq!(boundary("multipart/x-mixed-replace;boundary=--frame").as_deref(), Some("frame"));
        assert_eq!(boundary("Multipart/X-Mixed-Replace; charset=x; Boundary=\"a=b\"").as_deref(), Some("a=b"));
        assert_eq!(boundary("multipart/x-mixed-replace").as_deref(), Some(""));
        assert_eq!(boundary("image/jpeg"), None);
    }

    #[test]
    fn finds_the_pictures_of_a_stream() {
        // Home Assistant names the length.
        let known = b"--frame\r\nContent-Type: image/jpeg\r\nContent-Length: 9\r\n\r\nab\n--fr\r\n\r\n--frame\r\nContent-Type: image/jpeg\r\nContent-Length: 3\r\n\r\nxyz\r\n--fra";
        assert_eq!(frames("multipart/x-mixed-replace; boundary=frame", known), [b"ab\n--fr\r\n".to_vec(), b"xyz".to_vec()]);
        // Others do not, and their pictures may contain anything.
        let unknown = b"\r\n--frame\r\nContent-Type: image/jpeg\r\n\r\na\n--b\n\r\n--frame\r\nContent-Type: image/jpeg\r\n\r\n\n\nc\r\n--frame\r\nContent-Type: image/jpeg\r\n\r\nrest";
        for kind in ["multipart/x-mixed-replace; boundary=frame", "multipart/x-mixed-replace; boundary=--frame"] {
            assert_eq!(frames(kind, unknown), [b"a\n--b\n\r\n".to_vec(), b"\n\nc\r\n".to_vec()], "{kind}");
        }
        assert!(frames("multipart/x-mixed-replace; boundary=a", b"--a\r\nContent-Length: 99999999999\r\n\r\nabc").is_empty());
    }

    fn png(width: u32) -> Vec<u8> {
        let mut png = std::io::Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(width, 10).write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn a_stream_waits_for_questions() {
        let request = Request { key: "a".into(), source: "a".into(), width: 10, every: 0, colors: false, fit: None };
        let part = |bytes: Vec<u8>| [format!("--f\r\nContent-Length: {}\r\n\r\n", bytes.len()).into_bytes(), bytes].concat();
        let stream = [part(png(20)), part(b"damaged".to_vec()), part(png(30)), part(png(40))].concat();
        let shown = std::cell::RefCell::new(vec![]);
        let run = |next: &mut UnboundedReceiver<Request>, show: &dyn Fn()| {
            let mut frames = Frames { body: BufReader::new(stream.as_slice()), boundary: "f".into() };
            follow(&mut frames, request.clone(), next, &|_, pixels: Result<Pixels>| {
                let pixels = pixels.unwrap();
                assert!(pixels.live);
                shown.borrow_mut().push(pixels.natural);
                show();
            })
        };
        // Nobody asks again, although the page is still open.
        let (ask, mut next) = unbounded_channel();
        assert!(matches!(run(&mut next, &|| {}), Ended::Unused));
        assert_eq!(shown.take(), [20]);
        assert!(ask.send(request.clone()).is_err(), "it has to open another connection");
        // The next question gets no answer, as all pictures arrived within the pause.
        let (ask, mut next) = unbounded_channel();
        let again = || ask.send(request.clone()).unwrap();
        assert!(matches!(run(&mut next, &again), Ended::Broken(_, true)));
        assert_eq!(shown.take(), [20]);
    }
}
