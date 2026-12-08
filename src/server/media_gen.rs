use std::process::Command;

/// Génère un fichier WAV mono 8 kHz 8-bit PCM (léger ~8 Ko/s, lisible dans tous les navigateurs)
/// avec des arpèges chaleureux distincts selon `seed_idx`, et calcule les 48 pics de l'onde.
pub fn generate_demo_wav(duration_seconds: u32, seed_idx: usize) -> (Vec<u8>, Vec<f32>) {
    let sample_rate: u32 = 8000;
    let num_samples = (duration_seconds.max(5) * sample_rate) as usize;
    let data_size = num_samples as u32;
    let file_size = 36 + data_size;

    let mut buf = Vec::with_capacity(44 + num_samples);
    // RIFF header
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    // fmt chunk
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = 1 (PCM)
    buf.extend_from_slice(&1u16.to_le_bytes()); // NumChannels = 1
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes()); // ByteRate = sample_rate * 1 * 1
    buf.extend_from_slice(&1u16.to_le_bytes()); // BlockAlign = 1
    buf.extend_from_slice(&8u16.to_le_bytes()); // BitsPerSample = 8
    // data chunk
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_size.to_le_bytes());

    // Accords doux (fréquences en Hz)
    const CHORDS: [[f32; 4]; 4] = [
        [261.63, 329.63, 392.00, 493.88], // Do Maj7
        [220.00, 261.63, 329.63, 392.00], // La min7
        [174.61, 220.00, 261.63, 349.23], // Fa Maj7
        [196.00, 246.94, 293.66, 392.00], // Sol6
    ];

    let num_peaks = 48usize;
    let chunk_len = (num_samples / num_peaks).max(1);
    let mut peaks = vec![0.0f32; num_peaks];

    let tempo_shift = (seed_idx % 5) as f32 * 0.25 + 1.0;

    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let phrase = ((t * 0.7 * tempo_shift) as usize + seed_idx) % CHORDS.len();
        let note_idx = ((t * 2.4 * tempo_shift) as usize + seed_idx) % 4;
        let freq = CHORDS[phrase][note_idx];

        // Enveloppe respirante façon phrase parlée
        let syllabic = (t * (3.1 + (seed_idx % 3) as f32 * 0.7)).sin().abs();
        let pause_gate = if ((t * 0.45 + seed_idx as f32 * 0.31).sin()) > -0.65 {
            1.0
        } else {
            0.18
        };
        let fade_in = (t / 0.4).min(1.0);
        let fade_out = ((duration_seconds as f32 - t) / 0.6).clamp(0.0, 1.0);
        let env = (0.28 + 0.52 * syllabic) * pause_gate * fade_in * fade_out;

        let wave = 0.68 * (2.0 * std::f32::consts::PI * freq * t).sin()
            + 0.22 * (2.0 * std::f32::consts::PI * (freq * 0.5) * t).sin()
            + 0.10 * (2.0 * std::f32::consts::PI * (freq * 1.5) * t).sin();

        let sample_signed = (wave * env).clamp(-0.98, 0.98);
        let pcm_u8 = ((sample_signed * 127.0) + 128.0).round().clamp(0.0, 255.0) as u8;
        buf.push(pcm_u8);

        let bucket = (i / chunk_len).min(num_peaks - 1);
        let amp = sample_signed.abs();
        if amp > peaks[bucket] {
            peaks[bucket] = amp;
        }
    }

    // Normalisation douce des pics entre 0.18 et 1.0 pour un rendu élégant
    let max_peak = peaks.iter().copied().fold(0.01f32, f32::max);
    for p in &mut peaks {
        *p = ((*p / max_peak) * 0.82 + 0.18).clamp(0.18, 1.0);
    }

    (buf, peaks)
}

/// Génère une courte vidéo WebM réelle via `gst-launch-1.0` si disponible,
/// ou retombe sur un conteneur WebM/WAV de secours.
pub fn generate_demo_video_webm(duration_seconds: u32, seed_idx: usize) -> Option<Vec<u8>> {
    let tmp_path = std::env::temp_dir().join(format!(
        "wedding_demo_video_{}_{}.webm",
        std::process::id(),
        seed_idx
    ));
    let _ = std::fs::remove_file(&tmp_path);

    let num_frames = duration_seconds.clamp(6, 35) * 10;
    let freq = 260 + (seed_idx % 4) * 55;
    let pattern = match seed_idx % 3 {
        0 => "smpte",
        1 => "ball",
        _ => "circular",
    };

    let nb_arg = format!("num-buffers={num_frames}");
    let pat_arg = format!("pattern={pattern}");
    let freq_arg = format!("freq={freq}");
    let sink_arg = format!("location={}", tmp_path.display());

    let pipeline = [
        "videotestsrc",
        &nb_arg,
        &pat_arg,
        "!",
        "video/x-raw,width=320,height=180,framerate=10/1",
        "!",
        "vp8enc",
        "deadline=1",
        "target-bitrate=120000",
        "!",
        "mux.",
        "audiotestsrc",
        &nb_arg,
        "samplesperbuffer=800",
        "wave=sine",
        &freq_arg,
        "volume=0.18",
        "!",
        "audio/x-raw,rate=8000,channels=1",
        "!",
        "audioconvert",
        "!",
        "vorbisenc",
        "!",
        "mux.",
        "webmmux",
        "name=mux",
        "!",
        "filesink",
        &sink_arg,
    ];

    let status = Command::new("gst-launch-1.0")
        .arg("-q")
        .args(pipeline)
        .status()
        .ok()?;

    if !status.success() {
        let _ = std::fs::remove_file(&tmp_path);
        return None;
    }

    let bytes = std::fs::read(&tmp_path).ok();
    let _ = std::fs::remove_file(&tmp_path);
    bytes.filter(|b| b.len() > 256)
}

pub fn synthetic_peaks(seed_idx: usize, count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| {
            let x = (i as f32 * 0.45) + seed_idx as f32 * 1.13;
            let v = (x.sin() * 0.5 + (x * 2.3).cos() * 0.3 + 0.5).abs();
            (v * 0.72 + 0.22).clamp(0.2, 1.0)
        })
        .collect()
}
