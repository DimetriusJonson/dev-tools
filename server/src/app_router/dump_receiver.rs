use std::error::Error;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::{error, info};

const HTTP_200: &[u8] =
    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\n\r\n";

const BREAK_LINE: &[u8] = b"\r\n\r\n";

const BUFFER_SIZE: usize = 4096;

/// Upper bound for a single dump. Without a `content-length` header the receiver cannot
/// know where the request ends, so a client that never closes the connection must not be
/// able to grow the buffer without limit.
const MAX_DUMP_SIZE: usize = 16 * 1024 * 1024;

pub async fn start_dump_receiver() -> Result<(JoinHandle<()>, u16), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();

    info!("Dump receiver listening on: 127.0.0.1:{port}");

    let handle = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((mut socket, addr)) => {
                    tokio::spawn(async move {
                        let mut buf = [0u8; BUFFER_SIZE];
                        // Each connection accumulates in its own buffer and echoes the
                        // capture back on its own connection: a process-wide buffer would
                        // let concurrent sends overwrite each other's dump.
                        let mut data = Vec::new();
                        // Set once the end of the request (headers + body) is known.
                        let mut request_end: Option<usize> = None;

                        loop {
                            match socket.read(&mut buf).await {
                                Ok(0) => break,
                                Ok(n) => {
                                    data.extend_from_slice(&buf[..n]);

                                    if data.len() > MAX_DUMP_SIZE {
                                        data.truncate(MAX_DUMP_SIZE);
                                        break;
                                    }

                                    if request_end.is_none()
                                        && let Some(headers_end) = find_pattern(&data, BREAK_LINE)
                                    {
                                        let header_section = &data[..headers_end];
                                        let body_start = headers_end + BREAK_LINE.len();

                                        if let Some(len) = find_content_length(header_section) {
                                            request_end = Some(body_start + len);
                                        } else if is_chunked(header_section) {
                                            // Chunked body: read until the terminating chunk,
                                            // otherwise the dump would be truncated.
                                            if let Some(end) =
                                                find_chunked_body_end(&data, body_start)
                                            {
                                                request_end = Some(end);
                                            }
                                        } else {
                                            // No body markers: the request ends with the headers.
                                            request_end = Some(body_start);
                                        }
                                    }

                                    if let Some(end) = request_end
                                        && data.len() >= end
                                    {
                                        break;
                                    }
                                }
                                Err(e) => {
                                    error!("Failed to read from socket {}: {}", addr, e);
                                    return;
                                }
                            }
                        }

                        // Best effort: a client that disconnected early leaves whatever
                        // arrived up to that point.
                        if let Some(end) = request_end {
                            data.truncate(end);
                        }

                        // Echo the captured request back; the send handler attaches it to
                        // the response it shows to the user.
                        let mut response = Vec::with_capacity(HTTP_200.len() + data.len());
                        response.extend_from_slice(HTTP_200);
                        response.extend_from_slice(&data);

                        if let Err(e) = socket.write_all(&response).await {
                            error!("Failed to write to socket {}: {}", addr, e);
                        }
                    });
                }
                Err(err) => {
                    error!("Dump receiver error: {}", err);
                    return;
                }
            }
        }
    });

    Ok((handle, port))
}

/// Byte index of `needle` in `data`.
fn find_pattern(data: &[u8], needle: &[u8]) -> Option<usize> {
    if data.len() < needle.len() {
        return None;
    }

    data.windows(needle.len()).position(|window| window == needle)
}

/// Value of a header inside a header section, matched case-insensitively. The value
/// runs up to the next CR.
fn find_header_value<'a>(data: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let lower = data.to_ascii_lowercase();
    let needle = format!("\r\n{}:", name.to_ascii_lowercase());

    let pos = lower
        .windows(needle.len())
        .position(|window| window == needle.as_bytes())?
        + needle.len();

    let end = lower[pos..]
        .iter()
        .position(|&byte| byte == b'\r')
        .map_or(lower.len(), |offset| offset + pos);

    Some(&data[pos..end])
}

fn find_content_length(header_section: &[u8]) -> Option<usize> {
    let value = find_header_value(header_section, "content-length")?;

    Some(String::from_utf8_lossy(value).trim().parse().unwrap_or(0))
}

fn is_chunked(header_section: &[u8]) -> bool {
    find_header_value(header_section, "transfer-encoding").is_some_and(|value| {
        value.windows(7).any(|window| window.eq_ignore_ascii_case(b"chunked"))
    })
}

/// End offset of a complete chunked body starting at `body_start`, or `None` while the
/// buffer does not yet hold the whole body. Chunk extensions are ignored; trailers
/// after the terminating zero-size chunk are not consumed.
fn find_chunked_body_end(data: &[u8], body_start: usize) -> Option<usize> {
    let mut pos = body_start;

    loop {
        let line_end = find_pattern(&data[pos..], b"\r\n")? + pos;
        let size_line = &data[pos..line_end];
        let size_text = size_line.split(|byte| *byte == b';').next().unwrap_or(size_line);
        let size =
            usize::from_str_radix(std::str::from_utf8(size_text).ok()?.trim(), 16).ok()?;

        if size == 0 {
            return Some(line_end + 2);
        }

        let chunk_start = line_end + 2;
        let chunk_end = chunk_start + size;
        if data.len() < chunk_end + 2 {
            return None;
        }
        if &data[chunk_end..chunk_end + 2] != b"\r\n" {
            return None;
        }

        pos = chunk_end + 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_break_line() {
        assert_eq!(find_pattern(b"headers\r\n\r\nbody", BREAK_LINE), Some(7));
    }

    #[test]
    fn returns_none_when_data_is_shorter_than_needle() {
        assert_eq!(find_pattern(b"", BREAK_LINE), None);
        assert_eq!(find_pattern(b"\r\n", BREAK_LINE), None);
        assert_eq!(find_pattern(b"\r\n\r", BREAK_LINE), None);
    }

    #[test]
    fn finds_content_length_case_insensitively() {
        let data = b"GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 42\r\n";
        assert_eq!(find_content_length(data), Some(42));

        let data = b"GET / HTTP/1.1\r\ncontent-length: 7\r\n";
        assert_eq!(find_content_length(data), Some(7));
    }

    #[test]
    fn content_length_missing_or_garbage() {
        let data = b"GET / HTTP/1.1\r\nHost: x\r\n";
        assert_eq!(find_content_length(data), None);

        let data = b"GET / HTTP/1.1\r\ncontent-length: garbled\r\n";
        assert_eq!(find_content_length(data), Some(0));
    }

    #[test]
    fn content_length_in_body_is_not_a_header() {
        // The header section stops at the blank line; a `content-length` inside the
        // body must not be mistaken for the real header.
        let data = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nfake\r\ncontent-length: 99\r\n";
        let headers_end = find_pattern(data, BREAK_LINE).unwrap();
        assert_eq!(find_content_length(&data[..headers_end]), None);
    }

    #[test]
    fn detects_chunked_transfer_encoding() {
        assert!(is_chunked(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n"));
        assert!(is_chunked(b"POST / HTTP/1.1\r\ntransfer-encoding: gzip, chunked\r\n"));
        assert!(!is_chunked(b"POST / HTTP/1.1\r\nContent-Length: 5\r\n"));
    }

    #[test]
    fn chunked_body_end_spans_chunks() {
        // 5-byte chunk "hello", then the terminating zero chunk.
        let data = b"3\r\nhel\r\n2\r\nlo\r\n0\r\n";
        assert_eq!(find_chunked_body_end(data, 0), Some(data.len()));
    }

    #[test]
    fn chunked_body_end_incomplete_returns_none() {
        // Only part of the first chunk has arrived.
        let data = b"5\r\nhel";
        assert_eq!(find_chunked_body_end(data, 0), None);

        // Chunk size line without its CRLF yet.
        let data = b"5";
        assert_eq!(find_chunked_body_end(data, 0), None);
    }

    #[test]
    fn chunked_body_end_ignores_extensions_and_case() {
        let data = b"5;ext=1\r\nHELLO\r\n0\r\n";
        assert_eq!(find_chunked_body_end(data, 0), Some(data.len()));
    }

    #[test]
    fn chunked_body_end_malformed_returns_none() {
        let data = b"zz\r\nhello\r\n0\r\n";
        assert_eq!(find_chunked_body_end(data, 0), None);
    }
}