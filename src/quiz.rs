use std::{
    f64::consts::{PI, TAU},
    fs, io,
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Security::Cryptography::{
    BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};

pub struct Quiz {
    pub id: String,
    pub dir: PathBuf,
}
const SR: usize = 24_000;

fn random(buf: &mut [u8]) -> io::Result<()> {
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other("系统随机数生成失败"));
    }
    Ok(())
}

fn draw(n: u8) -> io::Result<u8> {
    let mut b = [0];
    loop {
        random(&mut b)?;
        if (b[0] as u16) < 256 / (n as u16) * (n as u16) {
            return Ok(b[0] % n);
        }
    }
}

fn wav(row: &[u8], sweep: bool) -> io::Result<Vec<u8>> {
    let count = SR * 15;
    let size = (2 * count) as u32;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for n in [16u32, 0x00010001, SR as u32, 2 * SR as u32, 0x00100002] {
        out.extend(n.to_le_bytes())
    }
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.resize(44 + 2 * count, 0);
    let slot = count / row.len();
    let len = if sweep { 26400 } else { 19200 };
    let mut noise = vec![0; 2 * len];
    for (j, &k) in row.iter().enumerate() {
        let hiss = !sweep && k == 2;
        if hiss {
            random(&mut noise)?
        }
        let mut phase = 0.0_f64;
        for i in 0..len {
            let t = i as f64 / (len - 1) as f64;
            let fade = i.min(len - 1 - i).min(480) as f64 / 480.;
            let gain = 0.5 - 0.5 * (PI * fade).cos();
            let val = if hiss {
                i16::from_le_bytes([noise[i * 2], noise[i * 2 + 1]]) as f64 / 32768. * 0.23
            } else {
                let (hz, amp) = if sweep {
                    let x = match k {
                        0 => t,
                        1 => 1. - t,
                        2 => 1. - (2. * t - 1.).abs(),
                        _ => (2. * t - 1.).abs(),
                    };
                    (350. * 4f64.powf(x), 0.32)
                } else if k == 0 {
                    (360., 0.38)
                } else {
                    (1080., 0.30)
                };
                let v = phase.sin() * amp;
                phase += TAU * hz / SR as f64;
                v
            };
            let pos = 44 + 2 * (j * slot + (slot - len) / 2 + i);
            out[pos..pos + 2]
                .copy_from_slice(&((gain * val * 32767.).round() as i16).to_le_bytes());
        }
    }
    Ok(out)
}

impl Quiz {
    pub fn prompt(&self) -> String {
        let audio = self.dir.join("audio");
        include_str!("prompt.txt")
            .replace("\r\n", "\n")
            .replace("{one}", &audio.join("01.wav").to_string_lossy())
            .replace("{two}", &audio.join("02.wav").to_string_lossy())
            .replace('\n', "\r\n")
    }
    pub fn generate(root: &Path) -> io::Result<Self> {
        let mut rows = [vec![0u8; 12], vec![0u8; 10]];
        for (i, row) in rows.iter_mut().enumerate() {
            for v in row {
                *v = draw(3 + i as u8)?
            }
        }
        fs::create_dir_all(root)?;
        let quiz = loop {
            let mut id = String::new();
            for _ in 0..6 {
                id.push(b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ"[draw(32)? as usize] as char)
            }
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            let dir = root.join(format!("{ms:013}-{id}"));
            match fs::create_dir(&dir) {
                Ok(()) => break Self { id, dir },
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let audio = quiz.dir.join("audio");
        fs::create_dir(&audio)?;
        for (i, row) in rows.iter().enumerate() {
            fs::write(audio.join(format!("0{}.wav", i + 1)), wav(row, i == 1)?)?;
        }
        fs::write(quiz.dir.join("prompt.txt"), quiz.prompt())?;
        let json = format!(r#"{{"id":"{}","rows":{:?}}}"#, quiz.id, rows);
        let html = include_str!("score.html").replace("__SET__", &json);
        fs::write(quiz.dir.join("score.html"), html)?;
        Ok(quiz)
    }
    pub fn latest(root: &Path) -> Option<Self> {
        let dir = fs::read_dir(root)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|dir| {
                let Some(s) = dir.file_name().and_then(|s| s.to_str()) else {
                    return false;
                };
                s.len() == 20
                    && s.is_ascii()
                    && s.as_bytes()[13] == b'-'
                    && s[..13].bytes().all(|v| v.is_ascii_digit())
                    && s[14..].bytes().all(|b| b.is_ascii_alphanumeric())
                    && ["audio/01.wav", "audio/02.wav", "score.html", "prompt.txt"]
                        .iter()
                        .all(|f| dir.join(f).is_file())
            })
            .max()?;
        let id = dir.file_name()?.to_str()?[14..].to_owned();
        Some(Self { id, dir })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm() {
        for sweep in [true, false] {
            let row = if sweep {
                vec![0, 1, 2, 3, 1, 2, 0, 2, 1, 3]
            } else {
                vec![0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2]
            };
            let w = wav(&row, sweep).unwrap();
            assert_eq!(w.len(), 720044);
            for slot in w[44..].chunks(720000 / row.len()) {
                assert!(slot[..8000].iter().all(|v| *v == 0));
                assert!(slot.iter().any(|v| *v != 0));
                assert!(slot[slot.len() - 8000..].iter().all(|v| *v == 0));
            }
        }
    }
    #[test]
    fn prompt_only_wavs() {
        let q = Quiz {
            id: "HIDDEN".into(),
            dir: PathBuf::from(r"C:\测试 路径"),
        };
        let p = q.prompt();
        assert_eq!(p.matches(".wav").count(), 2);
        assert!(p.contains(r"C:\测试 路径\audio\02.wav"));
        assert!(!p.contains("score.html") && !p.contains("HIDDEN"));
    }
}
