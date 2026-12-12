//! Transport abstractions for orthogonal Counter-Strike 1.6 server.
//!
//! Allows the authoritative server to run identically whether in-process (zero-copy
//! `wire-ring` SPSC ring buffers) or over real network sockets (`goldsrc-engine-net` UDP).

use bevy::prelude::*;
use wire_ring::{Consumer, HeapStorage, Producer, Ring};

const RING_CAPACITY: usize = 64 * 1024;
const HEADER_BYTES: usize = 8; // [client_id: u32 LE][len: u32 LE]

/// Abstract bi-directional packet transport boundary for the server.
pub trait ServerTransport: Send + Sync {
    /// Polls the next incoming packet from a client. Returns `(client_id, payload)`.
    fn poll_incoming(&mut self) -> Option<(u32, Vec<u8>)>;

    /// Sends an outgoing packet to a specific client.
    fn send_to(&mut self, client_id: u32, packet: &[u8]);

    /// Broadcasts a packet to all connected clients.
    fn broadcast(&mut self, packet: &[u8]);
}

/// In-Process / Embedded transport using `wire-ring` SPSC ring buffers for
/// zero-copy singleplayer or listen-server IPC.
pub struct InProcessTransport {
    c2s_tx: Producer<HeapStorage>,
    c2s_rx: Consumer<HeapStorage>,
    s2c_tx: Producer<HeapStorage>,
    s2c_rx: Consumer<HeapStorage>,
    dropped_s2c_packets: u64,
}

impl Default for InProcessTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl InProcessTransport {
    /// Creates a new in-process pair of `wire-ring` SPSC ring buffers.
    ///
    /// # Panics
    /// Panics if the fixed 64 KiB heap ring allocation fails.
    #[must_use]
    pub fn new() -> Self {
        let (c2s_tx, c2s_rx) =
            Ring::heap(RING_CAPACITY).expect("InProcessTransport c2s wire-ring allocation failed");
        let (s2c_tx, s2c_rx) =
            Ring::heap(RING_CAPACITY).expect("InProcessTransport s2c wire-ring allocation failed");
        Self {
            c2s_tx,
            c2s_rx,
            s2c_tx,
            s2c_rx,
            dropped_s2c_packets: 0,
        }
    }

    /// Returns the total number of server-to-client packets dropped due to ring backpressure.
    #[must_use]
    pub const fn dropped_s2c_packets(&self) -> u64 {
        self.dropped_s2c_packets
    }

    /// Pushes a client packet directly into the server's incoming `wire-ring`.
    pub fn push_from_client(&mut self, client_id: u32, packet: &[u8]) -> bool {
        write_framed(&mut self.c2s_tx, client_id, packet)
    }

    /// Pops the next packet sent from the server to the client.
    pub fn pop_for_client(&mut self) -> Option<(u32, Vec<u8>)> {
        read_framed(&mut self.s2c_rx)
    }
}

impl ServerTransport for InProcessTransport {
    fn poll_incoming(&mut self) -> Option<(u32, Vec<u8>)> {
        read_framed(&mut self.c2s_rx)
    }

    fn send_to(&mut self, client_id: u32, packet: &[u8]) {
        if !write_framed(&mut self.s2c_tx, client_id, packet) {
            self.dropped_s2c_packets = self.dropped_s2c_packets.saturating_add(1);
            tracing::warn!(
                client_id,
                bytes = packet.len(),
                dropped_s2c_packets = self.dropped_s2c_packets,
                "InProcessTransport s2c ring buffer full; dropping packet"
            );
        }
    }

    fn broadcast(&mut self, packet: &[u8]) {
        if !write_framed(&mut self.s2c_tx, 0, packet) {
            self.dropped_s2c_packets = self.dropped_s2c_packets.saturating_add(1);
            tracing::warn!(
                bytes = packet.len(),
                dropped_s2c_packets = self.dropped_s2c_packets,
                "InProcessTransport s2c ring buffer full; dropping broadcast packet"
            );
        }
    }
}

impl goldsrc_engine_api::ServerTransport for InProcessTransport {
    fn send_to(
        &mut self,
        addr: &str,
        data: &[u8],
    ) -> Result<usize, goldsrc_engine_api::TransportError> {
        let client_id = addr
            .parse::<u32>()
            .unwrap_or_else(|_| stitch_core::fnv1a_64(addr.as_bytes()) as u32);
        if write_framed(&mut self.s2c_tx, client_id, data) {
            Ok(data.len())
        } else {
            self.dropped_s2c_packets = self.dropped_s2c_packets.saturating_add(1);
            Err(goldsrc_engine_api::TransportError::WouldBlock)
        }
    }

    fn recv_from(
        &mut self,
        buf: &mut [u8],
    ) -> Result<Option<(usize, u32)>, goldsrc_engine_api::TransportError> {
        if self.c2s_rx.available_read() < HEADER_BYTES {
            return Ok(None);
        }
        let mut header = [0u8; HEADER_BYTES];
        if self.c2s_rx.read_slice(&mut header) != HEADER_BYTES {
            return Ok(None);
        }
        let client_id = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > buf.len() {
            // Drain oversized payload to keep ring framing aligned before returning error.
            let mut discard = [0u8; 256];
            let mut remaining = len;
            while remaining > 0 {
                let chunk = remaining.min(discard.len());
                let read = self.c2s_rx.read_slice(&mut discard[..chunk]);
                if read == 0 {
                    break;
                }
                remaining -= read;
            }
            return Err(goldsrc_engine_api::TransportError::BufferTooSmall);
        }
        if self.c2s_rx.read_slice(&mut buf[..len]) != len {
            return Err(goldsrc_engine_api::TransportError::Io);
        }
        Ok(Some((len, client_id)))
    }
}

/// Bevy resource wrapping the active [`InProcessTransport`].
#[derive(Resource, Default)]
pub struct ServerTransportResource {
    pub transport: InProcessTransport,
}

fn write_framed(tx: &mut Producer<HeapStorage>, client_id: u32, payload: &[u8]) -> bool {
    let total = HEADER_BYTES + payload.len();
    if tx.available_write() < total {
        return false;
    }
    let len_u32 = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    let mut header = [0u8; HEADER_BYTES];
    header[0..4].copy_from_slice(&client_id.to_le_bytes());
    header[4..8].copy_from_slice(&len_u32.to_le_bytes());
    if tx.write_slice(&header) != HEADER_BYTES {
        return false;
    }
    tx.write_slice(payload) == payload.len()
}

fn read_framed(rx: &mut Consumer<HeapStorage>) -> Option<(u32, Vec<u8>)> {
    if rx.available_read() < HEADER_BYTES {
        return None;
    }
    let mut header = [0u8; HEADER_BYTES];
    if rx.read_slice(&mut header) != HEADER_BYTES {
        return None;
    }
    let client_id = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;

    let mut payload = vec![0u8; len];
    if rx.read_slice(&mut payload) != len {
        return None;
    }
    Some((client_id, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wire_ring_in_process_transport_roundtrip() {
        let mut transport = InProcessTransport::new();
        assert!(transport.push_from_client(7, b"chooseteam 1"));
        let (cid, msg) = transport.poll_incoming().expect("packet should arrive");
        assert_eq!(cid, 7);
        assert_eq!(msg, b"chooseteam 1");

        transport.send_to(7, b"round_start");
        let (scid, smsg) = transport.pop_for_client().expect("reply should arrive");
        assert_eq!(scid, 7);
        assert_eq!(smsg, b"round_start");
    }
}
