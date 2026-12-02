use std::io::{self, BufRead};
use tokio::net::TcpStream;

use shared::{net::send_packet, protocol::ProtocolRequest};

#[tokio::main]
async fn main() -> io::Result<()> {
  let mut stream = match TcpStream::connect("127.0.0.1:7478").await {
    Ok(s) => s,
    Err(e) => {
      eprintln!("Failed to connect to 127.0.0.1:7478: {e}");
      return Err(e);
    }
  };

  let mut buffer = String::new();
  let stdin = io::stdin();
  let mut stdin_lock = stdin.lock();

  loop {
    buffer.clear();
    stdin_lock.read_line(&mut buffer)?;

    if buffer.is_empty() {
      break;
    } else if buffer.starts_with("//") {
      continue;
    }

    match ron::from_str::<ProtocolRequest>(&buffer) {
      Ok(req) => {
        if let Err(e) = send_packet(&mut stream, &req).await {
          eprintln!("Failed to send request: {e:?}");
          break;
        }
      }
      Err(err) => eprintln!("Parse error: {err:?} on:\n{buffer}"),
    }
  }

  Ok(())
}
