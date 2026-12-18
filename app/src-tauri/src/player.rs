//! Desktop Focus player: plays music files and coloured noise natively.
//!
//! WebKitGTK's Web Audio (GStreamer under the webview) drops out under load,
//! so on Linux the sound doesn't go through the webview at all. A dedicated
//! thread owns the output stream; commands reach it over a channel.

use std::fs::File;
use std::io::BufReader;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use tauri::{AppHandle, Emitter};

type Reply = Sender<Result<(), String>>;

enum Cmd {
    Track(String, Reply),
    Noise(String, Reply),
    Pause,
    Resume,
    Stop,
}

/// How often to check whether the track playing has ended.
const POLL: Duration = Duration::from_millis(250);
const STOPPED: &str = "audio output stopped";

pub struct Player(Mutex<Option<Sender<Cmd>>>);

impl Player {
    pub fn new() -> Self {
        Player(Mutex::new(None))
    }

    /// Hand `cmd` to the audio thread, starting it if needed (first use, or
    /// it died on a broken file).
    fn send(&self, app: &AppHandle, cmd: Cmd) -> Result<(), String> {
        let mut tx = self.0.lock().map_err(|e| e.to_string())?;
        let cmd = match tx.as_ref() {
            Some(t) => match t.send(cmd) {
                Ok(()) => return Ok(()),
                Err(e) => e.0,
            },
            None => cmd,
        };
        tx.insert(spawn(app.clone())).send(cmd).map_err(|_| STOPPED.to_string())
    }

    /// Play a music file from the start. Fails if it can't be decoded.
    pub fn track(&self, app: &AppHandle, path: String) -> Result<(), String> {
        let (reply, result) = channel();
        self.send(app, Cmd::Track(path, reply))?;
        result.recv().map_err(|_| STOPPED.to_string())?
    }

    /// Play endless noise: "brown", "pink" or "white".
    pub fn noise(&self, app: &AppHandle, kind: String) -> Result<(), String> {
        let (reply, result) = channel();
        self.send(app, Cmd::Noise(kind, reply))?;
        result.recv().map_err(|_| STOPPED.to_string())?
    }

    /// "pause", "resume" or "stop".
    pub fn control(&self, app: &AppHandle, action: &str) -> Result<(), String> {
        let cmd = match action {
            "pause" => Cmd::Pause,
            "resume" => Cmd::Resume,
            "stop" => Cmd::Stop,
            other => return Err(format!("unknown player action {other:?}")),
        };
        self.send(app, cmd)
    }
}

type Output = (OutputStream, OutputStreamHandle);

fn spawn(app: AppHandle) -> Sender<Cmd> {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(app, rx));
    tx
}

fn run(app: AppHandle, rx: Receiver<Cmd>) {
    // Opened when something plays and closed on stop, so the app holds no
    // audio device otherwise.
    let mut out: Option<Output> = None;
    // The sink playing, and the music file in it (None for noise).
    let mut current: Option<(Sink, Option<String>)> = None;
    loop {
        // Only a music file that is playing can end by itself; sleep until
        // the next command the rest of the time.
        let ends = current.as_ref().is_some_and(|(sink, path)| path.is_some() && !sink.is_paused());
        let cmd = if ends {
            match rx.recv_timeout(POLL) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        match cmd {
            Some(Cmd::Track(path, reply)) => {
                current = None;
                let _ = reply.send(start_track(&mut out, &path).map(|sink| current = Some((sink, Some(path)))));
            }
            Some(Cmd::Noise(kind, reply)) => {
                current = None;
                let _ = reply.send(start(&mut out, Noise::new(&kind)).map(|sink| current = Some((sink, None))));
            }
            Some(Cmd::Pause) => {
                if let Some((sink, _)) = &current {
                    sink.pause();
                }
            }
            Some(Cmd::Resume) => {
                if let Some((sink, _)) = &current {
                    sink.play();
                }
            }
            Some(Cmd::Stop) => {
                current = None;
                out = None;
            }
            None => {}
        }
        // A track that played to its end: tell the UI to pick the next.
        if current.as_ref().is_some_and(|(sink, path)| path.is_some() && sink.empty()) {
            if let Some((_, Some(path))) = current.take() {
                let _ = app.emit("player-ended", path);
            }
        }
    }
}

fn start_track(out: &mut Option<Output>, path: &str) -> Result<Sink, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let track = Decoder::new(BufReader::new(file)).map_err(|e| format!("{path}: {e}"))?;
    start(out, track.convert_samples::<f32>())
}

fn start(out: &mut Option<Output>, sound: impl Source<Item = f32> + Send + 'static) -> Result<Sink, String> {
    let sink = Sink::try_new(open(out)?).map_err(|e| e.to_string())?;
    sink.append(sound);
    Ok(sink)
}

fn open(out: &mut Option<Output>) -> Result<&OutputStreamHandle, String> {
    if out.is_none() {
        // Prefer PipeWire (or Pulse) by name: ALSA's "default" can be
        // overridden (e.g. ~/.asoundrc) to a raw card, which bypasses the
        // system's chosen output, like Bluetooth earphones.
        use rodio::cpal::traits::{DeviceTrait, HostTrait};
        let host = rodio::cpal::default_host();
        let named = |want: &str| {
            host.output_devices().ok()?.find(|d| d.name().is_ok_and(|n| n == want))
        };
        let stream = named("pipewire")
            .or_else(|| named("pulse"))
            .and_then(|d| OutputStream::try_from_device(&d).ok());
        *out = Some(match stream {
            Some(s) => s,
            None => OutputStream::try_default().map_err(|e| format!("no audio output: {e}"))?,
        });
    }
    Ok(&out.as_ref().unwrap().1)
}

/// Endless brown, pink or white noise, stereo, generated on the fly.
struct Noise {
    kind: u8,
    rng: u64,
    ch: usize,
    /// Per channel: brown's running value, or pink's filter state.
    state: [[f32; 7]; 2],
}

impl Noise {
    fn new(kind: &str) -> Self {
        let kind = match kind {
            "pink" => 1,
            "white" => 2,
            _ => 0,
        };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        Noise { kind, rng: seed, ch: 0, state: [[0.0; 7]; 2] }
    }

    /// Uniform in [-1, 1) (xorshift64*).
    fn white(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let x = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        x as f32 / (1u64 << 23) as f32 - 1.0
    }
}

impl Iterator for Noise {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let w = self.white();
        let ch = self.ch;
        self.ch ^= 1;
        let s = &mut self.state[ch];
        let v = match self.kind {
            // Brown: integrated white noise (deep, like a waterfall).
            0 => {
                s[0] = (s[0] + 0.02 * w) / 1.02;
                s[0] * 2.5
            }
            // Pink: Paul Kellet's filter (softer, like rain).
            1 => {
                s[0] = 0.99886 * s[0] + w * 0.0555179;
                s[1] = 0.99332 * s[1] + w * 0.0750759;
                s[2] = 0.969 * s[2] + w * 0.153852;
                s[3] = 0.8665 * s[3] + w * 0.3104856;
                s[4] = 0.55 * s[4] + w * 0.5329522;
                s[5] = -0.7616 * s[5] - w * 0.016898;
                let p = s[0] + s[1] + s[2] + s[3] + s[4] + s[5] + s[6] + w * 0.5362;
                s[6] = w * 0.115926;
                p * 0.05
            }
            _ => w * 0.25,
        };
        Some(v.clamp(-1.0, 1.0))
    }
}

impl Source for Noise {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_audible_and_never_clips() {
        for kind in ["brown", "pink", "white"] {
            let v: Vec<f32> = Noise::new(kind).take(480_000).collect();
            let clipped = v.iter().filter(|x| x.abs() >= 1.0).count();
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            assert_eq!(clipped, 0, "{kind} clips");
            assert!((0.02..0.5).contains(&rms), "{kind} level {rms}");
        }
    }
}
