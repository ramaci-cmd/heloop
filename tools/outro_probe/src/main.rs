use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use rusty_opus::OpusDecoder;
use stratum_dsp::{AnalysisConfig, analyze_bpm};
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::{CODEC_TYPE_OPUS, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::default::formats::MkvReader;

const AUDIO_EXTS: &[&str] = &["mp3", "flac", "m4a", "aac", "mp4", "wav", "ogg", "aiff", "webm", "opus"];

struct DecodedTrack {
    sample_rate: u32,
    channels: usize,
    interleaved: Vec<f32>,
    mono: Vec<f32>,
}

struct LoopCandidate {
    beats: usize,
    start_s: f32,
    end_s: f32,
    similarity: f32,
    on_downbeat: bool,
}

#[derive(Clone, Copy)]
enum TailShape {
    FadeOut,
    SilenceTail,
    AbruptOrFull,
}

impl TailShape {
    fn label(self) -> &'static str {
        match self {
            TailShape::FadeOut => "fade-out",
            TailShape::SilenceTail => "silence-tail",
            TailShape::AbruptOrFull => "penuh/mendadak",
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Penggunaan: outro_probe <path_folder_lagu> [--tail35]");
        std::process::exit(2);
    }
    let tail35_only = args.iter().any(|a| a == "--tail35");
    let folder = PathBuf::from(&args[1]);
    if !folder.is_dir() {
        eprintln!("Error: folder tidak ditemukan: {}", folder.display());
        std::process::exit(1);
    }

    let out_dir = PathBuf::from("out");
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("Error membuat folder output {}: {e}", out_dir.display());
        std::process::exit(1);
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("gagal membaca folder lagu")
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| AUDIO_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
        })
        .collect();
    files.sort();

    if files.is_empty() {
        println!("Tidak ada file audio yang didukung di {}", folder.display());
        return;
    }

    println!("Ditemukan {} file audio di {}\n", files.len(), folder.display());

    let mut report = String::new();
    report.push_str("# Laporan Uji Outro Probe\n\n");
    report.push_str(&format!("Folder uji: `{}`\n\n", folder.display()));
    report.push_str("| File | Durasi | BPM (Conf, Grid) | Beat | Ujung 30s | Lirik | Kandidat Loop (Beat / Sim / Downbeat) | Putusan | Alasan | Decode (ms) | Analisis (ms) |\n");
    report.push_str("|---|---:|---:|---:|---|---|---|---:|---|---:|---:|\n");

    let mut layak_count = 0usize;
    let mut total_ok = 0usize;
    let mut tail35_ms: Vec<f64> = Vec::new();
    let mut failed_files: Vec<(String, String)> = Vec::new();
    let mut layak_items: Vec<(PathBuf, String, f32, f32, f32, String, f32, f32)> = Vec::new();
    let mut unstable_items: Vec<(PathBuf, String, f32, f32, f32, String, f32, f32)> = Vec::new();

    for path in &files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let t_dec = Instant::now();
        let decoded = match decode_audio(path) {
            Ok(d) => d,
            Err(e) => {
                println!("[FAIL] {name}: gagal decode ({e})");
                failed_files.push((name.to_string(), e.clone()));
                report.push_str(&format!("| `{name}` | - | - | - | - | tidak diuji | - | GAGAL | {e} | - | - |\n"));
                continue;
            }
        };
        let decode_ms = t_dec.elapsed().as_secs_f64() * 1000.0;
        let duration_s = decoded.mono.len() as f32 / decoded.sample_rate as f32;

        if tail35_only {
            let tail_len = (35 * decoded.sample_rate as usize).min(decoded.mono.len());
            let tail_slice = &decoded.mono[decoded.mono.len() - tail_len..];
            let t_ana = Instant::now();
            let _ = analyze_bpm(tail_slice, decoded.sample_rate, &AnalysisConfig::default());
            let ms = t_ana.elapsed().as_secs_f64() * 1000.0;
            tail35_ms.push(ms);
            continue;
        }

        let t_ana = Instant::now();
        let tempo = match analyze_bpm(&decoded.mono, decoded.sample_rate, &AnalysisConfig::default()) {
            Ok(t) => t,
            Err(e) => {
                let err_s = format!("analisis BPM gagal: {e}");
                println!("[ERR] {name}: {err_s}");
                failed_files.push((name.to_string(), err_s.clone()));
                report.push_str(&format!("| `{name}` | {duration_s:.1}s | - | - | - | tidak diuji | - | CROSSFADE SAJA | {err_s} | {decode_ms:.1} | - |\n"));
                continue;
            }
        };
        let analyze_ms = t_ana.elapsed().as_secs_f64() * 1000.0;
        total_ok += 1;

        let (tail_shape, tail_desc) = analyze_tail_rms(&decoded.mono, decoded.sample_rate);
        let best = find_best_loop(&decoded.mono, decoded.sample_rate, &tempo.beat_grid.beats, &tempo.beat_grid.downbeats);

        let loop_drop_db = best
            .as_ref()
            .map(|c| window_drop_db(&decoded.mono, decoded.sample_rate, c.start_s, c.end_s))
            .unwrap_or(99.0);

        let (verdict, reason) = decide_verdict(
            tempo.bpm,
            tempo.bpm_confidence,
            tempo.grid_stability,
            tail_shape,
            loop_drop_db,
            best.as_ref(),
        );
        if verdict == "LOOP LAYAK" {
            layak_count += 1;
            if let Some(cand) = &best {
                layak_items.push((
                    path.clone(),
                    name.to_string(),
                    tempo.bpm,
                    tempo.bpm_confidence,
                    cand.similarity,
                    reason.clone(),
                    cand.start_s,
                    cand.end_s,
                ));
            }
        } else if reason.starts_with("beat tidak stabil") {
            let (s_s, e_s, sim) = if let Some(cand) = &best {
                (cand.start_s, cand.end_s, cand.similarity)
            } else {
                ((duration_s - 4.0).max(0.0), (duration_s - 0.5).max(1.0), 0.0)
            };
            if e_s > s_s {
                unstable_items.push((
                    path.clone(),
                    name.to_string(),
                    tempo.bpm,
                    tempo.bpm_confidence,
                    sim,
                    reason.clone(),
                    s_s,
                    e_s,
                ));
            }
        }

        let cand_str = match &best {
            Some(c) => format!(
                "{} beat ({:.2}s..{:.2}s), sim={:.2}, db={}",
                c.beats,
                c.start_s,
                c.end_s,
                c.similarity,
                if c.on_downbeat { "ya" } else { "tidak" }
            ),
            None => "tidak ada".to_string(),
        };

        println!(
            "{name} | {duration_s:.1}s | BPM={:.1} (conf={:.2}, grid={:.2}) | beats={} | {tail_desc} | {cand_str} | {verdict} ({reason}) | dec={decode_ms:.0}ms ana={analyze_ms:.0}ms",
            tempo.bpm,
            tempo.bpm_confidence,
            tempo.grid_stability,
            tempo.beat_grid.beats.len(),
        );

        report.push_str(&format!(
            "| `{name}` | {duration_s:.1}s | {:.1} ({:.2}, {:.2}) | {} | {tail_desc} | tidak diuji | {cand_str} | **{verdict}** | {reason} | {decode_ms:.1} | {analyze_ms:.1} |\n",
            tempo.bpm,
            tempo.bpm_confidence,
            tempo.grid_stability,
            tempo.beat_grid.beats.len(),
        ));
    }

    if tail35_only {
        tail35_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = tail35_ms.len();
        if n > 0 {
            let med = tail35_ms[n / 2];
            let p95 = tail35_ms[((n as f64 * 0.95) as usize).min(n - 1)];
            let over_1500 = tail35_ms.iter().filter(|&&m| m > 1500.0).count();
            let pct_over = (over_1500 as f64 / n as f64) * 100.0;
            println!("tail35: n={n} median={med:.1}ms p95={p95:.1}ms >1500ms={over_1500}/{n} ({pct_over:.1}%)");
        }
        return;
    }

    // Shuffle unstable_items deterministically from system time nanos, then pick up to 10
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 16))
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    for i in (1..unstable_items.len()).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = (seed as usize) % (i + 1);
        unstable_items.swap(i, j);
    }

    let mut csv = String::from("wav_file,source_file,title,bpm,confidence,similarity,verdict,reason\n");
    let mut wav_layak = 0usize;
    for (p, name, bpm, conf, sim, reason, s_s, e_s) in layak_items.into_iter().take(10) {
        if let Ok(dec) = decode_audio(&p) {
            wav_layak += 1;
            let wav_name = format!("layak_{wav_layak:02}_{}_loop.wav", sanitize_filename(&name));
            if write_loop_preview_wav(&out_dir.join(&wav_name), &dec, s_s, e_s).is_ok() {
                let r_esc = reason.replace('"', "\"\"");
                csv.push_str(&format!("{wav_name},{name},,{bpm:.1},{conf:.2},{sim:.2},LOOP LAYAK,\"{r_esc}\"\n"));
            }
        }
    }
    let mut wav_tolak = 0usize;
    for (p, name, bpm, conf, sim, reason, s_s, e_s) in unstable_items.into_iter().take(10) {
        if let Ok(dec) = decode_audio(&p) {
            wav_tolak += 1;
            let wav_name = format!("tolak_beat_{wav_tolak:02}_{}_loop.wav", sanitize_filename(&name));
            if write_loop_preview_wav(&out_dir.join(&wav_name), &dec, s_s, e_s).is_ok() {
                let r_esc = reason.replace('"', "\"\"");
                csv.push_str(&format!("{wav_name},{name},,{bpm:.1},{conf:.2},{sim:.2},CROSSFADE SAJA,\"{r_esc}\"\n"));
            }
        }
    }
    fs::write(out_dir.join("listening_list.csv"), csv).expect("gagal menulis listening_list.csv");

    let pct = if total_ok > 0 {
        (layak_count as f32 / total_ok as f32) * 100.0
    } else {
        0.0
    };
    report.push_str(&format!(
        "\nRingkasan: **{layak_count}/{total_ok}** ({pct:.1}%) lagu lolos syarat `LOOP LAYAK` (mode audio-only, lirik tidak diuji). Gagal dibuka: **{}** file. WAV contoh: {wav_layak} layak, {wav_tolak} ditolak.\n",
        failed_files.len()
    ));
    if !failed_files.is_empty() {
        report.push_str("\n## File Gagal Dibuka\n");
        for (fname, err) in &failed_files {
            report.push_str(&format!("- `{fname}`: {err}\n"));
        }
    }

    let report_path = out_dir.join("probe_report.md");
    fs::write(&report_path, report).expect("gagal menulis probe_report.md");
    println!("\nSelesai. Ringkasan: {layak_count}/{total_ok} ({pct:.1}%) LOOP LAYAK.");
    println!("Laporan tersimpan di {}", report_path.display());
}

fn decode_audio(path: &Path) -> Result<DecodedTrack, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "webm" {
        if let Ok(opus) = decode_webm_opus(path) {
            return Ok(opus);
        }
    }

    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(&ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("probe: {e}"))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "tidak ada audio track".to_string())?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| "sample_rate tidak diketahui".to_string())?;
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(2)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("codec: {e}"))?;

    let mut interleaved = Vec::new();
    let mut mono = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(format!("packet: {e}")),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(format!("decode: {e}")),
        };

        push_samples(&decoded, channels, &mut interleaved, &mut mono);
    }

    if mono.is_empty() {
        return Err("0 sampel terdecode".to_string());
    }

    Ok(DecodedTrack {
        sample_rate,
        channels,
        interleaved,
        mono,
    })
}

fn decode_webm_opus(path: &Path) -> Result<DecodedTrack, String> {
    const OPUS_RATE: u32 = 48_000;
    const MAX_FRAME: usize = 5760;

    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = MkvReader::try_new(mss, &FormatOptions::default()).map_err(|e| format!("mkv: {e}"))?;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec == CODEC_TYPE_OPUS)
        .ok_or_else(|| "bukan track Opus".to_string())?;
    let head = track.codec_params.extra_data.as_deref().unwrap_or_default();
    let channels = head.get(9).map_or(2, |&c| c as usize);
    if !matches!(channels, 1 | 2) {
        return Err(format!("channel Opus {channels} tidak didukung"));
    }
    let pre_skip = head
        .get(10..12)
        .map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let track_id = track.id;

    let mut decoder = OpusDecoder::new(OPUS_RATE as i32, channels).map_err(|e| format!("opus init: {e:?}"))?;
    let mut skip = pre_skip * channels;
    let mut buf = vec![0.0f32; MAX_FRAME * channels];
    let mut interleaved = Vec::new();
    let mut mono = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        buf.resize(MAX_FRAME * channels, 0.0);
        match decoder.decode(&packet.data, MAX_FRAME, &mut buf) {
            Ok(n) => {
                let total = n * channels;
                let drop = skip.min(total);
                skip -= drop;
                let valid = &buf[drop..total];
                interleaved.extend_from_slice(valid);
                for frame in valid.chunks_exact(channels) {
                    let s = if channels == 2 {
                        0.5 * (frame[0] + frame[1])
                    } else {
                        frame[0]
                    };
                    mono.push(s);
                }
            }
            Err(_) => continue,
        }
    }

    if mono.is_empty() {
        return Err("0 sampel Opus terdecode".to_string());
    }

    Ok(DecodedTrack {
        sample_rate: OPUS_RATE,
        channels,
        interleaved,
        mono,
    })
}

fn push_samples(buf: &AudioBufferRef<'_>, expected_ch: usize, interleaved: &mut Vec<f32>, mono: &mut Vec<f32>) {
    let frames = buf.frames();
    let ch = buf.spec().channels.count().max(1);

    let mut get_plane = |c: usize| -> Vec<f32> {
        match buf {
            AudioBufferRef::F32(b) => b.chan(c).to_vec(),
            AudioBufferRef::F64(b) => b.chan(c).iter().map(|&v| v as f32).collect(),
            AudioBufferRef::S32(b) => b.chan(c).iter().map(|&v| v as f32 / i32::MAX as f32).collect(),
            AudioBufferRef::S24(b) => b.chan(c).iter().map(|&v| v.inner() as f32 / 8_388_607.0).collect(),
            AudioBufferRef::S16(b) => b.chan(c).iter().map(|&v| v as f32 / 32_768.0).collect(),
            AudioBufferRef::S8(b) => b.chan(c).iter().map(|&v| v as f32 / 128.0).collect(),
            AudioBufferRef::U32(b) => b.chan(c).iter().map(|&v| (v as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32).collect(),
            AudioBufferRef::U24(b) => b.chan(c).iter().map(|&v| v.inner() as f32 / 8_388_608.0 - 1.0).collect(),
            AudioBufferRef::U16(b) => b.chan(c).iter().map(|&v| v as f32 / 32_768.0 - 1.0).collect(),
            AudioBufferRef::U8(b) => b.chan(c).iter().map(|&v| v as f32 / 128.0 - 1.0).collect(),
        }
    };

    let planes: Vec<Vec<f32>> = (0..ch).map(&mut get_plane).collect();
    let out_ch = expected_ch.min(ch);
    for i in 0..frames {
        let mut sum = 0.0f32;
        for c in 0..ch {
            sum += planes[c][i];
        }
        mono.push(sum / ch as f32);
        for c in 0..expected_ch {
            let s = if c < out_ch { planes[c][i] } else { planes[0][i] };
            interleaved.push(s);
        }
    }
}

fn analyze_tail_rms(mono: &[f32], rate: u32) -> (TailShape, String) {
    let win = (rate as usize).max(1); // 1-second RMS windows
    let tail_samples = mono.len().min(30 * win);
    let tail = &mono[mono.len() - tail_samples..];

    let mut rms_db = Vec::new();
    for chunk in tail.chunks(win) {
        if chunk.len() < win / 4 {
            continue;
        }
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        let db = 20.0 * rms.max(1e-6).log10();
        rms_db.push(db);
    }
    if rms_db.len() < 4 {
        return (TailShape::AbruptOrFull, "pendek".to_string());
    }

    let mid_n = (rms_db.len() / 2).max(1);
    let early_db = rms_db[..mid_n].iter().sum::<f32>() / mid_n as f32;
    let last2_db = rms_db[rms_db.len().saturating_sub(2)..].iter().sum::<f32>() / 2.0f32.min(rms_db.len() as f32);
    let last1_db = *rms_db.last().unwrap_or(&-60.0);
    let drop_db = early_db - last2_db;

    let shape = if last1_db < -50.0 && drop_db < 12.0 {
        TailShape::SilenceTail
    } else if drop_db >= 8.0 {
        TailShape::FadeOut
    } else {
        TailShape::AbruptOrFull
    };

    (
        shape,
        format!("{} (awal={early_db:.1}dB, akhir={last2_db:.1}dB, turun={drop_db:.1}dB)", shape.label()),
    )
}

fn find_best_loop(mono: &[f32], rate: u32, beats: &[f32], downbeats: &[f32]) -> Option<LoopCandidate> {
    if beats.len() < 8 {
        return None;
    }
    let total_s = mono.len() as f32 / rate as f32;
    // Pick the last beat that still has audible signal (RMS >= 0.01 in a 0.5s window before it)
    let win = (rate as usize / 2).max(1);
    let end_idx = beats
        .iter()
        .enumerate()
        .rev()
        .find(|(_, b)| {
            if **b > total_s - 0.1 || **b < 2.0 {
                return false;
            }
            let center = (**b * rate as f32) as usize;
            let lo = center.saturating_sub(win);
            let hi = center.min(mono.len());
            if hi <= lo {
                return false;
            }
            let rms = (mono[lo..hi].iter().map(|s| s * s).sum::<f32>() / (hi - lo) as f32).sqrt();
            rms >= 0.01
        })
        .map(|(i, _)| i)?;

    let mut best: Option<LoopCandidate> = None;
    for &n_beats in &[8usize, 16, 4] {
        if end_idx < n_beats {
            continue;
        }
        let start_idx = end_idx - n_beats;
        let t_start = beats[start_idx];
        let t_end = beats[end_idx];
        let sim = splice_similarity(mono, rate, t_start, t_end);
        let on_downbeat = downbeats.iter().any(|&db| (db - t_start).abs() < 0.06);
        let cand = LoopCandidate {
            beats: n_beats,
            start_s: t_start,
            end_s: t_end,
            similarity: sim,
            on_downbeat,
        };
        let replace = match &best {
            None => true,
            Some(prev) => {
                let score_new = cand.similarity + if cand.on_downbeat { 0.05 } else { 0.0 };
                let score_old = prev.similarity + if prev.on_downbeat { 0.05 } else { 0.0 };
                score_new > score_old
            }
        };
        if replace {
            best = Some(cand);
        }
    }
    best
}

/// Cosine similarity of 1-beat RMS-envelope + waveform splice continuity around `t_start` and `t_end`.
fn splice_similarity(mono: &[f32], rate: u32, t_start: f32, t_end: f32) -> f32 {
    let win = (rate as usize / 2).min(mono.len() / 4).max(1); // 0.5 s splice window
    let s0 = (t_start * rate as f32) as usize;
    let e0 = (t_end * rate as f32) as usize;
    if s0 + win > mono.len() || e0 + win > mono.len() {
        return 0.0;
    }
    // Compare short-time energy profiles (20 ms sub-windows) between loop entry and post-end continuation
    let sub = (rate as usize / 50).max(1);
    let env = |offset: usize| -> Vec<f32> {
        mono[offset..offset + win]
            .chunks(sub)
            .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
            .collect()
    };
    let a = env(s0);
    let b = env(e0);
    let len = a.len().min(b.len());
    if len == 0 {
        return 0.0;
    }
    let dot: f32 = a[..len].iter().zip(&b[..len]).map(|(x, y)| x * y).sum();
    let na: f32 = a[..len].iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b[..len].iter().map(|x| x * x).sum::<f32>().sqrt();
    if na <= 1e-6 || nb <= 1e-6 {
        return 0.0;
    }
    (dot / (na * nb)).clamp(0.0, 1.0)
}

fn window_drop_db(mono: &[f32], rate: u32, start_s: f32, end_s: f32) -> f32 {
    let s0 = (start_s * rate as f32) as usize;
    let e0 = ((end_s * rate as f32) as usize).min(mono.len());
    if e0 <= s0 + 4 {
        return 99.0;
    }
    let mid = s0 + (e0 - s0) / 2;
    let rms = |slice: &[f32]| -> f32 {
        (slice.iter().map(|x| x * x).sum::<f32>() / slice.len().max(1) as f32).sqrt()
    };
    let db1 = 20.0 * rms(&mono[s0..mid]).max(1e-6).log10();
    let db2 = 20.0 * rms(&mono[mid..e0]).max(1e-6).log10();
    db1 - db2
}

fn decide_verdict(
    bpm: f32,
    bpm_conf: f32,
    grid_stab: f32,
    tail: TailShape,
    loop_drop_db: f32,
    cand: Option<&LoopCandidate>,
) -> (&'static str, String) {
    if bpm <= 0.0 || bpm_conf < 0.50 || grid_stab < 0.40 {
        return (
            "CROSSFADE SAJA",
            format!("beat tidak stabil (conf={bpm_conf:.2}, grid={grid_stab:.2})"),
        );
    }
    let Some(c) = cand else {
        return ("ECHO-OUT", "tidak ada kandidat loop beat valid".to_string());
    };
    if loop_drop_db >= 6.0 {
        return (
            "CROSSFADE SAJA",
            format!("jendela loop fade-out ({loop_drop_db:.1} dB)"),
        );
    }
    if c.similarity >= 0.70 {
        (
            "LOOP LAYAK",
            format!(
                "beat stabil, sim={:.2} pada {} beat, drop={loop_drop_db:.1}dB (vokal tidak diuji)",
                c.similarity, c.beats
            ),
        )
    } else if matches!(tail, TailShape::AbruptOrFull) {
        (
            "ECHO-OUT",
            format!("ujung penuh/mendadak, sim loop rendah ({:.2})", c.similarity),
        )
    } else {
        (
            "CROSSFADE SAJA",
            format!("kemiripan titik sambung rendah ({:.2})", c.similarity),
        )
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn write_loop_preview_wav(path: &Path, track: &DecodedTrack, start_s: f32, end_s: f32) -> std::io::Result<()> {
    let ch = track.channels;
    let rate = track.sample_rate;
    let total_frames = track.interleaved.len() / ch;
    let tail_start_frame = total_frames.saturating_sub(30 * rate as usize);
    let end_frame = ((end_s * rate as f32) as usize).min(total_frames);
    let loop_start_frame = ((start_s * rate as f32) as usize).min(end_frame);
    if end_frame <= loop_start_frame || end_frame <= tail_start_frame {
        return Ok(());
    }

    let mut out_frames: Vec<f32> = Vec::new();
    // 1. Last ~30s up to end_frame
    out_frames.extend_from_slice(&track.interleaved[tail_start_frame * ch..end_frame * ch]);
    // 2. Append 2x loop with a 15ms crossfade at the splice boundary
    let xfade_frames = (rate as usize * 15 / 1000).min((end_frame - loop_start_frame) / 4);
    let loop_slice = &track.interleaved[loop_start_frame * ch..end_frame * ch];
    for _rep in 0..2 {
        let base = out_frames.len() / ch;
        let overlap = xfade_frames.min(base).min(loop_slice.len() / ch);
        for f in 0..overlap {
            let t = f as f32 / overlap.max(1) as f32;
            let idx_out = (base - overlap + f) * ch;
            let idx_in = f * ch;
            for c in 0..ch {
                out_frames[idx_out + c] = out_frames[idx_out + c] * (1.0 - t) + loop_slice[idx_in + c] * t;
            }
        }
        out_frames.extend_from_slice(&loop_slice[overlap * ch..]);
    }

    // Write 16-bit PCM WAV with a 44-byte RIFF header
    let data_bytes = (out_frames.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = rate * ch as u32 * 2;
    let block_align = (ch * 2) as u16;

    let file = File::create(path)?;
    let mut w = BufWriter::new(file);
    w.write_all(b"RIFF")?;
    w.write_all(&riff_size.to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?; // PCM fmt chunk size
    w.write_all(&1u16.to_le_bytes())?;  // PCM format
    w.write_all(&(ch as u16).to_le_bytes())?;
    w.write_all(&rate.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?; // bits per sample
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    for s in out_frames {
        let v = (s.clamp(-1.0, 1.0) * 32_767.0) as i16;
        w.write_all(&v.to_le_bytes())?;
    }
    w.flush()
}
