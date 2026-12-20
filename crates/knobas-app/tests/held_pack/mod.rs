//! **A git server that never hands over the pack** (#3212): a proxy on loopback
//! in front of a testenv forge. It forwards everything but what a clone is
//! about. The server's progress lines go through, and from the first byte of the
//! pack on it holds the answer until it is dropped. So a clone through it has
//! begun, as git itself reports, and can't end.
//!
//! It runs in the test's process: nothing is installed on the machine the forge
//! runs on.

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// How a pack begins (`gitformat-pack`): its signature and version 2, which git
/// writes in one piece. Not the band's byte before it, which comes in a write of
/// its own, so the answer's chunks may part the two.
const PACK: &[u8] = b"PACK\0\0\0\x02";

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
        // What was read and not handed on yet: no more than could be the start
        // of a pack that the next read completes.
        let mut kept: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = from_server.read(&mut buf).await?;
            if n == 0 {
                to_client.write_all(&kept).await?;
                return to_client.shutdown().await;
            }
            kept.extend_from_slice(&buf[..n]);
            if let Some(at) = kept.windows(PACK.len()).position(|w| w == PACK) {
                to_client.write_all(&kept[..at]).await?;
                tell.send_replace(true);
                std::future::pending::<()>().await;
            }
            let start = (1..PACK.len())
                .rev()
                .find(|&n| kept.ends_with(&PACK[..n]))
                .unwrap_or(0);
            let pass = kept.len() - start;
            to_client.write_all(&kept[..pass]).await?;
            kept.drain(..pass);
        }
    };
    tokio::try_join!(up, down).map(|_| ())
}
