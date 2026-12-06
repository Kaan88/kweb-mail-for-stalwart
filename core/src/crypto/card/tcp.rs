//! A card reached over TCP: the development simulator (`dev/cardsim`), for the CLI and tests. Never used by the app.
//!
//! Framing: a 4-byte big-endian length, then the APDU; the answer comes back the same way. Length 0 resets the
//! card and answers with its ATR.

use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Mutex,
};

use super::{CardFail, Transport};

/// One command and its answer.
pub type Exchange = (Vec<u8>, Vec<u8>);

pub struct TcpCard {
    stream: Mutex<TcpStream>,
    /// Every exchange `(command, answer)` when recording (for transcripts in tests).
    pub record: Option<Mutex<Vec<Exchange>>>,
}

fn io(_: std::io::Error) -> CardFail {
    CardFail::Transport("the simulator connection failed".into())
}

impl TcpCard {
    pub fn connect(addr: &str) -> Result<TcpCard, CardFail> {
        let stream = TcpStream::connect(addr).map_err(io)?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(30))).map_err(io)?;
        Ok(TcpCard { stream: Mutex::new(stream), record: None })
    }

    fn frame(&self, bytes: &[u8]) -> Result<Vec<u8>, CardFail> {
        let mut s = self.stream.lock().unwrap_or_else(|e| e.into_inner());
        s.write_all(&(bytes.len() as u32).to_be_bytes()).map_err(io)?;
        s.write_all(bytes).map_err(io)?;
        let mut len = [0u8; 4];
        s.read_exact(&mut len).map_err(io)?;
        let mut out = vec![0u8; u32::from_be_bytes(len) as usize];
        s.read_exact(&mut out).map_err(io)?;
        Ok(out)
    }

    /// Power-cycles the card (PIN status is cleared); returns the ATR.
    pub fn reset(&self) -> Result<Vec<u8>, CardFail> {
        self.frame(&[])
    }
}

impl Transport for TcpCard {
    fn transmit(&self, apdu: &[u8]) -> Result<Vec<u8>, CardFail> {
        let answer = self.frame(apdu)?;
        if let Some(rec) = &self.record {
            // A VERIFY carries the PIN: only its header is kept, the data is replaced by its length in stars.
            let kept = if apdu.get(1) == Some(&0x20) && apdu.len() > 5 { apdu[..5].to_vec() } else { apdu.to_vec() };
            rec.lock().unwrap_or_else(|e| e.into_inner()).push((kept, answer.clone()));
        }
        Ok(answer)
    }
}
