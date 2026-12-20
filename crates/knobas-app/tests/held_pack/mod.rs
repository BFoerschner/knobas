//! **A git server that never hands over the pack** (#3212): a proxy on loopback
//! in front of a testenv forge. It forwards everything but what a clone is
//! about. The server's progress lines go through, and from the first byte of the
//! pack on it holds the answer until the test's runtime ends. So a clone through
//! it has begun, as git itself reports, and can't end.
//!
//! It runs in the test's process: nothing is installed on the machine the forge
//! runs on.

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// How a pack begins (`gitformat-pack`): its signature and version 2.
const PACK: &[u8] = b"PACK\0\0\0\x02";

/// Whether a pack begins in what was read so far.
#[derive(Debug, PartialEq, Eq)]
enum Pack {
    /// At this byte.
    At(usize),
    /// Perhaps at this byte: it fits as far as it was read.
    Perhaps(usize),
    No,
}

/// Look for the pack in an answer as it crosses the wire. The server cuts its
/// answer into chunks wherever its buffer is full, also inside the signature, so
/// the line that says how long the next chunk is may stand between any two of its
/// bytes.
fn find_pack(read: &[u8]) -> Pack {
    (0..read.len())
        .find_map(|at| match begins(&read[at..]) {
            Pack::No => None,
            Pack::Perhaps(_) => Some(Pack::Perhaps(at)),
            Pack::At(_) => Some(Pack::At(at)),
        })
        .unwrap_or(Pack::No)
}

fn begins(read: &[u8]) -> Pack {
    let mut next = 0;
    for (nth, byte) in PACK.iter().enumerate() {
        if nth > 0 {
            match between_chunks(&read[next..]) {
                Some(length) => next += length,
                None => return Pack::Perhaps(0),
            }
        }
        match read.get(next) {
            None => return Pack::Perhaps(0),
            Some(found) if found == byte => next += 1,
            Some(_) => return Pack::No,
        }
    }
    Pack::At(0)
}

/// How many bytes stand here between two chunks, `\r\n<length in hex>\r\n`: none
/// where no chunk ends, and `None` where the read ended inside them.
fn between_chunks(read: &[u8]) -> Option<usize> {
    let digits = match read {
        [] => return Some(0),
        [b'\r'] | [b'\r', b'\n'] => return None,
        [b'\r', b'\n', rest @ ..] => rest.iter().take_while(|b| b.is_ascii_hexdigit()).count(),
        _ => return Some(0),
    };
    match &read[2 + digits..] {
        [] | [b'\r'] => None,
        [b'\r', b'\n', ..] if digits > 0 => Some(digits + 4),
        _ => Some(0),
    }
}

pub struct HeldPack {
    pub url: String,
    held: watch::Receiver<bool>,
}

impl HeldPack {
    /// Wait until a pack is held back, with all that came before it handed on.
    pub async fn holds(&mut self) {
        tokio::time::timeout(
            std::time::Duration::from_secs(60),
            self.held.wait_for(|held| *held),
        )
        .await
        .expect("the server sends a pack within a minute")
        .expect("the proxy runs");
    }
}

/// The proxy in front of `upstream` (`http://host:port`).
pub async fn start(upstream: &str) -> HeldPack {
    let target = upstream
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().unwrap().port();
    let (tell, held) = watch::channel(false);
    let tell = Arc::new(tell);
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let (target, tell) = (target.clone(), Arc::clone(&tell));
            tokio::spawn(async move {
                let _ = pipe(client, &target, &tell).await;
            });
        }
    });
    HeldPack {
        url: format!("http://127.0.0.1:{port}"),
        held,
    }
}

async fn pipe(client: TcpStream, target: &str, tell: &watch::Sender<bool>) -> std::io::Result<()> {
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = TcpStream::connect(target).await?.into_split();
    let up = async move {
        tokio::io::copy(&mut from_client, &mut to_server).await?;
        to_server.shutdown().await
    };
    let down = async move {
        // What was read and not handed on yet: what may be the start of a pack,
        // until the next read tells.
        let mut kept: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = from_server.read(&mut buf).await?;
            if n == 0 {
                to_client.write_all(&kept).await?;
                return to_client.shutdown().await;
            }
            kept.extend_from_slice(&buf[..n]);
            let pass = match find_pack(&kept) {
                Pack::At(at) => {
                    to_client.write_all(&kept[..at]).await?;
                    tell.send_replace(true);
                    std::future::pending::<usize>().await
                }
                Pack::Perhaps(at) => at,
                Pack::No => kept.len(),
            };
            to_client.write_all(&kept[..pass]).await?;
            kept.drain(..pass);
        }
    };
    tokio::try_join!(up, down).map(|_| ())
}

/// **The pack is found wherever a chunk ends**, and wherever a read does: nothing
/// of it is ever handed on. Needs no forge, so every run of the tests has it.
#[test]
fn a_pack_is_found_wherever_the_server_cut_its_answer() {
    let before = b"1f\r\n0032\x02Counting objects: 100% (9/9), done.\n0f3a\x01";
    assert_eq!(find_pack(before), Pack::No);
    for cut in 0..PACK.len() {
        for length in ["", "a", "800", "1F40"] {
            let mut answer = before.to_vec();
            answer.extend_from_slice(&PACK[..cut]);
            if !length.is_empty() {
                answer.extend_from_slice(format!("\r\n{length}\r\n").as_bytes());
            }
            // A cut before the first byte is no part of the pack.
            let at = if cut == 0 { answer.len() } else { before.len() };
            answer.extend_from_slice(&PACK[cut..]);
            let whole = answer.len();
            answer.extend_from_slice(b"and the objects");
            assert_eq!(find_pack(&answer), Pack::At(at), "cut {cut}, {length:?}");
            for read in at + 1..whole {
                assert_eq!(
                    find_pack(&answer[..read]),
                    Pack::Perhaps(at),
                    "cut {cut}, {length:?}, {read} bytes read"
                );
            }
        }
    }
    for other in [
        &b"PACKFILE"[..],
        b"PACK\r\nzz",
        b"PA\r\n\r\nCK",
        b"\r\n5\r\nPICK",
    ] {
        assert_eq!(find_pack(other), Pack::No, "{other:?}");
    }
}
