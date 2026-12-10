use std::{error::Error, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::{sleep, timeout},
};

pub(crate) type TestError = Box<dyn Error + Send + Sync>;

#[derive(Debug)]
pub(crate) struct Captured {
    pub(crate) headers: String,
    pub(crate) body: Vec<u8>,
    pub(crate) requests: usize,
}

pub(crate) async fn mock(
    path: &str,
    response: Option<String>,
    delay: Duration,
) -> Result<(String, JoinHandle<Result<Captured, TestError>>), TestError> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}{path}", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let (mut stream, _) = timeout(Duration::from_secs(3), listener.accept()).await??;
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        let header_end = loop {
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err("unexpected end of request".into());
            }
            bytes.extend_from_slice(&buffer[..read]);
            if let Some(position) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                break position + 4;
            }
        };
        let headers = String::from_utf8(bytes[..header_end].to_vec())?;
        let mut length = 0;
        for line in headers.lines() {
            if let Some((key, value)) = line.split_once(':')
                && key.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse()?;
            }
        }
        while bytes.len() < header_end + length {
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err("unexpected end of body".into());
            }
            bytes.extend_from_slice(&buffer[..read]);
        }
        if !delay.is_zero() {
            sleep(delay).await;
        }
        if let Some(response) = response {
            let _ = stream.write_all(response.as_bytes()).await;
        }
        drop(stream);
        let requests = 1 + usize::from(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_ok(),
        );
        Ok(Captured {
            headers,
            body: bytes[header_end..header_end + length].to_vec(),
            requests,
        })
    });
    Ok((url, task))
}

pub(crate) fn response(status: u16, content_type: &str, body: &str, extra_headers: &str) -> String {
    format!(
        "HTTP/1.1 {status} Test\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
        body.len()
    )
}
