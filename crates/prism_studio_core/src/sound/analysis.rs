//! What a sound file looks and measures like: decoded samples (WAV and OGG), the peaks of a waveform, a spectrogram and the
//! loudness the way the mix console measures it (BS.1770 K-weighting, gated). Pure Rust; the pictures are `previews::Thumb`s.

use std::f32::consts::PI;
use std::path::Path;
use std::sync::Arc;

use crate::thumbs::Thumb;

/// A sound file read into memory: the samples of each channel.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Decoded {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }

    /// The channels averaged into one.
    pub fn mono(&self) -> Vec<f32> {
        let n = self.channels.len().max(1) as f32;
        (0..self.frames())
            .map(|i| self.channels.iter().map(|c| c[i]).sum::<f32>() / n)
            .collect()
    }
}

const MAX_BYTES: u64 = 96 * 1024 * 1024;

/// A `.wav` or `.ogg` file. PCM 8/16/24/32, float 32 and Vorbis; anything else says so.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let len = std::fs::metadata(path)
        .map_err(|e| format!("cannot read the file: {e}"))?
        .len();
    if len > MAX_BYTES {
        return Err(format!("too large to analyse ({} MB)", len / (1024 * 1024)));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read the file: {e}"))?;
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("wav") => decode_wav(&bytes),
        Some("ogg") => decode_ogg(&bytes),
        other => Err(format!("no analysis for .{} files", other.unwrap_or("?"))),
    }
}

pub fn decode_wav(b: &[u8]) -> Result<Decoded, String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a RIFF WAVE file".into());
    }
    let (mut fmt, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let body = at + 8..(at + 8 + len).min(b.len());
        match id {
            b"fmt " if body.len() >= 16 => {
                let f = &b[body.clone()];
                let mut tag = u16::from_le_bytes([f[0], f[1]]);
                let ch = u16::from_le_bytes([f[2], f[3]]) as usize;
                let rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
                let bits = u16::from_le_bytes([f[14], f[15]]) as usize;
                if tag == 0xFFFE && f.len() >= 26 {
                    tag = u16::from_le_bytes([f[24], f[25]]);
                }
                fmt = Some((tag, ch.max(1), rate.max(1), bits));
            }
            b"data" => data = Some(body.clone()),
            _ => {}
        }
        at = at + 8 + len + (len & 1);
    }
    let (Some((tag, ch, rate, bits)), Some(data)) = (fmt, data) else {
        return Err("the file has no samples".into());
    };
    let bytes = &b[data];
    let width = bits / 8;
    if width == 0 || !(tag == 1 || tag == 3) || (tag == 3 && width != 4) {
        return Err(format!(
            "format {tag} with {bits} bits is not one the analysis reads"
        ));
    }
    let frames = bytes.len() / (width * ch);
    if frames == 0 {
        return Err("the file has no samples".into());
    }
    let sample = |i: usize| -> f32 {
        let o = i * width;
        match (tag, width) {
            (1, 1) => (bytes[o] as f32 - 128.0) / 128.0,
            (1, 2) => i16::from_le_bytes([bytes[o], bytes[o + 1]]) as f32 / 32768.0,
            (1, 3) => {
                (i32::from_le_bytes([0, bytes[o], bytes[o + 1], bytes[o + 2]]) >> 8) as f32
                    / 8_388_608.0
            }
            (1, 4) => {
                i32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as f32
                    / 2_147_483_648.0
            }
            _ => f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]),
        }
    };
    let channels = (0..ch)
        .map(|c| (0..frames).map(|f| sample(f * ch + c)).collect())
        .collect();
    Ok(Decoded { rate, channels })
}

pub fn decode_ogg(bytes: &[u8]) -> Result<Decoded, String> {
    use symphonia::core::audio::{Audio, GenericAudioBufferRef};
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    use symphonia::core::meta::MetadataOptions;
    let source = std::io::Cursor::new(bytes.to_vec());
    let stream = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension("ogg");
    let mut reader = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or("the file has no audio track")?;
    let id = track.id;
    let params = match &track.codec_params {
        Some(symphonia::core::codecs::CodecParameters::Audio(p)) => p.clone(),
        _ => return Err("the file has no audio track".into()),
    };
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let rate = params.sample_rate.unwrap_or(48_000);
    let mut channels: Vec<Vec<f32>> = Vec::new();
    while let Ok(Some(packet)) = reader.next_packet() {
        if packet.track_id != id {
            continue;
        }
        if let Ok(GenericAudioBufferRef::F32(buffer)) = decoder.decode(&packet) {
            for (c, plane) in buffer.iter_planes().enumerate() {
                if channels.len() <= c {
                    channels.push(Vec::new());
                }
                channels[c].extend_from_slice(plane);
            }
        }
    }
    if channels.is_empty() || channels[0].is_empty() {
        return Err("the file has no samples".into());
    }
    Ok(Decoded { rate, channels })
}

/// A 16-bit PCM WAV of `channels` interleaved samples at `rate` (what the recorder writes).
pub fn wav_bytes(interleaved: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let data: Vec<u8> = interleaved
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes())
        .collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * channels as u32 * 2).to_le_bytes());
    b.extend((channels * 2).to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    b
}

/// The loudest sample in each of `columns` equal slices (0..1).
pub fn peaks(samples: &[f32], columns: usize) -> Vec<f32> {
    let cols = columns.max(1);
    let n = samples.len();
    (0..cols)
        .map(|c| {
            let from = c * n / cols;
            let to = (((c + 1) * n) / cols).max(from + 1).min(n);
            samples[from.min(n.saturating_sub(1))..to]
                .iter()
                .fold(0.0f32, |m, s| m.max(s.abs()))
        })
        .collect()
}

// ---- spectrogram ---------------------------------------------------------------------------------

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// `columns` × `rows` of level 0..1: time to the right, low pitches at the bottom (row 0 is the lowest), the frequencies on a log scale
/// between 40 Hz and the highest the file has, the level over 80 dB of range.
pub fn spectrogram(mono: &[f32], rate: u32, columns: usize, rows: usize) -> Vec<f32> {
    const N: usize = 1024;
    let (columns, rows) = (columns.max(1), rows.max(1));
    let nyquist = rate as f32 / 2.0;
    let (lo, hi) = (40.0f32, nyquist.min(16_000.0));
    let window: Vec<f32> = (0..N)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos())
        .collect();
    let mut out = vec![0.0f32; columns * rows];
    let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
    for c in 0..columns {
        let centre = (c * 2 + 1) * mono.len() / (columns * 2);
        let from = centre as isize - (N / 2) as isize;
        for i in 0..N {
            let at = from + i as isize;
            re[i] = if at >= 0 && (at as usize) < mono.len() {
                mono[at as usize] * window[i]
            } else {
                0.0
            };
            im[i] = 0.0;
        }
        fft(&mut re, &mut im);
        for r in 0..rows {
            let f0 = lo * (hi / lo).powf(r as f32 / rows as f32);
            let f1 = lo * (hi / lo).powf((r + 1) as f32 / rows as f32);
            let b0 = ((f0 / nyquist * (N / 2) as f32) as usize).min(N / 2 - 1);
            let b1 = ((f1 / nyquist * (N / 2) as f32).ceil() as usize).clamp(b0 + 1, N / 2);
            let power = (b0..b1)
                .map(|b| re[b] * re[b] + im[b] * im[b])
                .fold(0.0f32, f32::max);
            // a full-scale sine is N/4 in magnitude with this window
            let db = 10.0 * (power / ((N as f32 / 4.0).powi(2))).max(1e-12).log10();
            out[c * rows + r] = ((db + 80.0) / 80.0).clamp(0.0, 1.0);
        }
    }
    out
}

fn heat(t: f32) -> [u8; 3] {
    // black → blue → magenta → orange → light
    let stops: [(f32, [f32; 3]); 5] = [
        (0.0, [8.0, 10.0, 24.0]),
        (0.3, [40.0, 50.0, 150.0]),
        (0.55, [160.0, 50.0, 150.0]),
        (0.8, [250.0, 150.0, 40.0]),
        (1.0, [255.0, 245.0, 200.0]),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        if t <= w[1].0 {
            let k = (t - w[0].0) / (w[1].0 - w[0].0);
            return [0, 1, 2].map(|i| (w[0].1[i] + (w[1].1[i] - w[0].1[i]) * k) as u8);
        }
    }
    [255, 245, 200]
}

/// The spectrogram as a picture, `w` × `h`.
pub fn spectrogram_image(mono: &[f32], rate: u32, w: u32, h: u32) -> Thumb {
    let grid = spectrogram(mono, rate, w as usize, h as usize);
    let mut px = vec![255u8; (w * h * 4) as usize];
    for x in 0..w {
        for y in 0..h {
            let level = grid[x as usize * h as usize + (h - 1 - y) as usize];
            let o = ((y * w + x) * 4) as usize;
            let c = heat(level);
            px[o..o + 3].copy_from_slice(&c);
        }
    }
    Thumb {
        width: w,
        height: h,
        rgba: Arc::new(px),
    }
}

/// The picture of a sound: its waveform over its spectrogram (`w` × `h`).
pub fn picture(d: &Decoded, w: u32, h: u32) -> Thumb {
    let mono = d.mono();
    let wave_h = h / 2;
    let wave = crate::previews::waveform_image(&peaks(&mono, w as usize), w, wave_h);
    let spec = spectrogram_image(&mono, d.rate, w, h - wave_h);
    let mut rgba = (*wave.rgba).clone();
    rgba.extend_from_slice(&spec.rgba);
    Thumb {
        width: w,
        height: h,
        rgba: Arc::new(rgba),
    }
}

// ---- loudness ------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    fn run(&self, x: &[f64]) -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        x.iter()
            .map(|&s| {
                let x0 = s;
                let y0 = self.b[0] * x0 + self.b[1] * x1 + self.b[2] * x2
                    - self.a[0] * y1
                    - self.a[1] * y2;
                (x2, x1, y2, y1) = (x1, x0, y1, y0);
                y0
            })
            .collect()
    }
}

/// The two filters of BS.1770 (the head's shelf, then the high-pass), for any sample rate.
fn k_weighting(rate: f64) -> [Biquad; 2] {
    let shelf = {
        let (f0, gain, q) = (
            1681.974450955533f64,
            3.999843853973347f64,
            0.7071752369554196f64,
        );
        let k = (PI as f64 * f0 / rate).tan();
        let vh = 10f64.powf(gain / 20.0);
        let vb = vh.powf(0.499666774155);
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b: [
                (vh + vb * k / q + k * k) / a0,
                2.0 * (k * k - vh) / a0,
                (vh - vb * k / q + k * k) / a0,
            ],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        }
    };
    let high = {
        let (f0, q) = (38.13547087602444f64, 0.5003270373238773f64);
        let k = (PI as f64 * f0 / rate).tan();
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b: [1.0, -2.0, 1.0],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        }
    };
    [shelf, high]
}

/// What a file measures: its loudness the way the mix console shows it, and its peaks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    /// Integrated loudness (LUFS), gated. `-inf`-like (-70) for silence.
    pub lufs: f32,
    /// The loudest 3 s window (LUFS).
    pub short_term_max: f32,
    pub peak_db: f32,
    pub rms_db: f32,
}

fn db(x: f64) -> f32 {
    (10.0 * x.max(1e-12).log10()) as f32
}

pub fn loudness(d: &Decoded) -> Loudness {
    let filters = k_weighting(d.rate as f64);
    let weighted: Vec<Vec<f64>> = d
        .channels
        .iter()
        .take(2)
        .map(|c| filters[1].run(&filters[0].run(&c.iter().map(|v| *v as f64).collect::<Vec<_>>())))
        .collect();
    let frames = d.frames();
    let block = (d.rate as f64 * 0.4) as usize;
    let hop = (block / 4).max(1);
    let mean_square = |from: usize, len: usize| -> f64 {
        weighted
            .iter()
            .map(|c| c[from..from + len].iter().map(|v| v * v).sum::<f64>() / len as f64)
            .sum()
    };
    let mut blocks: Vec<f64> = Vec::new();
    if frames >= block {
        let mut at = 0;
        while at + block <= frames {
            blocks.push(mean_square(at, block));
            at += hop;
        }
    } else if frames > 0 {
        blocks.push(mean_square(0, frames));
    }
    let lufs_of = |ms: f64| -0.691 + db(ms);
    let absolute: Vec<f64> = blocks
        .iter()
        .copied()
        .filter(|m| lufs_of(*m) > -70.0)
        .collect();
    let lufs = if absolute.is_empty() {
        -70.0
    } else {
        let relative = lufs_of(absolute.iter().sum::<f64>() / absolute.len() as f64) - 10.0;
        let gated: Vec<f64> = absolute
            .iter()
            .copied()
            .filter(|m| lufs_of(*m) > relative)
            .collect();
        if gated.is_empty() {
            -70.0
        } else {
            lufs_of(gated.iter().sum::<f64>() / gated.len() as f64)
        }
    };
    let window = (d.rate as usize * 3).max(1);
    let short_term_max = if frames > window {
        let mut best = -70.0f32;
        let mut at = 0;
        while at + window <= frames {
            best = best.max(lufs_of(mean_square(at, window)));
            at += d.rate as usize / 2;
        }
        best
    } else {
        lufs_of(mean_square(0, frames.max(1)))
    };
    let peak = d
        .channels
        .iter()
        .flat_map(|c| c.iter())
        .fold(0.0f32, |m, s| m.max(s.abs()));
    let sum: f64 = d
        .channels
        .iter()
        .flat_map(|c| c.iter())
        .map(|s| (*s as f64) * (*s as f64))
        .sum();
    let count = (frames * d.channels.len()).max(1) as f64;
    Loudness {
        lufs,
        short_term_max,
        peak_db: 20.0 * peak.max(1e-6).log10(),
        rms_db: db(sum / count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f32, seconds: f32, amp: f32) -> Decoded {
        let n = (rate as f32 * seconds) as usize;
        Decoded {
            rate,
            channels: vec![
                (0..n)
                    .map(|i| amp * (2.0 * PI * hz * i as f32 / rate as f32).sin())
                    .collect();
                2
            ],
        }
    }

    #[test]
    fn a_full_scale_1k_sine_measures_as_bs1770_says() {
        // BS.1770: a 0 dBFS 1 kHz sine in one channel is -3.01 LUFS, in both 0 LUFS
        let l = loudness(&sine(48_000, 1000.0, 5.0, 1.0));
        assert!(l.lufs.abs() < 0.1, "{l:?}");
        let one = Decoded {
            rate: 48_000,
            channels: vec![sine(48_000, 1000.0, 5.0, 1.0).channels[0].clone()],
        };
        assert!((loudness(&one).lufs - -3.01).abs() < 0.1);
        assert!(l.peak_db.abs() < 0.1);
        let quiet = loudness(&sine(48_000, 1000.0, 5.0, 0.1));
        assert!((quiet.lufs - (l.lufs - 20.0)).abs() < 0.1);
    }

    #[test]
    fn silence_is_the_floor() {
        let l = loudness(&Decoded {
            rate: 48_000,
            channels: vec![vec![0.0; 48_000]],
        });
        assert_eq!(l.lufs, -70.0);
    }

    #[test]
    fn the_spectrogram_puts_a_tone_on_its_row() {
        let d = sine(48_000, 1000.0, 1.0, 0.8);
        let (cols, rows) = (8, 64);
        let g = spectrogram(&d.mono(), d.rate, cols, rows);
        let column = &g[3 * rows..4 * rows];
        let top = column
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        // 1 kHz on a log scale from 40 Hz to 16 kHz: ln(25)/ln(400) = 54 % up
        assert!((top as f32 / rows as f32 - 0.54).abs() < 0.04, "row {top}");
        assert!(column[top] > 0.8);
    }

    #[test]
    fn a_wav_reads_back() {
        let mut b = b"RIFF".to_vec();
        let pcm: Vec<u8> = [0i16, 16384, -16384, 32767]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        b.extend((36 + pcm.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(8000u32.to_le_bytes());
        b.extend(16000u32.to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend((pcm.len() as u32).to_le_bytes());
        b.extend(&pcm);
        let d = decode_wav(&b).unwrap();
        assert_eq!((d.rate, d.channels.len(), d.frames()), (8000, 1, 4));
        assert!((d.channels[0][1] - 0.5).abs() < 1e-3);
        assert_eq!(peaks(&d.channels[0], 2).len(), 2);
    }

    #[test]
    fn a_written_wav_reads_back() {
        let samples: Vec<f32> = (0..200).map(|i| (i as f32 / 20.0).sin() * 0.5).collect();
        let d = decode_wav(&wav_bytes(&samples, 2, 48_000)).unwrap();
        assert_eq!((d.rate, d.channels.len(), d.frames()), (48_000, 2, 100));
        assert!((d.channels[0][10] - samples[20]).abs() < 1e-3);
    }

    #[test]
    fn the_picture_has_a_waveform_over_a_spectrogram() {
        let t = picture(&sine(48_000, 440.0, 0.5, 0.5), 64, 32);
        assert_eq!((t.width, t.height, t.rgba.len()), (64, 32, 64 * 32 * 4));
    }
}
