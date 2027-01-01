//! Single-frame extraction for the episode maintenance worker only (ADR-061).
mod remote;
use super::{
    background_work::{BackgroundWorkStage, acquire_process_background_work},
    media_container_probe::{mkv, mp4},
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
        Some(data)
    }
}
async fn prepare(input: Input, dir: &Path, percent: u8) -> Option<(File, String)> {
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
    };
    let head = sample.read(0, 2 * MIB).await?;
    let size = sample.size?;
    let (ticks, offset) = if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let (duration, base, cue, stamp) = mkv::frame_index(&head, percent)?;
        let index = sample.read(cue, 2 * MIB).await?;
        let pos = mkv::frame_cluster(&index, base, stamp)?;
        (duration, pos)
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
    if !(1..=7 * 86400 * 10_000_000).contains(&ticks) || offset >= size {
        return None;
    }
    let millis = ticks.checked_mul(i64::from(percent))? / 1_000_000;
    if size > head.len() as u64 {
        sample.read(offset, 16 * MIB).await?;
    }
    sample.file.flush().await.ok()?;
    sample.file.rewind().await.ok()?;
    Some((
        sample.file,
        format!("{}.{:03}", millis / 1000, millis % 1000),
    ))
}

async fn decode(binary: &Path, file: File, position: &str) -> Option<Vec<u8>> {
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
            position,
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
    let (file, position) = timeout(Duration::from_secs(45), async {
        let input = source(db, id).await?;
        prepare(input, dir, percent).await
    })
    .await
    .ok()??;
    decode(&binary, file, &position).await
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
            size: None,
        };
        assert_eq!(sample.read(0, 100).await.as_deref(), Some(&b"fixt"[..]));
        assert!(sample.read(4, 4).await.is_none());
        assert!(FILTER.contains("apply_dolbyvision=1"));
        assert!(FILTER.contains("color_trc=bt709"));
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
            let (sample, position) = prepare(input, temp.path(), 73)
                .await
                .ok_or_else(|| format!("cannot prepare {ext}"))?;
            assert_eq!(position, "29.200");
            let jpeg = decode(&binary, sample, &position)
                .await
                .ok_or_else(|| format!("no {ext} frame"))?;
            let reference = decode(&binary, File::open(path).await?, &position)
                .await
                .ok_or("no reference")?;
            assert_eq!(jpeg.len(), reference.len(), "{ext}");
            assert!(jpeg == reference);
        }
        Ok(())
    }
}
