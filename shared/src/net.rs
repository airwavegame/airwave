use std::io;

use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Error type for framed packet I/O.
#[derive(Debug)]
pub enum NetError {
  Io(io::Error),
  Postcard(postcard::Error),
}

impl From<io::Error> for NetError {
  fn from(e: io::Error) -> Self {
    NetError::Io(e)
  }
}

impl From<postcard::Error> for NetError {
  fn from(e: postcard::Error) -> Self {
    NetError::Postcard(e)
  }
}

/// Reads a length-prefixed, postcard-encoded packet from `reader`.
///
/// Frame format: 4-byte LE length header followed by the payload bytes.
pub async fn recv_packet<T, R>(reader: &mut R) -> Result<T, NetError>
where
  T: DeserializeOwned,
  R: AsyncReadExt + Unpin,
{
  let mut len_buf = [0u8; 4];
  reader.read_exact(&mut len_buf).await?;
  let len = u32::from_le_bytes(len_buf) as usize;

  let mut payload = vec![0u8; len];
  reader.read_exact(&mut payload).await?;

  Ok(postcard::from_bytes(&payload)?)
}

/// Serializes `value` with postcard and writes it as a length-prefixed packet
/// to `writer`.
///
/// Frame format: 4-byte LE length header followed by the payload bytes.
pub async fn send_packet<T, W>(
  writer: &mut W,
  value: &T,
) -> Result<(), NetError>
where
  T: Serialize,
  W: AsyncWriteExt + Unpin,
{
  let payload = postcard::to_allocvec(value)?;
  let len = payload.len() as u32;
  writer.write_all(&len.to_le_bytes()).await?;
  writer.write_all(&payload).await?;
  Ok(())
}
