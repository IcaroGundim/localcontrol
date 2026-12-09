use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch, Mutex};
use tokio_tungstenite::{
    accept_async,
    tungstenite::{Bytes, Message},
};

use crate::client::ClientSessionHandle;
use crate::protocol::ClientMsg;

#[derive(Clone)]
pub struct LocalFrameRelay {
    pub port: u16,
    frame_tx: watch::Sender<(u64, Bytes)>,
    cursor_tx: watch::Sender<(u64, Bytes)>,
}

impl LocalFrameRelay {
    pub fn push_packet(&self, bytes: Vec<u8>) {
        if bytes.first() == Some(&crate::protocol::FRAME_KIND_CURSOR) {
            let next_seq = self.cursor_tx.borrow().0.wrapping_add(1);
            let _ = self.cursor_tx.send((next_seq, Bytes::from(bytes)));
        } else {
            let next_seq = self.frame_tx.borrow().0.wrapping_add(1);
            let _ = self.frame_tx.send((next_seq, Bytes::from(bytes)));
        }
    }
}

/// Spawns a zero-overhead loopback WebSocket server on `127.0.0.1:0` to stream
/// binary video frames & cursor updates straight to WebView2 and receive input events.
pub async fn spawn_local_relay(
    client_slot: Arc<Mutex<Option<ClientSessionHandle>>>,
) -> Result<LocalFrameRelay, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Falha ao iniciar relay local: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Falha ao obter porta do relay: {e}"))?
        .port();

    let (frame_tx, _frame_rx) = watch::channel((0u64, Bytes::new()));
    let (cursor_tx, _cursor_rx) = watch::channel((0u64, Bytes::new()));
    let relay = LocalFrameRelay {
        port,
        frame_tx: frame_tx.clone(),
        cursor_tx: cursor_tx.clone(),
    };

    tokio::spawn(async move {
        while let Ok((stream, _addr)) = listener.accept().await {
            let _ = stream.set_nodelay(true);
            let mut rx_frame = frame_tx.subscribe();
            let mut rx_cursor = cursor_tx.subscribe();
            let client_slot = client_slot.clone();

            tokio::spawn(async move {
                let ws = match accept_async(stream).await {
                    Ok(ws) => ws,
                    Err(_) => return,
                };
                let (mut ws_tx, mut ws_rx) = ws.split();
                let (out_tx, mut out_rx) = mpsc::channel::<Bytes>(8);

                let writer = tokio::spawn(async move {
                    while let Some(pkt) = out_rx.recv().await {
                        if ws_tx.send(Message::Binary(pkt)).await.is_err() {
                            break;
                        }
                    }
                });

                let frame_pump = {
                    let out_tx = out_tx.clone();
                    tokio::spawn(async move {
                        let mut last_seq = rx_frame.borrow().0;
                        while rx_frame.changed().await.is_ok() {
                            let (seq, data) = {
                                let borrowed = rx_frame.borrow_and_update();
                                (borrowed.0, borrowed.1.clone())
                            };
                            if seq == last_seq || data.is_empty() {
                                continue;
                            }
                            last_seq = seq;
                            if out_tx.send(data).await.is_err() {
                                break;
                            }
                        }
                    })
                };

                let cursor_pump = tokio::spawn(async move {
                    let mut last_seq = rx_cursor.borrow().0;
                    while rx_cursor.changed().await.is_ok() {
                        let (seq, data) = {
                            let borrowed = rx_cursor.borrow_and_update();
                            (borrowed.0, borrowed.1.clone())
                        };
                        if seq == last_seq || data.is_empty() {
                            continue;
                        }
                        last_seq = seq;
                        if out_tx.send(data).await.is_err() {
                            break;
                        }
                    }
                });

                while let Some(Ok(msg)) = ws_rx.next().await {
                    if let Message::Text(txt) = msg {
                        if let Ok(cmd) = serde_json::from_str::<ClientMsg>(&txt) {
                            let tx_opt = {
                                let guard = client_slot.lock().await;
                                guard.as_ref().map(|h| h.tx.clone())
                            };
                            if let Some(tx) = tx_opt {
                                let _ = tx.try_send(cmd);
                            }
                        }
                    } else if matches!(msg, Message::Close(_)) {
                        break;
                    }
                }

                frame_pump.abort();
                cursor_pump.abort();
                writer.abort();
            });
        }
    });

    Ok(relay)
}
