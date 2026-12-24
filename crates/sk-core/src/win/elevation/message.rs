//! Messages of the helper pipe (SPEC-14 §4.5.1): one JSON object per line.

use std::io;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};

/// Longest message of the helper: the result lists every exported file.
pub(super) const MAX_HELPER_MESSAGE: usize = 16 * 1024 * 1024;

/// Longest message of the main process.
pub(super) const MAX_PARENT_MESSAGE: usize = 4 * 1024;

/// Longest wait for the other side to take a message.
pub(super) const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// From the helper to the main process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum HelperMessage {
    /// The first message: proves that the helper has read the task file.
    Hello { nonce: String },
    /// Sent every few seconds while the task runs.
    Progress { message: String },
    /// The last message.
    Result {
        ok: bool,
        /// Exit code of `pnputil`; always there when `ok`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        stdout_tail: String,
        /// Why the task failed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

/// From the main process to the helper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum ParentMessage {
    /// Stop the task.
    Cancel,
}

/// Writes one message.
#[cfg(windows)]
pub(super) async fn send<W: tokio::io::AsyncWrite + Unpin>(
    writer: &mut W,
    message: &impl Serialize,
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;

    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    let write = async {
        writer.write_all(&line).await?;
        writer.flush().await
    };
    tokio::time::timeout(SEND_TIMEOUT, write)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

/// Reads messages up to a size limit.
#[derive(Debug)]
pub(super) struct MessageReader<R> {
    reader: R,
    buf: Vec<u8>,
    /// Bytes at the start of `buf` that hold no line end.
    scanned: usize,
    max: usize,
}

impl<R: AsyncRead + Unpin> MessageReader<R> {
    pub(super) fn new(reader: R, max: usize) -> Self {
        Self {
            reader,
            buf: Vec::new(),
            scanned: 0,
            max,
        }
    }

    /// The next message; `None` when the other side has closed the pipe. A message that
    /// is too long, cut off or not of type `T` is [`io::ErrorKind::InvalidData`].
    ///
    /// Cancel safe: a partly read message stays in the buffer.
    pub(super) async fn next<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        loop {
            if let Some(at) = self.buf[self.scanned..].iter().position(|&b| b == b'\n') {
                let end = self.scanned + at;
                let message = serde_json::from_slice(&self.buf[..end]);
                self.buf.drain(..=end);
                self.scanned = 0;
                return message
                    .map(Some)
                    .map_err(|_| invalid("not a known message"));
            }
            self.scanned = self.buf.len();
            if self.buf.len() > self.max {
                return Err(invalid("message too long"));
            }
            let read = match self.reader.read_buf(&mut self.buf).await {
                // How Windows reports a pipe closed by the other side.
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => 0,
                other => other?,
            };
            if read == 0 {
                return if self.buf.is_empty() {
                    Ok(None)
                } else {
                    Err(invalid("message cut off"))
                };
            }
        }
    }
}

fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn read_all(bytes: &[u8], max: usize) -> Vec<Result<HelperMessage, String>> {
        let mut reader = MessageReader::new(bytes, max);
        let mut out = Vec::new();
        loop {
            match reader.next().await {
                Ok(Some(message)) => out.push(Ok(message)),
                Ok(None) => return out,
                Err(e) => {
                    out.push(Err(e.to_string()));
                    return out;
                }
            }
        }
    }

    fn progress(message: &str) -> HelperMessage {
        HelperMessage::Progress {
            message: message.to_owned(),
        }
    }

    #[test]
    fn json_shape() {
        let cases = [
            (
                HelperMessage::Hello { nonce: "n".into() },
                json!({ "type": "hello", "nonce": "n" }),
            ),
            (progress("p"), json!({ "type": "progress", "message": "p" })),
            (
                HelperMessage::Result {
                    ok: true,
                    exit_code: Some(0),
                    files: vec!["f".into()],
                    stdout_tail: String::new(),
                    message: None,
                },
                json!({ "type": "result", "ok": true, "exit_code": 0, "files": ["f"] }),
            ),
        ];
        for (message, json) in cases {
            assert_eq!(serde_json::to_value(&message).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<HelperMessage>(json).unwrap(),
                message
            );
        }
        assert_eq!(
            serde_json::to_value(ParentMessage::Cancel).unwrap(),
            json!({ "type": "cancel" })
        );
    }

    #[tokio::test]
    async fn reads_messages_split_at_any_byte() {
        let text =
            b"{\"type\":\"progress\",\"message\":\"a\"}\n{\"type\":\"hello\",\"nonce\":\"n\"}\n";
        for cut in 0..text.len() {
            let reader = (&text[..cut]).chain(&text[cut..]);
            let mut reader = MessageReader::new(reader, 100);
            assert_eq!(reader.next().await.unwrap(), Some(progress("a")));
            assert_eq!(
                reader.next().await.unwrap(),
                Some(HelperMessage::Hello { nonce: "n".into() })
            );
            assert_eq!(reader.next::<HelperMessage>().await.unwrap(), None);
        }
    }

    #[tokio::test]
    async fn bad_input_is_an_error() {
        assert_eq!(read_all(b"", 10).await, []);
        assert_eq!(
            read_all(b"{\"type\"", 10).await,
            [Err("message cut off".to_owned())]
        );
        assert_eq!(
            read_all(&[b'x'; 100], 10).await,
            [Err("message too long".to_owned())]
        );
        for line in [
            &b"\n"[..],
            b"{\"type\":\"run\",\"exe\":\"cmd\"}\n",
            b"\xff\n",
        ] {
            assert_eq!(
                read_all(line, 100).await,
                [Err("not a known message".to_owned())]
            );
        }
    }
}
