//! Single-frame extraction for the episode maintenance worker only (ADR-061).
mod remote;
use super::{
    background_work::{BackgroundWorkStage, acquire_process_background_work},
    media_container_probe::{FrameIndex, mkv, mp4},
    strm_target::{StrmTargetKind, canonical_local_strm_target, classify_strm_target},
    thumbnails::global_ffmpeg_permits,
};
use crate::storage::Database;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs::{self, File},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom},
    process::Command,
    time::timeout,
};

const MIB: u64 = 1024 * 1024;
const BUDGET: u64 = 32 * MIB;
const WINDOW: u64 = 16 * MIB;
const ALTERNATE_WINDOW: u64 = 8 * MIB;
const MAX_FRAME: u64 = 5 * MIB;
const FILTER: &str = "libplacebo=apply_dolbyvision=1:colorspace=bt709:color_primaries=bt709:color_trc=bt709:format=yuv420p:w=1280:h=720:normalize_sar=1,setsar=1";

enum Input {
    File(File),
    Http(reqwest::Url),
}
async fn open_regular(path: &Path) -> Option<File> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("strm"))
        || !fs::metadata(path).await.ok()?.is_file()
    {
        return None;
    }
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .await
        .ok()?;
    file.metadata().await.ok()?.is_file().then_some(file)
}

async fn source(db: &Database, id: &str) -> Option<Input> {
    let (root, relative, kind, url) = db.episode_frame_source(id).await.ok()??;
    let base = fs::canonicalize(&root).await.ok()?;
    let file = fs::canonicalize(base.join(&relative)).await.ok()?;
    if !file.starts_with(&base) || !fs::metadata(&file).await.ok()?.is_file() {
        return None;
    }
    if kind == "LOCAL_FILE" {
        return Some(Input::File(open_regular(&file).await?));
    }
    if !file.extension()?.eq_ignore_ascii_case("strm") {
        return None;
    }
    let target = classify_strm_target(url.as_deref()?);
    let value = target.value?;
    match target.kind {
        StrmTargetKind::Url => Some(Input::Http(reqwest::Url::parse(&value).ok()?)),
        StrmTargetKind::Path => {
            let path = canonical_local_strm_target(&root, &relative, &value)
                .await
                .ok()?;
            Some(Input::File(open_regular(&path).await?))
        }
        _ => None,
    }
}

/// A seekable sparse sample retains the original container offsets, but its only
/// populated regions are the header, seek index and a bounded window at the keyframe.
struct Sample {
    input: Input,
    file: File,
    size: Option<u64>,
    remaining: u64,
    ranges: Vec<std::ops::Range<u64>>,
}
impl Sample {
    async fn read(&mut self, start: u64, len: u64) -> Option<Vec<u8>> {
        let len = len.min(self.remaining);
        if len == 0 {
            return None;
        }
        let (data, size) = match &mut self.input {
            Input::Http(url) => remote::read(url, start, len).await?,
            Input::File(file) => {
                let size = file.metadata().await.ok()?.len();
                let mut data = vec![0; len.min(size.checked_sub(start)?) as usize];
                file.seek(SeekFrom::Start(start)).await.ok()?;
                file.read_exact(&mut data).await.ok()?;
                (data, size)
            }
        };
        if data.is_empty() || size > 1024 * 1024 * MIB || self.size.is_some_and(|v| v != size) {
            return None;
        }
        if self.size.is_none() {
            self.file.set_len(size).await.ok()?;
            self.size = Some(size);
        }
        self.remaining = self.remaining.checked_sub(data.len() as u64)?;
        self.file.seek(SeekFrom::Start(start)).await.ok()?;
        self.file.write_all(&data).await.ok()?;
        self.ranges
            .push(start..start.checked_add(data.len() as u64)?);
        Some(data)
    }

    /// Fill only holes. All attempts spend the same budget, including headers and indexes.
    async fn window(&mut self, start: u64, len: u64) -> Option<u64> {
        let end = start.checked_add(len)?.min(self.size?);
        let mut pos = start;
        while pos < end {
            if let Some(hit) = self.ranges.iter().find(|r| r.contains(&pos)) {
                pos = hit.end;
            } else if self.remaining == 0 {
                break;
            } else {
                let to = self
                    .ranges
                    .iter()
                    .map(|r| r.start)
                    .filter(|&p| p > pos)
                    .min()
                    .unwrap_or(end)
                    .min(end);
                pos += self.read(pos, to - pos).await?.len() as u64;
            }
        }
        (pos > start).then_some(pos)
    }

    async fn seek_frame(&mut self, binary: &Path, ms: u64) -> Option<Vec<u8>> {
        self.file.flush().await.ok()?;
        self.file.rewind().await.ok()?;
        let file = self.file.try_clone().await.ok()?;
        decode(binary, file, ms).await
    }
}

struct Prepared {
    sample: Sample,
    index: FrameIndex,
    window_end: u64,
}

impl Prepared {
    // A target outside the sampled bytes would make FFmpeg scan sparse zeros.
    // For unknown offsets (MKV) still try the exact timestamp first.
    fn can_seek_exact(&self) -> bool {
        self.index
            .target_offset
            .is_none_or(|offset| (self.index.anchor.offset..self.window_end).contains(&offset))
    }

    async fn extract(&mut self, binary: &Path) -> Option<Vec<u8>> {
        let index = self.index;
        let exact = self.can_seek_exact();
        if exact && let Some(jpeg) = self.sample.seek_frame(binary, index.target_ms).await {
            return Some(jpeg);
        }
        // Allow a few frames after the sync sample for codec reordering and edit lists.
        let near = index.anchor.ms.saturating_add(400).min(index.target_ms);
        if (!exact || near != index.target_ms)
            && let Some(jpeg) = self.sample.seek_frame(binary, near).await
        {
            tracing::debug!(
                requested_ms = index.target_ms,
                actual_ms = near,
                "used nearby episode frame"
            );
            return Some(jpeg);
        }
        let other = index.alternate?;
        self.sample.window(other.offset, ALTERNATE_WINDOW).await?;
        let ms = other.ms.saturating_add(80);
        let jpeg = self.sample.seek_frame(binary, ms).await?;
        tracing::debug!(
            requested_ms = index.target_ms,
            actual_ms = ms,
            "used adjacent episode keyframe"
        );
        Some(jpeg)
    }
}

async fn prepare(input: Input, dir: &Path, percent: u8, window: u64) -> Option<Prepared> {
    if !(1..=99).contains(&percent) {
        return None;
    }
    let dir = dir.to_owned();
    let file = tokio::task::spawn_blocking(move || tempfile::tempfile_in(dir))
        .await
        .ok()?
        .ok()?;
    let mut sample = Sample {
        input,
        file: File::from_std(file),
        size: None,
        remaining: BUDGET,
        ranges: Vec::new(),
    };
    let head = sample.read(0, 2 * MIB).await?;
    let size = sample.size?;
    let index = if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let cues = mkv::frame_index(&head, percent)?;
        let bytes = sample.read(cues.offset, 2 * MIB).await?;
        mkv::frame_cluster(&bytes, cues)?
    } else if head.get(4..8) == Some(b"ftyp") {
        if let Some(index) = mp4::frame_index(&head, percent) {
            index
        } else {
            let tail = sample.read(size.saturating_sub(6 * MIB), 6 * MIB).await?;
            mp4::frame_index(&tail, percent)?
        }
    } else {
        return None;
    };
    let window_end = sample.window(index.anchor.offset, window).await?;
    Some(Prepared {
        sample,
        index,
        window_end,
    })
}

async fn decode(binary: &Path, file: File, ms: u64) -> Option<Vec<u8>> {
    let position = format!("{}.{:03}", ms / 1000, ms % 1000);
    let mut command = Command::new(binary);
    command
        .env_clear()
        .env("LP_NUM_THREADS", "1")
        .env("MESA_SHADER_CACHE_DISABLE", "true");
    if binary == Path::new("/opt/cux-frame/ffmpeg") {
        command
            .env("LD_LIBRARY_PATH", "/opt/cux-frame/lib")
            .env("VK_ICD_FILENAMES", "/opt/cux-frame/lvp.json");
    }
    let mut child = command
        .args([
            "-nostdin",
            "-v",
            "error",
            "-init_hw_device",
            "vulkan=vk:0",
            "-filter_hw_device",
            "vk",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "fd",
            "-format_whitelist",
            "mov,matroska,webm,mpegts",
            "-ss",
            &position,
            "-fd",
            "0",
            "-i",
            "fd:",
            "-map",
            "0:V:0",
            "-vf",
            FILTER,
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
            "-threads",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "pipe:1",
        ])
        .stdin(Stdio::from(file.into_std().await))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut output = child.stdout.take()?.take(MAX_FRAME + 1);
    let mut jpeg = Vec::new();
    let result = timeout(Duration::from_secs(30), async {
        output.read_to_end(&mut jpeg).await.ok()?;
        if jpeg.len() as u64 > MAX_FRAME {
            return None;
        }
        child.wait().await.ok()?.success().then_some(())
    })
    .await;
    if !matches!(result, Ok(Some(()))) {
        let _ = child.kill().await;
        return None;
    }
    (jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9])).then_some(jpeg)
}

pub(crate) async fn capture(db: &Database, id: &str, dir: &Path, percent: u8) -> Option<Vec<u8>> {
    let binary = std::env::var_os("CUX_FRAME_FFMPEG")
        .map(PathBuf::from)
        .unwrap_or_else(crate::config::ffmpeg_executable_path);
    if binary.is_absolute() && !fs::metadata(&binary).await.ok()?.is_file() {
        return None;
    }
    let _permit = global_ffmpeg_permits().acquire_owned().await.ok()?;
    let _budget = acquire_process_background_work(BackgroundWorkStage::Thumbnail)
        .await
        .ok()?;
    let mut prepared = timeout(Duration::from_secs(45), async {
        let input = source(db, id).await?;
        prepare(input, dir, percent, WINDOW).await
    })
    .await
    .ok()??;
    // Do not multiply the subprocess deadline by the number of fallback attempts.
    timeout(Duration::from_secs(30), prepared.extract(&binary))
        .await
        .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn episode_frame_budget_and_chained_strm_are_enforced()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("source.STRM");
        fs::write(&path, b"fixture").await?;
        assert!(open_regular(&path).await.is_none());
        let mut sample = Sample {
            input: Input::File(File::open(path).await?),
            file: File::create(temp.path().join("data")).await?,
            remaining: 4,
            ranges: Vec::new(),
            size: None,
        };
        assert_eq!(sample.read(0, 100).await.as_deref(), Some(&b"fixt"[..]));
        assert!(sample.read(4, 4).await.is_none());
        assert!(FILTER.contains("apply_dolbyvision=1"));
        assert!(FILTER.contains("color_trc=bt709"));
        Ok(())
    }

    #[tokio::test]
    async fn episode_frame_windows_share_budget_and_reuse_overlaps()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("video");
        fs::write(&path, vec![42; 128]).await?;
        let mut sample = Sample {
            input: Input::File(File::open(path).await?),
            file: File::create(temp.path().join("sample")).await?,
            size: None,
            remaining: 32,
            ranges: Vec::new(),
        };
        sample.read(0, 2).await.ok_or("head")?;
        sample.read(122, 6).await.ok_or("tail")?;
        assert_eq!(sample.window(40, 16).await, Some(56));
        assert_eq!(sample.window(52, 8).await, Some(60));
        assert_eq!(sample.remaining, 4);
        assert_eq!(sample.window(32, 8).await, Some(36));
        assert_eq!(sample.remaining, 0);
        assert!(sample.window(80, 8).await.is_none());
        assert!(sample.window(40, 8).await.is_some());
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires CUX_FRAME_FFMPEG and a Vulkan software device"]
    async fn episode_frame_long_gop_and_adjacent_keyframe() -> Result<(), Box<dyn std::error::Error>>
    {
        let binary = PathBuf::from(std::env::var_os("CUX_FRAME_FFMPEG").ok_or("missing ffmpeg")?);
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("long.mp4");
        let status = Command::new(&binary)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1920x1080:rate=25:duration=26",
                "-c:v",
                "mpeg4",
                "-threads",
                "2",
                "-q:v",
                "2",
                "-g",
                "250",
                "-sc_threshold",
                "1000000000",
                "-bf",
                "0",
            ])
            .arg(&path)
            .status()
            .await?;
        assert!(status.success());
        let mut prepared = prepare(
            Input::File(File::open(&path).await?),
            temp.path(),
            74,
            WINDOW,
        )
        .await
        .ok_or("long GOP index")?;
        assert_eq!(prepared.index.target_ms, 19_240);
        assert_eq!(prepared.index.anchor.ms, 10_000);
        assert!(!prepared.can_seek_exact());
        let budget = prepared.sample.remaining;
        let jpeg = prepared.extract(&binary).await.ok_or("nearby capture")?;
        let expected = decode(&binary, File::open(&path).await?, 10_400)
            .await
            .ok_or("reference")?;
        assert!(jpeg == expected);
        assert_eq!(prepared.sample.remaining, budget);

        // Simulate a gap in the first sample. The next sync point needs a
        // different region of the file, but still fits the original budget.
        prepared
            .sample
            .file
            .seek(SeekFrom::Start(prepared.index.anchor.offset))
            .await?;
        prepared
            .sample
            .file
            .write_all(&vec![0; WINDOW as usize])
            .await?;
        let jpeg = prepared.extract(&binary).await.ok_or("alternate capture")?;
        let expected = decode(&binary, File::open(&path).await?, 20_080)
            .await
            .ok_or("alternate reference")?;
        assert!(jpeg == expected);
        assert_eq!(prepared.sample.remaining, 0);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "requires CUX_FRAME_FFMPEG and a Vulkan software device"]
    async fn episode_frame_seek_real_mkv_and_mp4() -> Result<(), Box<dyn std::error::Error>> {
        let binary = PathBuf::from(std::env::var_os("CUX_FRAME_FFMPEG").ok_or("missing ffmpeg")?);
        let temp = tempfile::tempdir()?;
        for ext in ["mkv", "mp4"] {
            let path = temp.path().join(format!("source.{ext}"));
            let status = Command::new(&binary)
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=640x360:rate=15:duration=40",
                    "-threads",
                    "2",
                    "-c:v",
                    "mpeg4",
                    "-q:v",
                    "4",
                    "-g",
                    "15",
                ])
                .arg(&path)
                .status()
                .await?;
            assert!(status.success());
            let input = Input::File(File::open(&path).await?);
            let mut prepared = prepare(input, temp.path(), 73, WINDOW)
                .await
                .ok_or_else(|| format!("cannot prepare {ext}"))?;
            assert_eq!(prepared.index.target_ms, 29_200);
            let jpeg = prepared
                .extract(&binary)
                .await
                .ok_or_else(|| format!("no {ext} frame"))?;
            let reference = decode(&binary, File::open(path).await?, 29_200)
                .await
                .ok_or("no reference")?;
            assert_eq!(jpeg.len(), reference.len(), "{ext}");
            assert!(jpeg == reference);
        }
        Ok(())
    }
}
