use axum::body::{Body, Bytes};
use http_body::Body as HttpBody;
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::{
    fs::File,
    io::{AsyncRead, ReadBuf},
};

const CHUNK: usize = 64 * 1024;

struct FileBody {
    file: File,
    remaining: u64,
    buffer: Vec<u8>,
}

impl HttpBody for FileBody {
    type Data = Bytes;
    type Error = io::Error;

    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.remaining)
    }

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        if this.remaining == 0 {
            return Poll::Ready(None);
        }
        // Hold the allocation while Tokio waits for the file read. Transfer
        // ownership of the filled chunk to Hyper without copying the bytes.
        this.buffer
            .resize(this.remaining.min(CHUNK as u64) as usize, 0);
        let mut read = ReadBuf::new(&mut this.buffer);
        match Pin::new(&mut this.file).poll_read(cx, &mut read) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => {
                this.remaining = 0;
                Poll::Ready(Some(Err(error)))
            }
            Poll::Ready(Ok(())) if read.filled().is_empty() => {
                this.remaining = 0;
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "file shorter than declared size",
                ))))
            }
            Poll::Ready(Ok(())) => {
                let count = read.filled().len();
                this.remaining -= count as u64;
                this.buffer.truncate(count);
                Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from(
                    std::mem::take(&mut this.buffer),
                )))))
            }
        }
    }
}

pub(super) fn body(file: File, size: u64) -> Body {
    let reader = FileBody {
        file,
        remaining: size,
        buffer: Vec::new(),
    };
    Body::new(reader)
}
