//! The [`crate::Runtime`]s this crate gives, each behind its
//! feature: `Tokio` (`tokio`) and `AsyncIo` (`async-io`, for smol or
//! async-std apps).
//!
//! Each dials TCP as libhardline does, every address a name resolves to in
//! turn, each with [`CONNECT_TIMEOUT`](crate::net::CONNECT_TIMEOUT), with
//! `TCP_NODELAY` set; and the daemon's Unix socket where there is one.

#[cfg(any(feature = "tokio", feature = "async-io"))]
use crate::drive::{ReadHalf, Runtime, Stream, WriteHalf};
#[cfg(any(feature = "tokio", feature = "async-io"))]
use crate::net::Dial;
#[cfg(any(feature = "tokio", feature = "async-io"))]
use std::time::Duration;

#[cfg(feature = "tokio")]
pub use self::tokio_rt::{Tokio, TokioRead, TokioStream, TokioWrite};

#[cfg(feature = "async-io")]
pub use self::async_io_rt::{AsyncIo, AsyncIoStream};

#[cfg(feature = "tokio")]
mod tokio_rt {
    use ::tokio::io::{AsyncReadExt, AsyncWriteExt};
    use ::tokio::net::TcpStream;
    #[cfg(unix)]
    use ::tokio::net::UnixStream;
    use ::tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
    #[cfg(unix)]
    use ::tokio::net::unix::{OwnedReadHalf as UnixRead, OwnedWriteHalf as UnixWrite};
    use ::tokio::time::Instant;

    use super::{Dial, Duration, ReadHalf, Runtime, Stream, WriteHalf};
    use crate::net::CONNECT_TIMEOUT;

    /// A [`Runtime`] on tokio's TCP, Unix sockets and timers. Use it
    /// inside a tokio runtime with I/O and time enabled.
    #[derive(Debug, Clone, Copy)]
    pub struct Tokio {
        start: Instant,
    }

    impl Tokio {
        /// Its clock starts now.
        pub fn new() -> Tokio {
            Tokio {
                start: Instant::now(),
            }
        }
    }

    impl Default for Tokio {
        fn default() -> Tokio {
            Tokio::new()
        }
    }

    /// A [`Tokio`] connection.
    #[derive(Debug)]
    pub enum TokioStream {
        Tcp(TcpStream),
        #[cfg(unix)]
        Unix(UnixStream),
    }

    impl Runtime for Tokio {
        type Stream = TokioStream;

        async fn dial(&self, to: &Dial) -> std::io::Result<TokioStream> {
            match to {
                Dial::Tcp(addr) => libhardline::tokio::tcp_connect(addr, CONNECT_TIMEOUT)
                    .await
                    .map(TokioStream::Tcp),
                #[cfg(unix)]
                Dial::Unix(path) => UnixStream::connect(path).await.map(TokioStream::Unix),
                #[cfg(not(unix))]
                Dial::Unix(_) => Err(std::io::ErrorKind::Unsupported.into()),
            }
        }

        async fn sleep_until(&self, at: Duration) {
            ::tokio::time::sleep_until(self.start + at).await;
        }

        fn now(&self) -> Duration {
            self.start.elapsed()
        }
    }

    /// A [`TokioStream`]'s reading half.
    #[derive(Debug)]
    pub enum TokioRead {
        Tcp(OwnedReadHalf),
        #[cfg(unix)]
        Unix(UnixRead),
    }

    /// A [`TokioStream`]'s writing half.
    #[derive(Debug)]
    pub enum TokioWrite {
        Tcp(OwnedWriteHalf),
        #[cfg(unix)]
        Unix(UnixWrite),
    }

    impl Stream for TokioStream {
        type Read = TokioRead;
        type Write = TokioWrite;

        fn split(self) -> (TokioRead, TokioWrite) {
            match self {
                TokioStream::Tcp(s) => {
                    let (r, w) = s.into_split();
                    (TokioRead::Tcp(r), TokioWrite::Tcp(w))
                }
                #[cfg(unix)]
                TokioStream::Unix(s) => {
                    let (r, w) = s.into_split();
                    (TokioRead::Unix(r), TokioWrite::Unix(w))
                }
            }
        }
    }

    impl ReadHalf for TokioRead {
        async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self {
                TokioRead::Tcp(s) => s.read(buf).await,
                #[cfg(unix)]
                TokioRead::Unix(s) => s.read(buf).await,
            }
        }
    }

    impl WriteHalf for TokioWrite {
        async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            match self {
                TokioWrite::Tcp(s) => s.write_all(bytes).await,
                #[cfg(unix)]
                TokioWrite::Unix(s) => s.write_all(bytes).await,
            }
        }
    }
}

#[cfg(feature = "async-io")]
mod async_io_rt {
    use std::time::Instant;

    use async_net::TcpStream;
    #[cfg(unix)]
    use async_net::unix::UnixStream;
    use futures_lite::{AsyncReadExt, AsyncWriteExt, FutureExt};

    use super::{Dial, Duration, ReadHalf, Runtime, Stream, WriteHalf};
    use crate::net::CONNECT_TIMEOUT;

    /// A [`Runtime`] on `async-net` and `async-io`'s timers, for smol or
    /// async-std apps, or `async_io::block_on`.
    #[derive(Debug, Clone, Copy)]
    pub struct AsyncIo {
        start: Instant,
    }

    impl AsyncIo {
        /// Its clock starts now.
        pub fn new() -> AsyncIo {
            AsyncIo {
                start: Instant::now(),
            }
        }
    }

    impl Default for AsyncIo {
        fn default() -> AsyncIo {
            AsyncIo::new()
        }
    }

    /// An [`AsyncIo`] connection.
    #[derive(Debug)]
    pub enum AsyncIoStream {
        Tcp(TcpStream),
        #[cfg(unix)]
        Unix(UnixStream),
    }

    /// Connects to each address `addr` resolves to in turn, each within
    /// [`CONNECT_TIMEOUT`], as libhardline's tokio `tcp_connect` does.
    async fn tcp_connect(addr: &str) -> std::io::Result<TcpStream> {
        let mut last = std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{addr} resolves to no address"),
        );
        for target in async_net::resolve(addr).await? {
            let timeout = async {
                async_io::Timer::after(CONNECT_TIMEOUT).await;
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("connecting to {target} timed out"),
                ))
            };
            match TcpStream::connect(target).or(timeout).await {
                Ok(stream) => {
                    let _ = stream.set_nodelay(true);
                    return Ok(stream);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    impl Runtime for AsyncIo {
        type Stream = AsyncIoStream;

        async fn dial(&self, to: &Dial) -> std::io::Result<AsyncIoStream> {
            match to {
                Dial::Tcp(addr) => tcp_connect(addr).await.map(AsyncIoStream::Tcp),
                #[cfg(unix)]
                Dial::Unix(path) => UnixStream::connect(path).await.map(AsyncIoStream::Unix),
                #[cfg(not(unix))]
                Dial::Unix(_) => Err(std::io::ErrorKind::Unsupported.into()),
            }
        }

        async fn sleep_until(&self, at: Duration) {
            async_io::Timer::at(self.start + at).await;
        }

        fn now(&self) -> Duration {
            self.start.elapsed()
        }
    }

    /// An [`AsyncIoStream`] is its own halves: async-net's streams are
    /// `Clone`, one clone reading and one writing.
    impl Stream for AsyncIoStream {
        type Read = AsyncIoStream;
        type Write = AsyncIoStream;

        fn split(self) -> (AsyncIoStream, AsyncIoStream) {
            let other = match &self {
                AsyncIoStream::Tcp(s) => AsyncIoStream::Tcp(s.clone()),
                #[cfg(unix)]
                AsyncIoStream::Unix(s) => AsyncIoStream::Unix(s.clone()),
            };
            (self, other)
        }
    }

    impl ReadHalf for AsyncIoStream {
        async fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self {
                AsyncIoStream::Tcp(s) => s.read(buf).await,
                #[cfg(unix)]
                AsyncIoStream::Unix(s) => s.read(buf).await,
            }
        }
    }

    impl WriteHalf for AsyncIoStream {
        async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            match self {
                AsyncIoStream::Tcp(s) => s.write_all(bytes).await,
                #[cfg(unix)]
                AsyncIoStream::Unix(s) => s.write_all(bytes).await,
            }
        }
    }
}
