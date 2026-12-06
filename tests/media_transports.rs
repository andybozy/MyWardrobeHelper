mod support;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Command;
use std::time::Duration;
use std::{future::poll_fn, io};

use axum::body::{Body, HttpBody, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use serde_json::{Value, json};
use support::{Rest, Sandbox};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

const MIB: usize = 1_048_576;
const IMAGE_LIMIT: usize = 20 * MIB;
const VIDEO_LIMIT: usize = 128 * MIB;
const FILES_LIMIT: usize = 256 * MIB;
const BODY_LIMIT: usize = 257 * MIB;
const BOUNDARY: &str = "wardrobe-media-fixture";
const WRITE_CHUNK: usize = 65_536;
const PNG: &[u8] = include_bytes!("fixtures/media/swatch.png");
const JPG: &[u8] = include_bytes!("fixtures/media/swatch.jpg");
const HEIC: &[u8] = include_bytes!("fixtures/media/swatch.heic");
const TIFF: &[u8] = include_bytes!("fixtures/media/swatch.tiff");
const MP4: &[u8] = include_bytes!("fixtures/media/clip.mp4");
const MOV: &[u8] = include_bytes!("fixtures/media/clip.mov");
const HTML: &[u8] = b"<!doctype html><title>Synthetic fixture</title>";

enum Piece {
    Bytes(Vec<u8>),
    Repeat { byte: u8, len: usize },
}

impl Piece {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Repeat { len, .. } => *len,
        }
    }

    async fn write_chunked(self, stream: &mut BufWriter<TcpStream>) -> io::Result<()> {
        match self {
            Self::Bytes(bytes) => {
                for chunk in bytes.chunks(WRITE_CHUNK) {
                    write_http_chunk(stream, chunk).await?;
                }
            }
            Self::Repeat { byte, len } => {
                let buffer = vec![byte; WRITE_CHUNK];
                let mut remaining = len;
                while remaining > 0 {
                    let amount = remaining.min(buffer.len());
                    write_http_chunk(stream, &buffer[..amount]).await?;
                    remaining -= amount;
                }
            }
        }
        Ok(())
    }
}

async fn write_http_chunk(stream: &mut BufWriter<TcpStream>, data: &[u8]) -> io::Result<()> {
    stream
        .write_all(format!("{:x}\r\n", data.len()).as_bytes())
        .await?;
    stream.write_all(data).await?;
    stream.write_all(b"\r\n").await
}

#[derive(Default)]
struct Multipart(Vec<Piece>);

impl Multipart {
    fn file(&mut self, filename: &str, mime: Option<&str>, pieces: Vec<Piece>) {
        self.bytes(format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n"
        ));
        if let Some(mime) = mime {
            self.bytes(format!("Content-Type: {mime}\r\n"));
        }
        self.bytes(b"\r\n");
        self.0.extend(pieces);
        self.bytes(b"\r\n");
    }

    fn small_file(&mut self, filename: &str, mime: Option<&str>, bytes: &[u8]) {
        self.file(filename, mime, vec![Piece::Bytes(bytes.to_vec())]);
    }

    fn caption(&mut self, text: &str) {
        self.bytes(format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\n{text}\r\n"
        ));
    }

    fn bytes(&mut self, bytes: impl Into<Vec<u8>>) {
        self.0.push(Piece::Bytes(bytes.into()));
    }

    fn close(&mut self) {
        self.bytes(format!("--{BOUNDARY}--\r\n"));
    }

    fn pad_to(&mut self, length: usize) {
        let used: usize = self.0.iter().map(Piece::len).sum();
        self.0.push(Piece::Repeat {
            byte: b' ',
            len: length.checked_sub(used).unwrap(),
        });
    }
}

fn png_with_size(size: usize) -> Vec<Piece> {
    // Add a valid tEXt chunk immediately before IEND. This keeps the padded
    // file decodable and avoids holding the 20 MiB payload in memory.
    let len = size - PNG.len() - 12;
    let text_keyword = b"Comment\0";
    let filler = len - text_keyword.len();
    let mut prefix = PNG[..PNG.len() - 12].to_vec();
    prefix.extend(u32::try_from(len).unwrap().to_be_bytes());
    prefix.extend(b"tEXt");
    prefix.extend(text_keyword);
    let mut table = [0; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut state = index as u32;
        for _ in 0..8 {
            state = (state >> 1) ^ ((state & 1).wrapping_neg() & 0xedb8_8320);
        }
        *entry = state;
    }
    let crc = b"tEXt"
        .iter()
        .chain(text_keyword)
        .copied()
        .chain(std::iter::repeat_n(b' ', filler))
        .fold(u32::MAX, |crc, byte| {
            (crc >> 8) ^ table[((crc as u8) ^ byte) as usize]
        });
    let mut suffix = (!crc).to_be_bytes().to_vec();
    suffix.extend(&PNG[PNG.len() - 12..]);
    vec![
        Piece::Bytes(prefix),
        Piece::Repeat {
            byte: b' ',
            len: filler,
        },
        Piece::Bytes(suffix),
    ]
}

fn mp4_with_size(size: usize) -> Vec<Piece> {
    // A free atom adds bounded-memory padding to a playable MP4.
    let free_size = size - MP4.len();
    let mut prefix = MP4.to_vec();
    prefix.extend(u32::try_from(free_size).unwrap().to_be_bytes());
    prefix.extend(b"free");
    vec![
        Piece::Bytes(prefix),
        Piece::Repeat {
            byte: 0,
            len: free_size - 8,
        },
    ]
}

struct MediaFixture {
    server: JoinHandle<()>,
    address: SocketAddr,
    rest: Rest,
    item_id: String,
    data: PathBuf,
    _sandbox: Sandbox,
}

impl MediaFixture {
    async fn new() -> Self {
        let sandbox = Sandbox::new();
        let context = sandbox.context().await;
        let data = context.config.data_dir.clone();
        let rest = Rest::new(context).await;
        let item = rest
            .json(
                "POST",
                "/items",
                json!({"name":"Synthetic media test item"}),
                StatusCode::CREATED,
            )
            .await;
        let item_id = item["id"].as_str().unwrap().to_string();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = rest.router.clone();
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });

        Self {
            server,
            address,
            rest,
            item_id,
            data,
            _sandbox: sandbox,
        }
    }

    fn relative_upload(&self) -> String {
        format!("/items/{}/media", self.item_id)
    }

    fn item_directory(&self) -> PathBuf {
        self.data.join("media/items").join(&self.item_id)
    }

    async fn start_upload(&self, relative_path: &str) -> BufWriter<TcpStream> {
        let socket = TcpStream::connect(self.address).await.unwrap();
        let mut stream = BufWriter::with_capacity(2 * WRITE_CHUNK, socket);
        let auth = &self.rest.lease.session_token;
        let headers = format!(
            "POST /api/v1{relative_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {auth}\r\nContent-Type: multipart/form-data; boundary={BOUNDARY}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            self.address
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        stream
    }

    async fn upload(&self, multipart: Multipart, status: StatusCode) -> Value {
        self.upload_to(&self.relative_upload(), multipart, status)
            .await
    }

    async fn upload_to(
        &self,
        relative_path: &str,
        multipart: Multipart,
        status: StatusCode,
    ) -> Value {
        self.heartbeat().await;
        let transfer = async {
            let mut stream = self.start_upload(relative_path).await;
            // HTTP can send an early rejection while the upload is still in progress.
            // In that case, read the status before deciding whether writing failed.
            let writing: io::Result<()> = async {
                for piece in multipart.0 {
                    piece.write_chunked(&mut stream).await?;
                }
                stream.write_all(b"0\r\n\r\n").await?;
                stream.flush().await
            }
            .await;
            let response = read_upload_response(stream.into_inner(), status).await;
            if status.is_success() {
                writing.unwrap();
            }
            response
        };
        let keep_alive = async {
            loop {
                sleep(Duration::from_secs(30)).await;
                self.heartbeat().await;
            }
        };
        tokio::select! {
            result = timeout(Duration::from_secs(60), transfer) => {
                result.expect("media transport timed out")
            }
            () = keep_alive => unreachable!("fixture lease renewal loop finished"),
        }
    }

    async fn heartbeat(&self) {
        let session_id = &self.rest.lease.session.id;
        self.rest
            .json(
                "POST",
                &format!("/device-sessions/{session_id}/heartbeat"),
                json!({}),
                StatusCode::OK,
            )
            .await;
    }

    async fn list(&self) -> Value {
        self.rest
            .json("GET", &self.relative_upload(), Value::Null, StatusCode::OK)
            .await
    }

    fn files(&self) -> Vec<PathBuf> {
        match std::fs::read_dir(self.item_directory()) {
            Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("read media fixture directory: {error}"),
        }
    }

    async fn assert_empty(&self) {
        assert_eq!(self.list().await["media"], json!([]));
        assert!(self.files().is_empty(), "{:?}", self.files());
    }

    async fn fetch(&self, path: &str, range: Option<&str>) -> Response {
        let mut request = self.rest.request("GET", path);
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        self.rest
            .router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }
}

impl Drop for MediaFixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn read_upload_response(stream: TcpStream, status: StatusCode) -> Value {
    let mut reply = Vec::new();
    let read = stream.take(65_536).read_to_end(&mut reply).await;
    if let Err(error) = read {
        assert!(
            error.kind() == io::ErrorKind::ConnectionReset && !reply.is_empty(),
            "read upload response: {error}"
        );
    }
    let boundary = reply
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("complete HTTP response headers");
    let headers = std::str::from_utf8(&reply[..boundary]).unwrap();
    let code = headers
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let mut body = &reply[boundary + 4..];
    let decoded;
    if headers
        .lines()
        .any(|line| line.eq_ignore_ascii_case("transfer-encoding: chunked"))
    {
        decoded = decode_chunks(body);
        body = &decoded;
    }
    assert_eq!(code, status.as_u16(), "{}", String::from_utf8_lossy(body));
    serde_json::from_slice(body).expect("JSON media response")
}

fn decode_chunks(mut body: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::new();
    loop {
        let header_end = body.windows(2).position(|bytes| bytes == b"\r\n").unwrap();
        let size = std::str::from_utf8(&body[..header_end]).unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        body = &body[header_end + 2..];
        if size == 0 {
            return decoded;
        }

        decoded.extend(&body[..size]);
        assert_eq!(&body[size..size + 2], b"\r\n");
        body = &body[size + 2..];
    }
}

fn assert_code(response: &Value, code: &str) {
    assert_eq!(response["error"]["code"], code, "{response}");
}

#[tokio::test]
async fn request_limit_counts_all_file_bytes_and_trailing_chunked_epilogue() {
    let fixture = MediaFixture::new().await;
    let mut over_files = Multipart::default();
    for index in 0..2 {
        over_files.file(
            &format!("full-{index}.mp4"),
            Some("video/mp4"),
            mp4_with_size(VIDEO_LIMIT),
        );
    }
    over_files.small_file("excess.png", Some("image/png"), PNG);
    over_files.close();
    assert_code(
        &fixture
            .upload(over_files, StatusCode::PAYLOAD_TOO_LARGE)
            .await,
        "MEDIA_TOO_LARGE",
    );
    fixture.assert_empty().await;

    let mut over_body = Multipart::default();
    over_body.small_file("small.png", Some("image/png"), PNG);
    over_body.close();
    over_body.pad_to(BODY_LIMIT + 1);
    assert_code(
        &fixture
            .upload(over_body, StatusCode::PAYLOAD_TOO_LARGE)
            .await,
        "MEDIA_TOO_LARGE",
    );
    fixture.assert_empty().await;

    for delta in [1, 0] {
        let mut upload = Multipart::default();
        for (index, bytes) in [VIDEO_LIMIT, VIDEO_LIMIT - delta].into_iter().enumerate() {
            upload.file(
                &format!("video-{index}.mp4"),
                Some("video/mp4"),
                mp4_with_size(bytes),
            );
        }
        upload.close();
        upload.pad_to(BODY_LIMIT - delta);
        let created = fixture.upload(upload, StatusCode::CREATED).await;
        assert_eq!(created["media"][0]["file_size_bytes"], VIDEO_LIMIT);
        assert_eq!(created["media"][1]["file_size_bytes"], VIDEO_LIMIT - delta);
        assert_eq!(
            created["media"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| file["file_size_bytes"].as_u64().unwrap())
                .sum::<u64>(),
            (FILES_LIMIT - delta) as u64
        );
    }
    let listed = fixture.list().await;
    assert_eq!(listed["media"].as_array().unwrap().len(), 4);
    assert_eq!(fixture.files().len(), 4);

    let media = &listed["media"][0];
    let path = format!("/{}", media["relative_file_path"].as_str().unwrap());
    let response = fixture.fetch(&path, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let mut downloaded = 0;
    while let Some(frame) = poll_fn(|context| Pin::new(&mut body).poll_frame(context)).await {
        let data = frame.unwrap().into_data().expect("video data frame");
        assert!(
            data.len() <= 4 * WRITE_CHUNK,
            "video frame exceeded 256 KiB"
        );
        downloaded += data.len();
    }
    assert_eq!(
        downloaded,
        media["file_size_bytes"].as_u64().unwrap() as usize
    );
}

#[tokio::test]
async fn per_file_limits_are_inclusive_and_count_has_a_stable_error() {
    let fixture = MediaFixture::new().await;

    for (name, body) in [
        ("huge.png", png_with_size(IMAGE_LIMIT + 1)),
        ("huge.mp4", mp4_with_size(VIDEO_LIMIT + 1)),
    ] {
        let mut upload = Multipart::default();
        upload.file(name, None, body);
        upload.close();
        assert_code(
            &fixture.upload(upload, StatusCode::PAYLOAD_TOO_LARGE).await,
            "MEDIA_TOO_LARGE",
        );
        fixture.assert_empty().await;
    }

    for count in [0, 9] {
        let mut upload = Multipart::default();
        upload.caption("Count fixture");
        for index in 0..count {
            upload.small_file(&format!("image-{index}.png"), None, PNG);
        }
        upload.close();
        assert_code(
            &fixture.upload(upload, StatusCode::BAD_REQUEST).await,
            "INVALID_FILE_COUNT",
        );
        fixture.assert_empty().await;
    }

    for bytes in [IMAGE_LIMIT - 1, IMAGE_LIMIT] {
        let mut upload = Multipart::default();
        upload.file("padded.png", None, png_with_size(bytes));
        upload.close();
        let created = fixture.upload(upload, StatusCode::CREATED).await;
        assert_eq!(created["media"][0]["file_size_bytes"], bytes);
    }

    let mut full = Multipart::default();
    for index in 0..8 {
        full.small_file(&format!("image-{index}.png"), None, PNG);
    }
    full.close();
    let created = fixture.upload(full, StatusCode::CREATED).await;
    assert_eq!(created["media"].as_array().unwrap().len(), 8);
    assert_eq!(fixture.files().len(), 10);
}

#[tokio::test]
async fn invalid_content_and_malformed_multipart_do_not_publish_any_files() {
    let fixture = MediaFixture::new().await;
    for (filename, mime, bytes) in [
        ("looks-like-photo.png", "image/png", HTML),
        ("valid-but-unsupported.tiff", "image/tiff", TIFF),
        ("mismatched.png", "image/png", JPG),
    ] {
        let mut upload = Multipart::default();
        upload.small_file("valid-first.png", Some("image/png"), PNG);
        upload.small_file(filename, Some(mime), bytes);
        upload.close();
        assert_code(
            &fixture
                .upload(upload, StatusCode::UNSUPPORTED_MEDIA_TYPE)
                .await,
            "UNSUPPORTED_MEDIA_TYPE",
        );
        fixture.assert_empty().await;
    }

    let mut malformed = Multipart::default();
    malformed.small_file("valid-first.png", Some("image/png"), PNG);
    malformed.bytes(format!("--{BOUNDARY}\r\nunterminated headers"));
    assert_code(
        &fixture.upload(malformed, StatusCode::BAD_REQUEST).await,
        "INVALID_MULTIPART",
    );
    fixture.assert_empty().await;
}

#[tokio::test]
async fn disconnect_after_a_completed_part_drops_private_staging() {
    let fixture = MediaFixture::new().await;
    let mut multipart = Multipart::default();
    multipart.small_file("completed.png", Some("image/png"), PNG);
    multipart.small_file("incomplete.jpg", Some("image/jpeg"), JPG);
    let mut stream = fixture.start_upload(&fixture.relative_upload()).await;
    for piece in multipart.0 {
        piece.write_chunked(&mut stream).await.unwrap();
    }
    stream.flush().await.unwrap();

    timeout(Duration::from_secs(5), async {
        while fixture.files().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the client must disconnect after staging starts");
    assert_eq!(fixture.list().await["media"], json!([]));

    stream.shutdown().await.unwrap();
    let _ = timeout(
        Duration::from_secs(5),
        stream
            .into_inner()
            .take(65_536)
            .read_to_end(&mut Vec::new()),
    )
    .await
    .expect("server did not close the interrupted request");
    timeout(Duration::from_secs(5), async {
        while !fixture.files().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("cancelled upload did not remove staged files");
    fixture.assert_empty().await;
}

#[test]
fn photo_analysis_rejects_excess_overhead_before_starting_any_process() {
    const ISOLATED_PATH: &str = "MWH_MEDIA_ANALYSIS_FIXTURE";
    if let Some(path) = std::env::var_os(ISOLATED_PATH) {
        assert_eq!(std::env::var_os("PATH").as_ref(), Some(&path));
        assert_eq!(std::fs::read_dir(path).unwrap().count(), 0);
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let fixture = MediaFixture::new().await;
            let mut analysis = Multipart::default();
            analysis.small_file("valid-photo.png", Some("image/png"), PNG);
            analysis.close();
            // The body is under 21 MiB, but its multipart overhead alone is one
            // byte above the independent 1 MiB maximum.
            analysis.pad_to(PNG.len() + MIB + 1);
            let result = fixture
                .upload_to(
                    "/items/analyze-photo",
                    analysis,
                    StatusCode::PAYLOAD_TOO_LARGE,
                )
                .await;
            assert_code(&result, "MEDIA_TOO_LARGE");
            let scratch = fixture.data.join("codex");
            if scratch.exists() {
                for entry in std::fs::read_dir(scratch).unwrap() {
                    let entry = entry.unwrap();
                    assert_eq!(entry.file_name(), ".recovery.lock");
                    assert!(entry.file_type().unwrap().is_file());
                }
            }
        });
        return;
    }

    // Isolate PATH for the whole child process. A regression must never run a
    // real analyzer when the malformed request reaches that stage.
    let directory = Sandbox::new();
    let path = directory.path().join("no-analyzers");
    std::fs::create_dir(&path).unwrap();
    let run = Command::new(std::env::current_exe().unwrap())
        .env_clear()
        .env("PATH", &path)
        .env(ISOLATED_PATH, &path)
        .args([
            "--exact",
            "photo_analysis_rejects_excess_overhead_before_starting_any_process",
            "--nocapture",
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[tokio::test]
async fn verified_downloads_use_content_type_and_single_byte_ranges() {
    let fixture = MediaFixture::new().await;
    let mut upload = Multipart::default();
    upload.small_file("photo.html", Some("application/octet-stream"), JPG);
    upload.small_file("movie.jpg", None, MP4);
    upload.caption("One caption for every part");
    upload.small_file("third.bin", Some("image/heic"), HEIC);
    upload.small_file("other-video.mpg", Some("video/quicktime"), MOV);
    upload.close();
    let created = fixture.upload(upload, StatusCode::CREATED).await;

    let records = created["media"].as_array().unwrap();
    for (record, mime, extension) in [
        (&records[0], "image/jpeg", ".jpg"),
        (&records[1], "video/mp4", ".mp4"),
        (&records[2], "image/heic", ".heic"),
        (&records[3], "video/quicktime", ".mov"),
    ] {
        assert_eq!(record["mime_type"], mime);
        assert_eq!(record["caption"], "One caption for every part");
        assert!(
            record["relative_file_path"]
                .as_str()
                .unwrap()
                .ends_with(extension),
            "{record}"
        );
    }
    assert_eq!(records[0]["original_filename"], "photo.html");
    assert_eq!(records[1]["original_filename"], "movie.jpg");
    let path = format!("/{}", records[1]["relative_file_path"].as_str().unwrap());

    let unauthorized = fixture
        .rest
        .router
        .clone()
        .oneshot(Request::builder().uri(&path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let response = fixture.fetch(&path, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(headers[header::CONTENT_DISPOSITION], "inline");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(
        headers["content-security-policy"],
        "default-src 'none'; sandbox"
    );
    assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(headers[header::CONTENT_LENGTH], MP4.len().to_string());
    assert_eq!(
        &to_bytes(response.into_body(), 65_536).await.unwrap()[..],
        MP4
    );

    for (range, begin, end) in [
        ("bytes=4-11", 4, 12),
        ("bytes=-16", MP4.len() - 16, MP4.len()),
        ("bytes=24-", 24, MP4.len()),
    ] {
        let response = fixture.fetch(&path, Some(range)).await;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT, "{range}");
        assert_eq!(
            response.headers()[header::CONTENT_RANGE],
            format!("bytes {begin}-{}/{}", end - 1, MP4.len())
        );
        assert_eq!(
            response.headers()[header::CONTENT_LENGTH],
            (end - begin).to_string()
        );
        assert_eq!(
            &to_bytes(response.into_body(), 65_536).await.unwrap()[..],
            &MP4[begin..end]
        );
    }

    for range in ["bytes=9999-99999", "bytes=0-4,9-20"] {
        let response = fixture.fetch(&path, Some(range)).await;
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            response.headers()[header::CONTENT_RANGE],
            format!("bytes */{}", MP4.len())
        );
    }

    // A verified legacy file can be served safely with its actual type even
    // when the database row and stored extension still claim MP4.
    let stored = fixture.data.join(&path[1..]);
    std::fs::write(&stored, PNG).unwrap();
    let response = fixture.fetch(&path, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(
        &to_bytes(response.into_body(), 65_536).await.unwrap()[..],
        PNG
    );

    // Bytes in the same fixture path without a supported type are refused.
    std::fs::write(stored, HTML).unwrap();
    let response = fixture.fetch(&path, None).await;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let response = to_bytes(response.into_body(), 65_536).await.unwrap();
    let response = serde_json::from_slice(&response).unwrap();
    assert_code(&response, "UNSUPPORTED_MEDIA_TYPE");
}
