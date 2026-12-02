use std::sync::Mutex;
use std::time::Duration;

use bevy::prelude::*;
use tokio::{net::TcpStream, sync::mpsc};

use shared::{
  net::{NetError, recv_packet, send_packet},
  protocol::{ProtocolReply, ProtocolRequest},
};

/// Bevy resource for triggering the TCP connection to the server.
/// Call [`TcpConnectSender::connect`] with the server address once the user
/// has confirmed it in the UI.
#[derive(Resource)]
pub struct TcpConnectSender {
  tx: mpsc::UnboundedSender<String>,
}

impl TcpConnectSender {
  pub fn connect(&self, addr: String) {
    if let Err(e) = self.tx.send(addr) {
      error!("TCP connect channel closed: {e}");
    }
  }
}

/// Bevy resource for sending fire-and-forget requests to the server.
#[derive(Resource)]
pub struct TcpClientChannel {
  tx: mpsc::UnboundedSender<ProtocolRequest>,
}

impl TcpClientChannel {
  pub fn send(&self, req: ProtocolRequest) {
    if let Err(e) = self.tx.send(req) {
      error!("TCP client channel closed: {e}");
    }
  }
}

/// Bevy resource for receiving events broadcast from the server.
#[derive(Resource)]
pub struct TcpEventReceiver {
  pub rx: Mutex<mpsc::UnboundedReceiver<ProtocolReply>>,
}

/// Sent when the TCP connection is lost.
pub struct Disconnected;

/// Resource for detecting when the TCP connection drops.
#[derive(Resource)]
pub struct TcpStatusReceiver {
  pub rx: Mutex<mpsc::UnboundedReceiver<Disconnected>>,
}

pub fn spawn_tcp_client() -> (
  TcpConnectSender,
  TcpClientChannel,
  TcpEventReceiver,
  TcpStatusReceiver,
) {
  let (connect_tx, connect_rx) = mpsc::unbounded_channel::<String>();
  let (req_tx, req_rx) = mpsc::unbounded_channel::<ProtocolRequest>();
  let (evt_tx, evt_rx) = mpsc::unbounded_channel::<ProtocolReply>();
  let (status_tx, status_rx) = mpsc::unbounded_channel::<Disconnected>();

  std::thread::spawn(move || {
    tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("failed to build tokio runtime for TCP client")
      .block_on(run(connect_rx, req_rx, evt_tx, status_tx));
  });

  (
    TcpConnectSender { tx: connect_tx },
    TcpClientChannel { tx: req_tx },
    TcpEventReceiver {
      rx: Mutex::new(evt_rx),
    },
    TcpStatusReceiver {
      rx: Mutex::new(status_rx),
    },
  )
}

async fn run(
  mut connect_rx: mpsc::UnboundedReceiver<String>,
  mut req_rx: mpsc::UnboundedReceiver<ProtocolRequest>,
  evt_tx: mpsc::UnboundedSender<ProtocolReply>,
  status_tx: mpsc::UnboundedSender<Disconnected>,
) {
  let addr = match connect_rx.recv().await {
    Some(a) => a,
    None => {
      error!("TCP connect channel closed before an address was received");
      return;
    }
  };

  loop {
    let mut stream = match TcpStream::connect(&addr).await {
      Ok(s) => s,
      Err(e) => {
        warn!("TCP client failed to connect to {addr}: {e}, retrying in 2s...");
        tokio::time::sleep(Duration::from_secs(2)).await;
        continue;
      }
    };

    info!("TCP client connected to {addr}");

    if let Err(e) = send_packet(&mut stream, &ProtocolRequest::Ping).await {
      error!("TCP client failed to send initial Ping: {e:?}");
      tokio::time::sleep(Duration::from_secs(2)).await;
      continue;
    }

    let (reader, writer) = stream.into_split();

    tokio::select! {
      _ = handle_writes(writer, &mut req_rx) => {},
      _ = handle_reads(reader, evt_tx.clone()) => {},
    }

    warn!("TCP client disconnected from {addr}, retrying in 2s...");
    let _ = status_tx.send(Disconnected);
    tokio::time::sleep(Duration::from_secs(2)).await;
  }
}

async fn handle_writes(
  mut stream: tokio::net::tcp::OwnedWriteHalf,
  rx: &mut mpsc::UnboundedReceiver<ProtocolRequest>,
) {
  while let Some(req) = rx.recv().await {
    if let Err(e) = send_packet(&mut stream, &req).await {
      error!("TCP client write error: {e:?}");
      break;
    }
  }
}

async fn handle_reads(
  mut stream: tokio::net::tcp::OwnedReadHalf,
  tx: mpsc::UnboundedSender<ProtocolReply>,
) {
  loop {
    let reply: ProtocolReply = match recv_packet(&mut stream).await {
      Ok(r) => r,
      Err(NetError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
        break;
      }
      Err(NetError::Io(e)) => {
        warn!("TCP client read error: {e}");
        break;
      }
      Err(NetError::Postcard(e)) => {
        warn!("Failed to deserialize ProtocolReply: {e}");
        continue;
      }
    };

    if tx.send(reply).is_err() {
      break;
    }
  }
}
