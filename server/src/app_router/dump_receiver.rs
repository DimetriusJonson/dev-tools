use bytes::BufMut;
use futures_util::lock::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::{error, info};

use std::error::Error;

const HTTP_200: &str = r#"HTTP/1.1 200 OK
Content-Type: text/html; charset=UTF-8
Connection: close

OK"#;

const BREAK_LINE: &str = "\r\n\r\n";

/// Upper bound for a single dump. Without a `content-length` header the receiver cannot
/// know where the request ends, so a client that never closes the connection must not be
/// able to grow the buffer without limit.
const MAX_DUMP_SIZE: usize = 16 * 1024 * 1024;

pub static DUMP_REQUEST: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub async fn start_dump_receiver() -> Result<(JoinHandle<()>, u16), Box<dyn Error>> {
    const BUFFER_SIZE: usize = 4096;

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();

    info!("Dump receiver listening on: 127.0.0.1:{port}");

    let handle = tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((mut socket, addr)) => {
                    tokio::spawn(async move {
                        let mut buf = vec![0; BUFFER_SIZE];
                        // Each connection accumulates in its own buffer: a single shared
                        // buffer locked across `read`/`write` await points interleaves
                        // concurrent dumps and blocks whoever reads DUMP_REQUEST.
                        let mut data: Vec<u8> = Vec::new();
                        let mut max_size = 0;
                        loop {
                            match socket.read(&mut buf).await {
                                Ok(0) => {
                                    break;
                                }
                                Ok(n) => {
                                    data.put_slice(&buf[0..n]);

                                    if data.len() > MAX_DUMP_SIZE {
                                        data.truncate(MAX_DUMP_SIZE);
                                        break;
                                    }

                                    if max_size != 0 && data.len() >= max_size {
                                        break;
                                    }

                                    if max_size == 0
                                        && let Some(pos_break_line) =
                                            find_pattern(&data, BREAK_LINE)
                                    {
                                        if let Some(content_len) =
                                            find_content_length(&data, pos_break_line)
                                        {
                                            max_size =
                                                pos_break_line + BREAK_LINE.len() + content_len;

                                            if max_size != 0 && data.len() >= max_size {
                                                break;
                                            }
                                        } else {
                                            break;
                                        }
                                    }
                                }
                                Err(e) => {
                                    error!("Failed to read from socket {}: {}", addr, e);
                                    return;
                                }
                            }
                        }

                        // Publish before answering: the send handler reads DUMP_REQUEST
                        // only after reqwest receives the dump response.
                        let mut dump = DUMP_REQUEST.lock().await;
                        dump.clear();
                        dump.put_slice(&data);
                        drop(dump);

                        if let Err(e) = socket.write_all(HTTP_200.as_bytes()).await {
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

fn find_pattern(data: &[u8], pattern: &str) -> Option<usize> {
    let pattern = pattern.to_lowercase();

    let pattern_len = pattern.len();

    // Short reads used to underflow `data.len() - pattern_len + 1` and panic.
    if data.len() < pattern_len {
        return None;
    }

    for i in 0..=data.len() - pattern_len {
        let part = String::from_utf8_lossy(&data[i..i + pattern_len]).to_string().to_lowercase();
        if part == pattern {
            return Some(i);
        }
    }

    None
}

fn find_content_length(data: &[u8], end_index: usize) -> Option<usize> {
    let name = "\r\ncontent-length:";

    if let Some(pos) = find_pattern(data, name) {
        let len_str = String::from_utf8_lossy(&data[pos + name.len()..end_index]).to_string();
        let len = len_str.trim().parse::<usize>().unwrap_or(0);
        return Some(len);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_break_line_case_insensitively() {
        // "hello" + CRLF + "world" + CRLF + CRLF + "rest"
        assert_eq!(find_pattern(b"hello\r\nworld\r\n\r\nrest", BREAK_LINE), Some(12));
    }

    #[test]
    fn returns_none_when_data_is_shorter_than_pattern() {
        // These inputs used to underflow the loop bound and panic.
        assert_eq!(find_pattern(b"", BREAK_LINE), None);
        assert_eq!(find_pattern(b"\r\n", BREAK_LINE), None);
        assert_eq!(find_pattern(b"\r\n\r", BREAK_LINE), None);
    }

    #[test]
    fn returns_none_when_pattern_absent() {
        assert_eq!(find_pattern(b"no break here at all", BREAK_LINE), None);
    }

    #[test]
    fn finds_exact_prefix_match_at_start() {
        assert_eq!(find_pattern(b"\r\n\r\nbody", BREAK_LINE), Some(0));
    }

    #[test]
    fn finds_content_length() {
        let data = b"GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 42\r\n\r\nbody";
        let pos_break = find_pattern(data, BREAK_LINE).unwrap();
        assert_eq!(find_content_length(data, pos_break), Some(42));
    }

    #[test]
    fn content_length_missing_or_garbage() {
        let data = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nbody";
        let pos_break = find_pattern(data, BREAK_LINE).unwrap();
        assert_eq!(find_content_length(data, pos_break), None);

        let data = b"GET / HTTP/1.1\r\ncontent-length: abc\r\n\r\nbody";
        let pos_break = find_pattern(data, BREAK_LINE).unwrap();
        assert_eq!(find_content_length(data, pos_break), Some(0));
    }
}