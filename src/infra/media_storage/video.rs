use std::io::SeekFrom;

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::error::{AppError, AppResult, MediaError};

const MAX_BOXES: usize = 4096;

pub(super) fn looks_like_classic_quicktime(prefix: &[u8]) -> bool {
    let Some(header) = prefix.first_chunk::<8>() else {
        return false;
    };
    let length = u32::from_be_bytes(header[..4].try_into().expect("four-byte box size"));
    let kind = &header[4..];
    match (kind, length) {
        (b"wide", 8) | (b"moov" | b"mdat", 0) => true,
        (b"moov" | b"mdat", 1) => prefix.get(8..16).is_some_and(|len| {
            u64::from_be_bytes(len.try_into().expect("extended box size")) >= 16
        }),
        (b"moov" | b"mdat", 8..) => true,
        _ => false,
    }
}

pub(super) async fn verify_video(
    file: &mut tokio::fs::File,
    file_size: u64,
    classic: bool,
) -> AppResult<()> {
    let mut pending = vec![(0, file_size, 0)];
    let mut video_track = false;
    let mut media_data = false;
    let mut budget = MAX_BOXES;
    while let Some((mut offset, end, depth)) = pending.pop() {
        while offset < end {
            budget = budget.checked_sub(1).ok_or(MediaError::UnsupportedType)?;
            let atom = read_box(file, offset, end).await?;
            match (depth, &atom.kind) {
                (0, b"mdat") => media_data |= atom.data < atom.end,
                (0, b"moov") | (1, b"trak") | (2, b"mdia") => {
                    pending.push((atom.data, atom.end, depth + 1));
                }
                (3, b"hdlr") if atom.end - atom.data >= 12 => {
                    let handler = read_at::<8>(file, atom.data + 4).await?;
                    video_track |=
                        &handler[4..] == b"vide" && (!classic || &handler[..4] == b"mhlr");
                }
                _ => (),
            }
            if video_track && media_data {
                return Ok(());
            }
            offset = atom.end;
        }
    }
    Err(MediaError::UnsupportedType.into())
}

struct MediaBox {
    kind: [u8; 4],
    data: u64,
    end: u64,
}

async fn read_box(file: &mut tokio::fs::File, offset: u64, limit: u64) -> AppResult<MediaBox> {
    let available = limit - offset;
    if available < 8 {
        return Err(MediaError::UnsupportedType.into());
    }
    let header = read_at::<8>(file, offset).await?;
    let short = u32::from_be_bytes(header[..4].try_into().expect("four-byte box size"));
    let kind = header[4..].try_into().expect("four-byte box type");
    let (length, header_size) = match short {
        0 => (available, 8),
        1 if available >= 16 => (u64::from_be_bytes(read_at(file, offset + 8).await?), 16),
        1 => return Err(MediaError::UnsupportedType.into()),
        _ => (u64::from(short), 8),
    };
    if length < header_size || length > available {
        return Err(MediaError::UnsupportedType.into());
    }
    Ok(MediaBox {
        kind,
        data: offset + header_size,
        end: offset + length,
    })
}

async fn read_at<const N: usize>(file: &mut tokio::fs::File, offset: u64) -> AppResult<[u8; N]> {
    file.seek(SeekFrom::Start(offset))
        .await
        .map_err(|error| AppError::io("seek media container", error))?;
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)
        .await
        .map_err(|error| AppError::io("read media container structure", error))?;
    Ok(bytes)
}
