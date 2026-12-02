use core::net::SocketAddr;

use bevy::log::*;
use tokio::{net::TcpListener, sync::broadcast, sync::mpsc};

use shared::{
  net::{NetError, recv_packet, send_packet},
  protocol::{ProtocolReply, ProtocolRequest},
};

pub struct IncomingRequest {
  pub client: SocketAddr,
  pub request: ProtocolRequest,
}

impl IncomingRequest {
  pub fn new(client: SocketAddr, request: ProtocolRequest) -> Self {
    Self { client, request }
  }
}

impl IncomingRequest {
  pub fn to_direct_reply(self, reply: ProtocolReply) -> OutgoingReply {
    OutgoingReply {
      mode: ReplyMode::Direct(self.client),
      reply,
    }
  }

  pub fn to_boradcast_reply(self, reply: ProtocolReply) -> OutgoingReply {
    OutgoingReply {
      mode: ReplyMode::Broadcast,
      reply,
    }
  }

  pub fn to_relay_reply(self, reply: ProtocolReply) -> OutgoingReply {
    OutgoingReply {
      mode: ReplyMode::BroadcastExcept(self.client),
      reply,
    }
  }
}

#[derive(Debug, Clone)]
pub enum ReplyMode {
  Direct(SocketAddr),
  Broadcast,
  BroadcastExcept(SocketAddr),
}

#[derive(Debug, Clone)]
pub struct OutgoingReply {
  pub mode: ReplyMode,
  pub reply: ProtocolReply,
}

impl OutgoingReply {
  pub fn new(mode: ReplyMode, reply: ProtocolReply) -> Self {
    Self { mode, reply }
  }

  pub fn new_direct(to: SocketAddr, reply: ProtocolReply) -> Self {
    Self::new(ReplyMode::Direct(to), reply)
  }

  pub fn new_broadcast(reply: ProtocolReply) -> Self {
    Self::new(ReplyMode::Broadcast, reply)
  }

  pub fn new_relay(except: SocketAddr, reply: ProtocolReply) -> Self {
    Self::new(ReplyMode::BroadcastExcept(except), reply)
  }
}

/// Spawns a background thread that runs a single-threaded Tokio runtime.
pub fn spawn_tcp_server(
  req_sender: mpsc::UnboundedSender<IncomingRequest>,
  res_sender: broadcast::Sender<OutgoingReply>,
  address: SocketAddr,
) {
  std::thread::spawn(move || {
    tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("failed to build tokio runtime for TCP server")
      .block_on(run(req_sender, res_sender, address));
  });
}

/// Binds like `TcpListener::bind`, but an IPv6 address also accepts IPv4
/// (dual-stack). Windows defaults `IPV6_V6ONLY` to on, so `[::]` would
/// otherwise reject IPv4 clients there.
fn bind(address: SocketAddr) -> std::io::Result<TcpListener> {
  use socket2::{Domain, Socket, Type};

  let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
  if address.is_ipv6() {
    socket.set_only_v6(false)?;
  }
  // Matches tokio's `TcpListener::bind`.
  #[cfg(unix)]
  socket.set_reuse_address(true)?;
  socket.set_nonblocking(true)?;
  socket.bind(&address.into())?;
  socket.listen(1024)?;
  TcpListener::from_std(socket.into())
}

async fn run(
  req_sender: mpsc::UnboundedSender<IncomingRequest>,
  res_sender: broadcast::Sender<OutgoingReply>,
  address: SocketAddr,
) {
  let listener = match bind(address) {
    Ok(l) => l,
    Err(e) => {
      error!("TCP server failed to bind to {address}: {e}");
      // Exit so a launcher/supervisor sees the failure instead of a
      // listener-less server running forever.
      std::process::exit(1);
    }
  };

  info!("TCP server listening on {address}");

  loop {
    match listener.accept().await {
      Ok((stream, addr)) => {
        let (stream_read, stream_write) = stream.into_split();
        debug!("New TCP connection from {addr}");
        let sender = req_sender.clone();
        let receiver = res_sender.subscribe();
        tokio::spawn(handle_requests(stream_read, addr, sender));
        tokio::spawn(handle_replies(stream_write, addr, receiver));
      }
      Err(e) => {
        error!("TCP accept error: {e}");
      }
    }
  }
}

async fn handle_requests(
  mut stream: tokio::net::tcp::OwnedReadHalf,
  addr: SocketAddr,
  sender: mpsc::UnboundedSender<IncomingRequest>,
) {
  loop {
    let request: ProtocolRequest = match recv_packet(&mut stream).await {
      Ok(r) => r,
      Err(NetError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
        break;
      }
      Err(NetError::Io(e)) => {
        warn!("TCP read error from {addr}: {e}");
        break;
      }
      Err(NetError::Postcard(e)) => {
        warn!("Failed to deserialize ProtocolRequest from {addr}: {e}");
        continue;
      }
    };

    sender.send(IncomingRequest::new(addr, request)).unwrap();
  }

  debug!("TCP connection from {addr} closed");
}

async fn handle_replies(
  mut stream: tokio::net::tcp::OwnedWriteHalf,
  addr: SocketAddr,
  mut receiver: broadcast::Receiver<OutgoingReply>,
) {
  loop {
    let res = receiver.recv().await;
    match res {
      Ok(res) => {
        let send_it = match res.mode {
          ReplyMode::Direct(socket_addr) => addr == socket_addr,
          ReplyMode::Broadcast => true,
          ReplyMode::BroadcastExcept(socket_addr) => addr != socket_addr,
        };
        if send_it && let Err(e) = send_packet(&mut stream, &res.reply).await {
          warn!("TCP write error to {addr}: {e:?}");
          break;
        }
      }
      Err(err) => {
        error!("broadcast receiver error: {err}");
        return;
      }
    }
  }
}
