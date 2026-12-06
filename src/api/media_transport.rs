use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use axum::body::{Body, BodyDataStream, Bytes};
use axum::extract::multipart::{Field, MultipartError};
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Request};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt, TryStreamExt, stream};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

use crate::error::{AppError, AppResult, MediaError, SecurityError};
use crate::infra::media_storage::{
    CaptionSpool, MAX_ANALYSIS_BODY_BYTES, MAX_BATCH_BYTES, MAX_IMAGE_BYTES, MAX_MEDIA_BODY_BYTES,
    MAX_MEDIA_FILES, MediaStorage, StagedMediaFile, VerifiedMediaFile,
};

const STREAM_CHUNK_BYTES: usize = 32 * 1024;
const CAPTION_MEMORY_BYTES: usize = 64 * 1024;
const CSRF_FIELD: &str = "csrf_token";
const CSRF_PROOF_BYTES: usize = 64;

pub(crate) struct StagedBatch {
    pub files: Vec<StagedMediaFile>,
    pub caption: Option<String>,
}

pub(crate) async fn item_upload(
    request: Request,
    storage: &MediaStorage,
    item_id: &str,
    csrf: Option<&(dyn Fn(&str) -> bool + Sync)>,
) -> AppResult<StagedBatch> {
    let source = BoundedBody::parse(request, MAX_MEDIA_BODY_BYTES).await?;
    read_upload(source, storage, Some(item_id), csrf).await
}

pub(super) async fn analysis_upload(
    request: Request,
    storage: &MediaStorage,
) -> AppResult<StagedMediaFile> {
    let source = BoundedBody::parse(request, MAX_ANALYSIS_BODY_BYTES).await?;
    read_upload(source, storage, None, None)
        .await?
        .files
        .pop()
        .ok_or(AppError::Media(MediaError::InvalidFileCount))
}

async fn read_upload(
    (source, mut multipart): (BoundedBody, Multipart),
    storage: &MediaStorage,
    item_id: Option<&str>,
    csrf: Option<&(dyn Fn(&str) -> bool + Sync)>,
) -> AppResult<StagedBatch> {
    if let Some(verify) = csrf {
        check_csrf(&source, &mut multipart, verify).await?;
    }

    let max_files = if item_id.is_some() {
        MAX_MEDIA_FILES
    } else {
        1
    };
    let mut files = Vec::new();
    let mut caption = None;
    let mut file_bytes = 0;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| source.multipart_error(error))?
    {
        match field.name() {
            Some("file") => {
                if files.len() == max_files {
                    return Err(AppError::Media(MediaError::InvalidFileCount));
                }
                let filename = field.file_name();
                let mime = field.content_type();
                let mut upload = if let Some(item_id) = item_id {
                    storage.begin_upload(item_id, filename, mime).await?
                } else {
                    storage.begin_analysis(filename, mime).await?
                };
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|error| source.multipart_error(error))?
                {
                    file_bytes = add_bytes(file_bytes, chunk.len(), MAX_BATCH_BYTES)?;
                    upload.write_chunk(&chunk).await?;
                }
                files.push(upload.finish().await?);
            }
            Some("caption")
                if item_id.is_some() && caption.is_none() && field.file_name().is_none() =>
            {
                caption = Some(CaptionPart::read(&source, field, storage).await?);
            }
            Some(CSRF_FIELD) if csrf.is_some() => return Err(csrf_invalid()),
            _ => return Err(AppError::Media(MediaError::InvalidMultipart)),
        }
    }
    drop(multipart);
    // Multer stops at the closing boundary. Count and consume any remaining
    // raw bytes before staged files can become visible in the wardrobe.
    let body_bytes = source.drain().await?;
    if item_id.is_none() && body_bytes - file_bytes > MAX_ANALYSIS_BODY_BYTES - MAX_IMAGE_BYTES {
        return Err(AppError::Media(MediaError::TooLarge));
    }
    if files.is_empty() {
        return Err(AppError::Media(MediaError::InvalidFileCount));
    }

    let caption = match caption {
        Some(caption) => Some(caption.into_text().await?),
        None => None,
    };
    Ok(StagedBatch { files, caption })
}

async fn check_csrf(
    source: &BoundedBody,
    multipart: &mut Multipart,
    verify: &(dyn Fn(&str) -> bool + Sync),
) -> AppResult<()> {
    let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|error| source.multipart_error(error))?
    else {
        return Err(csrf_invalid());
    };
    if field.name() != Some(CSRF_FIELD) || field.file_name().is_some() {
        return Err(csrf_invalid());
    }
    let mut proof = [0; CSRF_PROOF_BYTES];
    let mut used = 0;
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|error| source.multipart_error(error))?
    {
        let end = used + chunk.len();
        if end > proof.len() {
            return Err(csrf_invalid());
        }
        proof[used..end].copy_from_slice(&chunk);
        used = end;
    }
    if std::str::from_utf8(&proof[..used]).is_ok_and(verify) {
        Ok(())
    } else {
        Err(csrf_invalid())
    }
}

fn csrf_invalid() -> AppError {
    AppError::Security(SecurityError::Forbidden)
}

enum CaptionPart {
    Memory(Vec<u8>),
    Disk { spool: CaptionSpool, len: usize },
}

impl CaptionPart {
    async fn read(
        source: &BoundedBody,
        mut field: Field<'_>,
        storage: &MediaStorage,
    ) -> AppResult<Self> {
        let mut caption = Self::Memory(Vec::new());
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|error| source.multipart_error(error))?
        {
            match &mut caption {
                Self::Memory(bytes) if bytes.len() + chunk.len() <= CAPTION_MEMORY_BYTES => {
                    bytes.extend_from_slice(&chunk);
                }
                Self::Memory(bytes) => {
                    let mut spool = storage.caption_spool().await?;
                    spool.file.write_all(bytes).await.map_err(caption_io)?;
                    spool.file.write_all(&chunk).await.map_err(caption_io)?;
                    caption = Self::Disk {
                        spool,
                        len: bytes.len() + chunk.len(),
                    };
                }
                Self::Disk { spool, len } => {
                    spool.file.write_all(&chunk).await.map_err(caption_io)?;
                    *len += chunk.len();
                }
            }
        }
        Ok(caption)
    }

    async fn into_text(self) -> AppResult<String> {
        let bytes = match self {
            Self::Memory(bytes) => bytes,
            Self::Disk { mut spool, len } => {
                spool.file.flush().await.map_err(caption_io)?;
                spool.file.rewind().await.map_err(caption_io)?;
                let mut bytes = Vec::with_capacity(len);
                (&mut spool.file)
                    .take(len as u64)
                    .read_to_end(&mut bytes)
                    .await
                    .map_err(caption_io)?;
                if bytes.len() != len {
                    return Err(caption_io(io::Error::from(io::ErrorKind::UnexpectedEof)));
                }
                bytes
            }
        };
        String::from_utf8(bytes).map_err(|_| AppError::Media(MediaError::InvalidMultipart))
    }
}

fn caption_io(error: io::Error) -> AppError {
    AppError::io("write or read a staged media caption", error)
}

fn add_bytes(current: usize, chunk: usize, maximum: usize) -> AppResult<usize> {
    current
        .checked_add(chunk)
        .filter(|total| *total <= maximum)
        .ok_or(AppError::Media(MediaError::TooLarge))
}

#[derive(Clone)]
struct BoundedBody(Arc<Mutex<RawBody>>);

struct RawBody {
    stream: BodyDataStream,
    buffered: Bytes,
    count: usize,
    limit: usize,
    failure: Option<MediaError>,
}

impl BoundedBody {
    async fn parse(request: Request, limit: usize) -> AppResult<(Self, Multipart)> {
        if let Some(value) = request.headers().get(header::CONTENT_LENGTH) {
            let length = value
                .to_str()
                .ok()
                .and_then(|length| range_number(length).ok())
                .ok_or(AppError::Media(MediaError::InvalidMultipart))?;
            if length > limit as u64 {
                return Err(AppError::Media(MediaError::TooLarge));
            }
        }

        let (parts, body) = request.into_parts();
        let body = Self(Arc::new(Mutex::new(RawBody {
            stream: body.into_data_stream(),
            buffered: Bytes::new(),
            count: 0,
            limit,
            failure: None,
        })));
        let mut request = Request::from_parts(parts, Body::from_stream(body.stream()));
        DefaultBodyLimit::disable().apply(&mut request);
        let multipart = Multipart::from_request(request, &())
            .await
            .map_err(|_| AppError::Media(MediaError::InvalidMultipart))?;
        Ok((body, multipart))
    }

    fn stream(&self) -> BoundedStream {
        BoundedStream {
            source: self.clone(),
            yield_next: false,
        }
    }

    fn multipart_error(&self, error: MultipartError) -> AppError {
        AppError::Media(
            self.0
                .lock()
                .expect("upload body source")
                .failure
                .unwrap_or(if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    MediaError::TooLarge
                } else {
                    MediaError::InvalidMultipart
                }),
        )
    }

    async fn drain(&self) -> AppResult<usize> {
        let mut chunks = self.stream();
        while let Some(result) = chunks.next().await {
            if result.is_err() {
                break;
            }
        }
        let source = self.0.lock().expect("upload body source");
        match source.failure {
            Some(error) => Err(AppError::Media(error)),
            None => Ok(source.count),
        }
    }
}

struct BoundedStream {
    source: BoundedBody,
    yield_next: bool,
}

impl Stream for BoundedStream {
    type Item = Result<Bytes, io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // Multer drains all ready input while polling a field. Yield between
        // small chunks to keep its internal buffer independent of part size.
        if std::mem::take(&mut self.yield_next) {
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        let next = self
            .source
            .0
            .lock()
            .expect("upload body source")
            .poll_chunk(cx);
        self.yield_next = matches!(next, Poll::Ready(Some(Ok(_))));
        next
    }
}

impl RawBody {
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Bytes, io::Error>>> {
        if self.failure.is_some() {
            return Poll::Ready(None);
        }
        if self.buffered.is_empty() {
            match Pin::new(&mut self.stream).poll_next(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    let Ok(count) = add_bytes(self.count, bytes.len(), self.limit) else {
                        return self.fail(MediaError::TooLarge);
                    };
                    self.count = count;
                    self.buffered = bytes;
                }
                Poll::Ready(Some(Err(_))) => return self.fail(MediaError::InvalidMultipart),
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
        let size = self.buffered.len().min(STREAM_CHUNK_BYTES);
        Poll::Ready(Some(Ok(self.buffered.split_to(size))))
    }

    fn fail(&mut self, error: MediaError) -> Poll<Option<Result<Bytes, io::Error>>> {
        self.failure = Some(error);
        Poll::Ready(Some(Err(io::Error::other("media body rejected"))))
    }
}

pub(crate) async fn download(media: VerifiedMediaFile, headers: &HeaderMap) -> AppResult<Response> {
    let VerifiedMediaFile {
        mut file,
        file_size_bytes: size,
        format,
    } = media;
    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(format.mime_type()),
    );
    response_headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    response_headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    response_headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );

    let range = if format.is_video() {
        response_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        match video_range(headers, size) {
            Ok(range) => range,
            Err(()) => {
                response_headers.insert(
                    header::CONTENT_RANGE,
                    range_header(format!("bytes */{size}"))?,
                );
                return Ok((
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    response_headers,
                    Body::empty(),
                )
                    .into_response());
            }
        }
    } else {
        None
    };
    let (status, start, length) = if let Some((start, end)) = range {
        response_headers.insert(
            header::CONTENT_RANGE,
            range_header(format!("bytes {start}-{end}/{size}"))?,
        );
        (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
    } else {
        (StatusCode::OK, 0, size)
    };
    response_headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    file.seek(io::SeekFrom::Start(start))
        .await
        .map_err(|error| AppError::io("seek verified media", error))?;
    let body = Body::from_stream(ReaderStream::with_capacity(
        file.take(length),
        STREAM_CHUNK_BYTES,
    ));
    Ok((status, response_headers, body).into_response())
}

fn range_header(value: String) -> AppResult<HeaderValue> {
    HeaderValue::from_str(&value).map_err(|_| AppError::config("could not construct Content-Range"))
}

fn video_range(headers: &HeaderMap, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let mut values = headers.get_all(header::RANGE).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() || size == 0 {
        return Err(());
    }
    let (unit, selector) = value.to_str().map_err(|_| ())?.split_once('=').ok_or(())?;
    if !unit.eq_ignore_ascii_case("bytes") || selector.contains(',') {
        return Err(());
    }
    let (first, last) = selector.trim().split_once('-').ok_or(())?;
    if first.is_empty() {
        let suffix = range_number(last)?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(Some((size.saturating_sub(suffix), size - 1)));
    }
    let start = range_number(first)?;
    let end = if last.is_empty() {
        size - 1
    } else {
        range_number(last)?.min(size - 1)
    };
    if start > end {
        return Err(());
    }
    Ok(Some((start, end)))
}

fn range_number(value: &str) -> Result<u64, ()> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(());
    }
    Ok(value.bytes().fold(0_u64, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(u64::from(digit - b'0'))
    }))
}

pub(super) fn created_body(metadata_prefixes: Vec<Vec<u8>>, caption: Option<String>) -> Body {
    let caption = Arc::new(caption);
    let rows = stream::iter(metadata_prefixes.into_iter().enumerate())
        .flat_map(move |(index, prefix)| media_row(index, prefix, caption.clone()));
    media_array(rows)
}

pub(super) fn list_body(list: crate::services::ItemMediaListing) -> Body {
    let rows = stream::try_unfold((list, 0), |(mut list, index)| async move {
        let Some(mut media) = list.next().await.map_err(|_| listing_io())? else {
            return Ok::<_, io::Error>(None);
        };
        let caption = Arc::new(media.caption.take());
        let prefix = super::media_metadata_prefix(media).map_err(|_| listing_io())?;
        Ok(Some((media_row(index, prefix, caption), (list, index + 1))))
    });
    media_array(rows.try_flatten())
}

fn listing_io() -> io::Error {
    io::Error::other("could not stream item media metadata")
}

fn media_array(rows: impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static) -> Body {
    Body::from_stream(
        json_chunk(Bytes::from_static(br#"{"media":["#))
            .chain(rows)
            .chain(json_chunk(Bytes::from_static(b"]}"))),
    )
}

fn media_row(
    index: usize,
    mut prefix: Vec<u8>,
    caption: Arc<Option<String>>,
) -> impl Stream<Item = Result<Bytes, io::Error>> {
    if index != 0 {
        prefix.insert(0, b',');
    }
    let chunks = CaptionChunks {
        text: caption,
        position: Some(0),
        started: false,
    };
    json_chunk(Bytes::from(prefix))
        .chain(stream::unfold(chunks, |mut chunks| async move {
            chunks.next_part().map(|bytes| (Ok(bytes), chunks))
        }))
        .chain(json_chunk(Bytes::from_static(b"}")))
}

fn json_chunk(bytes: Bytes) -> impl Stream<Item = Result<Bytes, io::Error>> {
    futures_util::stream::once(async move { Ok(bytes) })
}

struct CaptionChunks {
    text: Arc<Option<String>>,
    position: Option<usize>,
    started: bool,
}

impl CaptionChunks {
    fn next_part(&mut self) -> Option<Bytes> {
        if !self.started {
            self.started = true;
            return Some(if self.text.is_some() {
                Bytes::from_static(b"\"")
            } else {
                Bytes::from_static(b"null")
            });
        }
        let text = self.text.as_ref().as_ref()?;
        let pos = self.position?;
        if pos == text.len() {
            self.position = None;
            return Some(Bytes::from_static(b"\""));
        }

        let mut end = (pos + STREAM_CHUNK_BYTES).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.position = Some(end);
        // Escape only a small portion of the one shared caption at a time.
        let escaped =
            serde_json::to_string(&text[pos..end]).expect("string slices always serialize");
        let bytes = Bytes::from(escaped);
        Some(bytes.slice(1..bytes.len() - 1))
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use futures_util::stream;
    use serde_json::{Value, json};

    use super::*;

    fn multipart_request(input: Body) -> Request {
        Request::builder()
            .header(
                header::CONTENT_TYPE,
                "multipart/form-data; boundary=fixture",
            )
            .body(input)
            .unwrap()
    }

    #[tokio::test]
    async fn raw_wire_count_is_inclusive_and_includes_chunked_epilogue() {
        let multipart_bytes = Bytes::from_static(
            b"--fixture\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\nabc\r\n--fixture--\r\n",
        );
        let epilogue = Bytes::from_static(b"extra framing");
        let body_size = multipart_bytes.len() + epilogue.len();

        for limit in [body_size, body_size - 1] {
            let input = Body::from_stream(stream::iter([
                Ok::<_, io::Error>(multipart_bytes.clone()),
                Ok(epilogue.clone()),
            ]));
            let (source, mut multipart) = BoundedBody::parse(multipart_request(input), limit)
                .await
                .unwrap();
            let parsed = async {
                let field = multipart.next_field().await?.expect("fixture has one part");
                assert_eq!(field.bytes().await?, "abc");
                assert!(multipart.next_field().await?.is_none());
                Ok::<_, MultipartError>(())
            }
            .await;
            if limit == body_size {
                parsed.unwrap();
            } else if let Err(error) = parsed {
                assert!(matches!(
                    source.multipart_error(error),
                    AppError::Media(MediaError::TooLarge)
                ));
            }
            drop(multipart);
            if limit == body_size {
                assert_eq!(source.drain().await.unwrap(), limit);
            } else {
                assert!(matches!(
                    source.drain().await,
                    Err(AppError::Media(MediaError::TooLarge))
                ));
            }
        }
    }

    #[tokio::test]
    async fn raw_body_stream_splits_ready_input_and_tracks_interruptions() {
        let frame = Bytes::from(vec![b'x'; STREAM_CHUNK_BYTES * 3 + 5]);
        let input = Body::from_stream(stream::iter([
            Ok(frame),
            Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
        ]));
        let (source, multipart) = BoundedBody::parse(multipart_request(input), usize::MAX)
            .await
            .unwrap();
        drop(multipart);
        let mut reader = source.stream();
        for size in [
            STREAM_CHUNK_BYTES,
            STREAM_CHUNK_BYTES,
            STREAM_CHUNK_BYTES,
            5,
        ] {
            assert_eq!(reader.next().await.unwrap().unwrap().len(), size);
        }
        assert!(reader.next().await.unwrap().is_err());
        assert!(matches!(
            source.drain().await,
            Err(AppError::Media(MediaError::InvalidMultipart))
        ));
    }

    #[tokio::test]
    async fn caption_is_escaped_without_reserializing_all_media_records_together() {
        let metadata = vec![
            br#"{"id":"a","caption":"#.to_vec(),
            br#"{"id":"b","caption":"#.to_vec(),
        ];
        let body = created_body(metadata.clone(), None);
        let body = to_bytes(body, 1024).await.unwrap();
        let actual: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            actual,
            json!({"media":[{"id":"a","caption":null},{"id":"b","caption":null}]})
        );

        let caption = format!("{}🔖 \"\\\"\n\t\u{0}尾", "a".repeat(STREAM_CHUNK_BYTES - 1));
        let body = created_body(metadata, Some(caption.clone()));
        let body = to_bytes(body, STREAM_CHUNK_BYTES * 3).await.unwrap();
        let actual: Value = serde_json::from_slice(&body).unwrap();
        assert!(actual["media"][0]["caption"].as_str() == Some(caption.as_str()));
        assert!(actual["media"][1]["caption"].as_str() == Some(caption.as_str()));
    }

    #[test]
    fn video_ranges_allow_one_satisfiable_selection_only() {
        for (request, expected) in [
            ("bytes=0-8", Ok(Some((0, 8)))),
            ("bytes=0-99", Ok(Some((0, 9)))),
            ("bytes=8-", Ok(Some((8, 9)))),
            ("bytes=-3", Ok(Some((7, 9)))),
            ("bytes=-100", Ok(Some((0, 9)))),
            ("bytes=-0", Err(())),
            ("bytes=9-8", Err(())),
            ("bytes=10-", Err(())),
            ("bytes=0-1,5-9", Err(())),
            ("bytes=1-2, ", Err(())),
            ("items=0-1", Err(())),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::RANGE, HeaderValue::from_static(request));
            assert_eq!(video_range(&headers, 10), expected, "{request}");
        }
        assert_eq!(video_range(&HeaderMap::new(), 10), Ok(None));
    }
}
