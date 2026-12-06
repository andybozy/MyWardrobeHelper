use super::{MAX_IMAGE_BYTES, MAX_VIDEO_BYTES};

pub(crate) const MAX_SNIFF_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MediaFormat {
    Jpeg,
    Png,
    Heic,
    Heif,
    Mp4,
    QuickTime,
}

impl MediaFormat {
    pub(crate) fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Heic => "image/heic",
            Self::Heif => "image/heif",
            Self::Mp4 => "video/mp4",
            Self::QuickTime => "video/quicktime",
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Heic => "heic",
            Self::Heif => "heif",
            Self::Mp4 => "mp4",
            Self::QuickTime => "mov",
        }
    }

    pub(crate) fn media_kind(self) -> &'static str {
        if self.is_video() { "video" } else { "image" }
    }

    pub(crate) fn max_size(self) -> usize {
        if self.is_video() {
            MAX_VIDEO_BYTES
        } else {
            MAX_IMAGE_BYTES
        }
    }

    pub(crate) fn is_video(self) -> bool {
        matches!(self, Self::Mp4 | Self::QuickTime)
    }
}

pub(crate) fn detect_media_format(prefix: &[u8]) -> Option<MediaFormat> {
    let prefix = &prefix[..prefix.len().min(MAX_SNIFF_BYTES)];
    if jpeg_header(prefix) {
        return Some(MediaFormat::Jpeg);
    }
    if png_header(prefix) {
        return Some(MediaFormat::Png);
    }
    bmff_format(prefix)
}

pub(super) fn declared_mime_matches(format: MediaFormat, declared: Option<&str>) -> bool {
    declared.is_none_or(|value| {
        let media_type = value.split(';').next().unwrap_or_default().trim();
        media_type.eq_ignore_ascii_case("application/octet-stream")
            || media_type.eq_ignore_ascii_case(format.mime_type())
    })
}

fn jpeg_header(prefix: &[u8]) -> bool {
    let Some(rest) = prefix.strip_prefix(&[0xff, 0xd8, 0xff]) else {
        return false;
    };
    let Some(marker_index) = rest.iter().position(|byte| *byte != 0xff) else {
        return false;
    };
    let [marker, length_high, length_low, ..] = &rest[marker_index..] else {
        return false;
    };
    matches!(marker, 0xc0..=0xcf | 0xdb..=0xfe)
        && u16::from_be_bytes([*length_high, *length_low]) >= 2
}

fn png_header(prefix: &[u8]) -> bool {
    // The first PNG chunk is IHDR, containing thirteen bytes followed by a CRC.
    if prefix.len() < 33 || !prefix.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return false;
    }
    let width = u32::from_be_bytes(prefix[16..20].try_into().expect("checked header length"));
    let height = u32::from_be_bytes(prefix[20..24].try_into().expect("checked header length"));
    let depth = prefix[24];
    let color_type = prefix[25];
    let valid_depth = match color_type {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        2 | 4 | 6 => matches!(depth, 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        _ => false,
    };
    (1..=0x7fff_ffff).contains(&width)
        && (1..=0x7fff_ffff).contains(&height)
        && valid_depth
        && prefix[26] == 0
        && prefix[27] == 0
        && prefix[28] <= 1
}

fn bmff_format(prefix: &[u8]) -> Option<MediaFormat> {
    if prefix.get(4..8)? != b"ftyp" {
        return None;
    }
    let length = u32::from_be_bytes(prefix[..4].try_into().ok()?);
    let (length, header_size) = if length == 1 {
        let extended = u64::from_be_bytes(prefix.get(8..16)?.try_into().ok()?);
        (usize::try_from(extended).ok()?, 16)
    } else {
        (usize::try_from(length).ok()?, 8)
    };
    let payload = prefix.get(header_size..length)?;
    let major = payload.get(..4)?;
    let brands = payload.get(8..)?.chunks_exact(4);
    if !brands.remainder().is_empty() {
        return None;
    }

    if matches!(
        major,
        b"avif"
            | b"avis"
            | b"msf1"
            | b"hevc"
            | b"hevx"
            | b"M4A "
            | b"M4B "
            | b"M4P "
            | b"F4A "
            | b"F4B "
    ) {
        return None;
    }

    // Treat source-specific image and QuickTime brands as more precise than generic MP4 brands.
    let has_brand = |matches: fn(&[u8]) -> bool| matches(major) || brands.clone().any(matches);
    if has_brand(|brand| matches!(brand, b"heic" | b"heix" | b"heim" | b"heis")) {
        Some(MediaFormat::Heic)
    } else if has_brand(|brand| brand == b"mif1") {
        Some(MediaFormat::Heif)
    } else if has_brand(|brand| brand == b"qt  ") {
        Some(MediaFormat::QuickTime)
    } else if has_brand(|brand| {
        matches!(
            brand,
            b"isom"
                | b"iso2"
                | b"iso3"
                | b"iso4"
                | b"iso5"
                | b"iso6"
                | b"iso7"
                | b"iso8"
                | b"iso9"
                | b"avc1"
                | b"dash"
                | b"M4V "
                | b"MSNV"
        ) || brand.starts_with(b"mp4")
    }) {
        Some(MediaFormat::Mp4)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ftyp(major: &[u8; 4], compatible: &[[u8; 4]]) -> Vec<u8> {
        let len = 16 + 4 * compatible.len() as u32;
        let mut bytes = len.to_be_bytes().to_vec();
        bytes.extend_from_slice(b"ftyp");
        bytes.extend_from_slice(major);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        for brand in compatible {
            bytes.extend_from_slice(brand);
        }
        bytes
    }

    #[test]
    fn raster_images_need_a_matching_header() {
        assert_eq!(
            detect_media_format(b"\xff\xd8\xff\xe0\0\x10JFIF\0"),
            Some(MediaFormat::Jpeg)
        );
        assert_eq!(detect_media_format(b"\xff\xd8\xff"), None);
        let mut png = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 144, 119, 83, 222,
        ];
        assert_eq!(detect_media_format(&png), Some(MediaFormat::Png));
        png[23] = 0;
        assert_eq!(detect_media_format(&png), None);
        assert_eq!(detect_media_format(b"GIF89a"), None);
    }

    #[test]
    fn bmff_verifies_box_framing_and_prefers_specific_brands() {
        for (major, compatibles, expected) in [
            (b"isom", &[*b"mif1", *b"heic"][..], Some(MediaFormat::Heic)),
            (b"mif1", &[*b"isom", *b"mp42"][..], Some(MediaFormat::Heif)),
            (b"isom", &[*b"qt  "][..], Some(MediaFormat::QuickTime)),
            (b"iso6", &[][..], Some(MediaFormat::Mp4)),
            (b"mp42", &[*b"isom"][..], Some(MediaFormat::Mp4)),
            (b"M4A ", &[*b"isom", *b"mp42"][..], None),
            (b"avif", &[*b"mif1"][..], None),
            (b"none", &[][..], None),
        ] {
            assert_eq!(detect_media_format(&ftyp(major, compatibles)), expected);
        }

        let mut extended = b"\0\0\0\x01ftyp\0\0\0\0\0\0\0\x18qt  \0\0\0\0".to_vec();
        assert_eq!(detect_media_format(&extended), Some(MediaFormat::QuickTime));
        extended[15] = 40;
        assert_eq!(detect_media_format(&extended), None);

        let mut malformed = ftyp(b"isom", &[*b"mp42"]);
        malformed[3] = 19;
        assert_eq!(detect_media_format(&malformed), None);
        malformed[3] = 24;
        assert_eq!(detect_media_format(&malformed), None);
        malformed[3] = 0;
        assert_eq!(detect_media_format(&malformed), None);
    }

    #[test]
    fn declared_media_type_must_match_verified_format() {
        for allowed in [None, Some(" Image/JPEG "), Some("application/octet-stream")] {
            assert!(declared_mime_matches(MediaFormat::Jpeg, allowed));
        }
        for conflict in [Some(""), Some("image/png"), Some("image/svg+xml")] {
            assert!(!declared_mime_matches(MediaFormat::Jpeg, conflict));
        }
        assert_eq!(MediaFormat::Heic.mime_type(), "image/heic");
        assert_eq!(MediaFormat::Heic.extension(), "heic");
        assert_eq!(MediaFormat::Heic.max_size(), MAX_IMAGE_BYTES);
        assert_eq!(MediaFormat::QuickTime.media_kind(), "video");
        assert_eq!(MediaFormat::QuickTime.extension(), "mov");
        assert_eq!(MediaFormat::QuickTime.max_size(), MAX_VIDEO_BYTES);
    }
}
