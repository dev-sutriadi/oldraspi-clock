//! The alarm tone, generated here and played by aplay (alsa-utils).

use std::{
    io::Write,
    process::{Child, Command, Stdio},
    thread,
};

const RATE: u32 = 11025;

/// One second: four short beeps and a pause.
fn pattern() -> Vec<u8> {
    let mut out = Vec::with_capacity(RATE as usize * 2);
    for i in 0..RATE {
        let t = i as f32 / RATE as f32;
        let beep = t < 0.6 && (t % 0.15) < 0.1;
        let v = if beep {
            (t * 1760.0 * std::f32::consts::TAU).sin() * 16000.0
        } else {
            0.0
        };
        out.extend((v as i16).to_le_bytes());
    }
    out
}

pub struct Tone(Child);

impl Tone {
    pub fn start() -> Option<Tone> {
        let rate = RATE.to_string();
        let mut child = Command::new("aplay")
            .args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", &rate, "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut pipe = child.stdin.take()?;
        // aplay takes the data as fast as it plays; the thread ends when aplay is stopped.
        thread::spawn(move || {
            let data = pattern();
            while pipe.write_all(&data).is_ok() {}
        });
        Some(Tone(child))
    }

    /// False once aplay has given up, for example without a sound card.
    pub fn playing(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Tone {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
