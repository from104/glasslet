//! The three built-in sounds (CLOCK-DESIGN §8), made in code as a short WAV
//! and played by the system's player. No audio library in the binary: the
//! output device is opened only while it rings and let go right after, so
//! the app never keeps the sound server awake.
//!
//! The sound grows louder over the first half minute. A scratch run (tests,
//! headless checks) is silent unless `GLASSLET_CLOCK_SOUND=1`.

use glasslet_num::{to_f32, to_int};
use std::path::{Path, PathBuf};
use std::process::Child;

pub struct Player {
    child: Option<Child>,
    file: Option<PathBuf>,
    /// The loop counter: each round of the loop is a little louder.
    round: u32,
    pub silent: bool,
}

impl Player {
    pub fn new(silent: bool) -> Player {
        Player {
            child: None,
            file: None,
            round: 0,
            silent,
        }
    }

    /// Start ringing `name` at `volume` (0–100); keeps ringing until stop.
    pub fn start(&mut self, dir: &Path, name: &str, volume: u8) {
        self.halt(false);
        self.round = 0;
        if self.silent {
            return;
        }
        let f = dir.join(format!("ring-{name}.wav"));
        let _ = std::fs::create_dir_all(dir);
        if std::fs::write(&f, wav(name, volume)).is_ok() {
            self.file = Some(f);
            self.play();
        }
    }

    /// Call often: plays the next round when one ended.
    pub fn tick(&mut self) {
        // Android's player loops and grows louder by itself.
        if cfg!(target_os = "android") || self.file.is_none() {
            return;
        }
        let done = match self.child.as_mut() {
            Some(c) => c.try_wait().ok().flatten().is_some(),
            None => true,
        };
        if done {
            self.round += 1;
            self.play();
        }
    }

    fn play(&mut self) {
        let Some(f) = self.file.clone() else { return };
        // Grows over the first rounds (each about 3 s).
        let gain = (0.35 + 0.65 * (to_f32(self.round) / 8.0)).min(1.0);
        #[cfg(target_os = "android")]
        {
            let _ = gain;
            glasslet_mobile_shell::java::play_sound(&f.to_string_lossy(), true);
        }
        #[cfg(not(target_os = "android"))]
        {
            self.child = spawn(&f, gain);
        }
    }

    pub fn ringing(&self) -> bool {
        self.file.is_some()
    }

    pub fn stop(&mut self) {
        self.halt(true);
    }

    /// `done`: the ringing ends (on a phone its alarm notice goes too).
    fn halt(&mut self, done: bool) {
        let _ = done;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        #[cfg(target_os = "android")]
        glasslet_mobile_shell::java::stop_sound(done);
        self.file = None;
    }

    /// Play `name` once (the settings' "Try").
    pub fn preview(&mut self, dir: &Path, name: &str, volume: u8) {
        self.halt(false);
        if self.silent {
            return;
        }
        let f = dir.join(format!("try-{name}.wav"));
        let _ = std::fs::create_dir_all(dir);
        if std::fs::write(&f, wav(name, volume)).is_ok() {
            #[cfg(target_os = "android")]
            glasslet_mobile_shell::java::play_sound(&f.to_string_lossy(), false);
            #[cfg(not(target_os = "android"))]
            {
                self.child = spawn(&f, 1.0);
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn spawn(f: &Path, gain: f32) -> Option<Child> {
    use std::process::{Command, Stdio};
    // PipeWire, then PulseAudio, then ALSA.
    let vol = to_int::<u32>(gain * 65536.0).to_string();
    let tries: [(&str, Vec<String>); 3] = [
        (
            "pw-play",
            vec![
                "--volume".into(),
                format!("{gain:.2}"),
                f.display().to_string(),
            ],
        ),
        (
            "paplay",
            vec!["--volume".into(), vol, f.display().to_string()],
        ),
        ("aplay", vec!["-q".into(), f.display().to_string()]),
    ];
    tries.iter().find_map(|(cmd, args)| {
        Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

#[cfg(windows)]
fn spawn(f: &Path, _gain: f32) -> Option<Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "(New-Object Media.SoundPlayer '{}').PlaySync()",
        f.display().to_string().replace('\'', "''")
    );
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()
}

#[cfg(not(any(windows, target_os = "android", all(unix, not(target_os = "macos")))))]
fn spawn(f: &Path, _gain: f32) -> Option<Child> {
    std::process::Command::new("afplay").arg(f).spawn().ok()
}

/// About three seconds of the named sound, 16-bit mono 22 050 Hz.
pub fn wav(name: &str, volume: u8) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let amp = f32::from(volume.min(100)) / 100.0 * 0.6;
    // (start s, length s, frequency Hz) notes.
    let notes: &[(f32, f32, f32)] = match name {
        // Two bell strikes, a fifth apart.
        "chime" => &[(0.0, 1.2, 880.0), (0.6, 1.6, 1318.5), (1.7, 1.2, 880.0)],
        // Short beeps.
        "beep" => &[
            (0.0, 0.12, 1760.0),
            (0.25, 0.12, 1760.0),
            (0.5, 0.12, 1760.0),
            (0.75, 0.12, 1760.0),
            (1.6, 0.12, 1760.0),
            (1.85, 0.12, 1760.0),
            (2.1, 0.12, 1760.0),
            (2.35, 0.12, 1760.0),
        ],
        // Glass: a bright ping with a soft overtone.
        _ => &[
            (0.0, 1.0, 1567.98),
            (0.18, 1.0, 2093.0),
            (1.4, 1.0, 1567.98),
            (1.58, 1.0, 2093.0),
        ],
    };
    let total = 3.0f32;
    let n = to_int::<usize>(total * to_f32(RATE));
    let mut samples = vec![0f32; n];
    for &(start, len, freq) in notes {
        let s0 = to_int::<usize>(start * to_f32(RATE));
        let count = to_int::<usize>(len * to_f32(RATE));
        for i in 0..count {
            let k = s0 + i;
            if k >= n {
                break;
            }
            let t = to_f32(i) / to_f32(RATE);
            // A quick attack and a bell's decay.
            let env = (t / 0.004).min(1.0) * (-t * if name == "beep" { 2.0 } else { 4.0 }).exp();
            let tone = (t * freq * std::f32::consts::TAU).sin()
                + 0.3 * (t * freq * 2.0 * std::f32::consts::TAU).sin();
            samples[k] += tone * env * 0.5;
        }
    }
    let mut out = Vec::with_capacity(44 + n * 2);
    let data_len = to_int::<u32>(n * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s * amp).clamp(-1.0, 1.0);
        out.extend_from_slice(&to_int::<i16>(v * 32_000.0).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav_header_is_valid() {
        for name in ["glass", "chime", "beep"] {
            let w = super::wav(name, 80);
            assert_eq!(&w[0..4], b"RIFF");
            assert_eq!(
                u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize,
                w.len() - 44
            );
        }
    }
}
