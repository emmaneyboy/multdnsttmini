//! Minimal smux v2 (xtaci/smux wire compatible) carrying one stream.
//!
//! The clone only ever opens one stream (the SSH transport), so this implements
//! exactly that: SYN, PSH, FIN, NOP keep-alive and the v2 UPD flow control.
//!
//! Frame: `ver(1) | cmd(1) | length(2 LE) | stream id(4 LE) | payload`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::{mpsc, watch};

const VERSION: u8 = 2;
const CMD_SYN: u8 = 0;
const CMD_FIN: u8 = 1;
const CMD_PSH: u8 = 2;
const CMD_NOP: u8 = 3;
const CMD_UPD: u8 = 4;

/// First client stream id used by xtaci/smux.
const CLIENT_STREAM_ID: u32 = 3;
/// Window a peer assumes until it receives the first UPD.
const INITIAL_PEER_WINDOW: u32 = 256 * 1024;
const MAX_PAYLOAD: usize = 4096;
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(120);

/// Owns the session tasks. Dropping it tears the session down.
pub struct Session {
    closed: Arc<AtomicBool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Session {
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        for t in &self.tasks {
            t.abort();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

fn frame(cmd: u8, sid: u32, data: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(8 + data.len());
    f.push(VERSION);
    f.push(cmd);
    f.extend_from_slice(&(data.len() as u16).to_le_bytes());
    f.extend_from_slice(&sid.to_le_bytes());
    f.extend_from_slice(data);
    f
}

async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<(u8, u32, Vec<u8>)> {
    let mut h = [0u8; 8];
    r.read_exact(&mut h).await?;
    if h[0] != VERSION {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "smux version mismatch"));
    }
    let len = u16::from_le_bytes([h[2], h[3]]) as usize;
    let sid = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
    let mut data = vec![0u8; len];
    r.read_exact(&mut data).await?;
    Ok((h[1], sid, data))
}

/// Opens the client side: sends SYN and returns the stream.
/// `window` is the receive window advertised to the peer.
pub async fn client<S>(mut io: S, window: usize) -> std::io::Result<(Session, DuplexStream)>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    io.write_all(&frame(CMD_SYN, CLIENT_STREAM_ID, &[])).await?;
    io.flush().await?;
    Ok(run(io, CLIENT_STREAM_ID, window))
}

/// Server side, used by the tests: waits for SYN and returns the stream.
pub async fn server<S>(mut io: S, window: usize) -> std::io::Result<(Session, DuplexStream)>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    loop {
        let (cmd, sid, _) = read_frame(&mut io).await?;
        if cmd == CMD_SYN {
            return Ok(run(io, sid, window));
        }
    }
}

fn run<S>(io: S, sid: u32, window: usize) -> (Session, DuplexStream)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let window = window.clamp(64 * 1024, 4 * 1024 * 1024) as u32;
    let (app, inner) = tokio::io::duplex(64 * 1024);
    let (mut app_rx, mut app_tx) = tokio::io::split(inner);
    let (mut net_rx, mut net_tx) = tokio::io::split(io);
    let closed = Arc::new(AtomicBool::new(false));
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(16);
    // (bytes the peer has consumed, peer receive window)
    let (peer_tx, mut peer_rx) = watch::channel((0u32, INITIAL_PEER_WINDOW));

    // Sole writer of the transport; also sends the keep-alives.
    let c = Arc::clone(&closed);
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(KEEP_ALIVE_INTERVAL);
        loop {
            let f = tokio::select! {
                f = out_rx.recv() => match f { Some(f) => f, None => break },
                _ = ping.tick() => frame(CMD_NOP, 0, &[]),
            };
            if net_tx.write_all(&f).await.is_err() || net_tx.flush().await.is_err() {
                break;
            }
        }
        c.store(true, Ordering::Relaxed);
    });

    // Delivery to the application, on its own task: a slow application must never
    // stop the reader from seeing UPD frames, or both directions deadlock.
    // The queue is bounded by the window, since UPD is only sent after delivery.
    let (data_tx, mut data_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let c = Arc::clone(&closed);
    let out = out_tx.clone();
    let deliver = tokio::spawn(async move {
        let threshold = (window / 2).min(128 * 1024);
        let mut consumed = 0u32;
        let mut unacked = 0u32;
        let mut first = true;
        while let Some(data) = data_rx.recv().await {
            if app_tx.write_all(&data).await.is_err() {
                break;
            }
            let n = data.len() as u32;
            consumed = consumed.wrapping_add(n);
            unacked = unacked.saturating_add(n);
            if first || unacked >= threshold {
                first = false;
                unacked = 0;
                let mut upd = [0u8; 8];
                upd[..4].copy_from_slice(&consumed.to_le_bytes());
                upd[4..].copy_from_slice(&window.to_le_bytes());
                if out.send(frame(CMD_UPD, sid, &upd)).await.is_err() {
                    break;
                }
            }
        }
        let _ = app_tx.shutdown().await;
        c.store(true, Ordering::Relaxed);
    });

    // Network -> delivery queue and flow control. Never blocks on the application.
    let c = Arc::clone(&closed);
    let reader = tokio::spawn(async move {
        loop {
            let Ok(Ok((cmd, id, data))) =
                tokio::time::timeout(KEEP_ALIVE_TIMEOUT, read_frame(&mut net_rx)).await
            else {
                break;
            };
            match cmd {
                CMD_PSH if id == sid => {
                    if data_tx.send(data).is_err() {
                        break;
                    }
                }
                CMD_UPD if id == sid && data.len() == 8 => {
                    let used = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                    let win = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
                    let _ = peer_tx.send((used, win));
                }
                CMD_FIN if id == sid => break,
                _ => {}
            }
        }
        c.store(true, Ordering::Relaxed);
    });

    // Application -> network, limited by the peer's window.
    let sender = tokio::spawn(async move {
        let mut sent = 0u32;
        let mut buf = vec![0u8; MAX_PAYLOAD];
        loop {
            let room = loop {
                let (used, win) = *peer_rx.borrow_and_update();
                let room = win.saturating_sub(sent.wrapping_sub(used)) as usize;
                if room > 0 {
                    break room;
                }
                if peer_rx.changed().await.is_err() {
                    return;
                }
            };
            let max = room.min(MAX_PAYLOAD);
            let n = match app_rx.read(&mut buf[..max]).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if out_tx.send(frame(CMD_PSH, sid, &buf[..n])).await.is_err() {
                return;
            }
            sent = sent.wrapping_add(n as u32);
        }
        let _ = out_tx.send(frame(CMD_FIN, sid, &[])).await;
    });

    (Session { closed, tasks: vec![writer, reader, deliver, sender] }, app)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checks the bytes on the wire, so it fails even if client() and server() agree with each other.
    #[tokio::test]
    async fn every_frame_is_v2_and_delivery_is_acknowledged() {
        let (io, mut peer) = tokio::io::duplex(64 * 1024);
        let (_session, mut stream) = client(io, 1 << 20).await.unwrap();
        stream.write_all(b"hi").await.unwrap();
        let mut seen = Vec::new();
        while !seen.contains(&CMD_PSH) {
            // read_frame rejects any version other than 2.
            seen.push(read_frame(&mut peer).await.unwrap().0);
        }
        assert!(seen.contains(&CMD_SYN));
        peer.write_all(&frame(CMD_PSH, CLIENT_STREAM_ID, b"yo")).await.unwrap();
        let mut got = [0u8; 2];
        stream.read_exact(&mut got).await.unwrap();
        loop {
            let (cmd, _, data) = read_frame(&mut peer).await.unwrap();
            if cmd == CMD_UPD {
                assert_eq!(&data[..4], &2u32.to_le_bytes());
                break;
            }
        }
    }
}
