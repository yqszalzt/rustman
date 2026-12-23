//! TCP transport that can always be interrupted.
//!
//! ureq cancels a request by shutting its socket down. On Windows that does not wake a
//! thread that is already blocked in `recv` or `send`, so a cancelled request could hang
//! until the server answered. Here the socket never blocks: the thread waits for readiness
//! in short steps and looks at a stop flag in between.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Weak,
};
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use ureq::unversioned::transport::{
    time::Duration as Budget, Buffers, ConnectionDetails, Connector, Either, LazyBuffers,
    NextTimeout, ShutdownHandle, Transport,
};
use ureq::Error;

/// Longest time a waiting thread goes without looking at the stop flag.
const STEP: Duration = Duration::from_millis(50);
const MIN_CONNECT: Duration = Duration::from_millis(10);

/// Opens plain TCP connections. Replaces `TcpConnector` in ureq's default chain.
#[derive(Debug)]
pub(crate) struct SocketConnector;

impl<In: Transport> Connector<In> for SocketConnector {
    type Out = Either<In, SocketTransport>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        // A proxy has already opened the connection.
        if let Some(chained) = chained {
            return Ok(Some(Either::A(chained)));
        }
        let config = details.config;
        let stream = connect_any(&details.addrs, details.timeout)?;
        stream.set_nodelay(config.no_delay())?;
        let buffers = LazyBuffers::new(config.input_buffer_size(), config.output_buffer_size());
        let transport = SocketTransport::new(stream, buffers)?;
        let handle: Weak<dyn ShutdownHandle> = Arc::downgrade(&transport.socket) as _;
        // Fails when the request was cancelled while connecting.
        (details.register_shutdown)(handle)?;
        Ok(Some(Either::B(transport)))
    }
}

/// Tries every address in turn. Each gets half of the time that is left, the last one all of it.
fn connect_any(addrs: &[SocketAddr], timeout: NextTimeout) -> Result<TcpStream, Error> {
    let deadline = deadline(timeout.after);
    let mut last = Error::ConnectionFailed;
    for (i, addr) in addrs.iter().enumerate() {
        let result = match deadline {
            None => TcpStream::connect(addr),
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Error::Timeout(timeout.reason));
                }
                let share = if i + 1 == addrs.len() { left } else { left / 2 };
                TcpStream::connect_timeout(addr, share.max(MIN_CONNECT))
            }
        };
        last = match result {
            Ok(stream) => return Ok(stream),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                Error::Timeout(timeout.reason)
            }
            Err(e) => Error::Io(e),
        };
    }
    Err(last)
}

fn deadline(budget: Budget) -> Option<Instant> {
    match budget {
        Budget::Exact(time) => Instant::now().checked_add(time),
        Budget::NotHappening => None,
    }
}

#[derive(Debug)]
struct Socket {
    stream: TcpStream,
    stopped: AtomicBool,
}

impl ShutdownHandle for Socket {
    fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        // Tells the server right away. An error means the connection is already closed.
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Socket {
    fn check(&self) -> Result<(), Error> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(Error::Io(io::Error::new(
                ErrorKind::ConnectionAborted,
                "The request was cancelled",
            )));
        }
        Ok(())
    }

    /// Runs a non-blocking operation, waiting for `ready` as often as needed.
    fn run(
        &self,
        ready: PollFlags,
        deadline: Option<Instant>,
        timeout: NextTimeout,
        mut operation: impl FnMut(&TcpStream) -> io::Result<usize>,
    ) -> Result<usize, Error> {
        loop {
            self.check()?;
            match operation(&self.stream) {
                Ok(amount) => {
                    // After a local shutdown a read reports the end of the stream.
                    self.check()?;
                    return Ok(amount);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(Error::Io(e)),
            }
            let wait = match deadline {
                None => STEP,
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(Error::Timeout(timeout.reason));
                    }
                    left.min(STEP)
                }
            };
            let wait = Timespec {
                tv_sec: 0,
                // Less than a second, so it fits the 32-bit field on Windows too.
                tv_nsec: wait.subsec_nanos() as _,
            };
            match poll(&mut [PollFd::new(&self.stream, ready)], Some(&wait)) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(e) => return Err(Error::Io(e.into())),
            }
        }
    }
}

pub(crate) struct SocketTransport {
    socket: Arc<Socket>,
    buffers: LazyBuffers,
}

impl SocketTransport {
    fn new(stream: TcpStream, buffers: LazyBuffers) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self {
            socket: Arc::new(Socket {
                stream,
                stopped: AtomicBool::new(false),
            }),
            buffers,
        })
    }
}

impl std::fmt::Debug for SocketTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocketTransport")
            .field("addr", &self.socket.stream.peer_addr().ok())
            .finish()
    }
}

impl Transport for SocketTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let timeout = timeout.for_write();
        let deadline = deadline(timeout.after);
        let mut output = &self.buffers.output()[..amount];
        while !output.is_empty() {
            let sent = self
                .socket
                .run(PollFlags::OUT, deadline, timeout, |mut s| s.write(output))?;
            if sent == 0 {
                return Err(Error::Io(ErrorKind::WriteZero.into()));
            }
            output = &output[sent..];
        }
        Ok(())
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let timeout = timeout.for_read();
        let input = self.buffers.input_append_buf();
        let amount =
            self.socket
                .run(PollFlags::IN, deadline(timeout.after), timeout, |mut s| {
                    s.read(input)
                })?;
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }

    fn is_open(&mut self) -> bool {
        // An idle connection has nothing to read. Data or an end of stream means it is unusable.
        self.socket.check().is_ok()
            && matches!(
                (&self.socket.stream).read(&mut [0]),
                Err(e) if e.kind() == ErrorKind::WouldBlock
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    fn pair() -> (SocketTransport, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let transport = SocketTransport::new(client, LazyBuffers::new(4096, 1 << 20)).unwrap();
        (transport, server)
    }

    fn after(time: Duration) -> NextTimeout {
        NextTimeout {
            after: time.into(),
            ..NextTimeout::default()
        }
    }

    /// Runs `io` until it blocks, then only sets the flag. The socket is not shut down, as on
    /// Windows where a shutdown does not wake the blocked call.
    fn stop_without_shutdown(
        mut transport: SocketTransport,
        io: impl FnOnce(&mut SocketTransport) -> Error + Send + 'static,
    ) -> Error {
        let socket = transport.socket.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || tx.send(io(&mut transport)));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        socket.stopped.store(true, Ordering::Release);
        rx.recv_timeout(Duration::from_secs(3))
            .expect("the stop flag interrupts the call")
    }

    #[test]
    fn stop_flag_alone_interrupts_a_blocked_read() {
        let (transport, _server) = pair();
        let error = stop_without_shutdown(transport, |t| {
            t.await_input(NextTimeout::default()).unwrap_err()
        });
        assert!(matches!(error, Error::Io(e) if e.kind() == ErrorKind::ConnectionAborted));
    }

    #[test]
    fn stop_flag_alone_interrupts_a_blocked_write() {
        let (transport, _server) = pair();
        let error = stop_without_shutdown(transport, |t| loop {
            // The server never reads, so the socket buffers fill up.
            let amount = t.buffers().output().len();
            if let Err(e) = t.transmit_output(amount, NextTimeout::default()) {
                return e;
            }
        });
        assert!(matches!(error, Error::Io(e) if e.kind() == ErrorKind::ConnectionAborted));
    }

    #[test]
    fn data_survives_partial_writes_and_waiting_reads() {
        let (mut transport, mut server) = pair();
        let amount = transport.buffers().output().len();
        let sent: Vec<u8> = (0..amount).map(|i| (i % 251) as u8).collect();
        transport.buffers().output().copy_from_slice(&sent);
        let echo = thread::spawn(move || {
            let mut received = vec![0; amount];
            for part in received.chunks_mut(100_000) {
                thread::sleep(Duration::from_millis(5));
                server.read_exact(part).unwrap();
            }
            thread::sleep(STEP * 3);
            server.write_all(b"pong").unwrap();
            received
        });
        transport
            .transmit_output(amount, after(Duration::from_secs(10)))
            .unwrap();
        assert!(transport
            .await_input(after(Duration::from_secs(10)))
            .unwrap());
        assert_eq!(transport.buffers().input(), b"pong");
        assert!(echo.join().unwrap() == sent);
        // The server is gone: the end of the stream is not an error and not an open connection.
        assert!(!transport
            .await_input(after(Duration::from_secs(10)))
            .unwrap());
        assert!(!transport.is_open());
    }

    #[test]
    fn silent_server_times_out() {
        let (mut transport, _server) = pair();
        assert!(transport.is_open());
        let started = Instant::now();
        let error = transport.await_input(after(Duration::from_millis(120)));
        assert!(matches!(error, Err(Error::Timeout(_))));
        assert!(started.elapsed() >= Duration::from_millis(120));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn connecting_falls_back_to_the_next_address() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let refused = closed.local_addr().unwrap();
        drop(closed);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let open = listener.local_addr().unwrap();
        let timeout = after(Duration::from_secs(20));
        let stream = connect_any(&[refused, open], timeout).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), open);
        assert!(connect_any(&[refused], timeout).is_err());
        assert!(connect_any(&[], timeout).is_err());
    }
}
