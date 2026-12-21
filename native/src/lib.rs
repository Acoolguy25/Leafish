//! Leafish's native 1.20.1 client path. Isolated from the legacy packet table.
#[path = "../../src/render/atlas.rs"]
pub mod atlas;
#[path = "../../shared/src/axis.rs"]
pub mod axis;
#[path = "../../shared/src/direction.rs"]
pub mod direction;
#[path = "../../protocol/src/types/bit/map.rs"]
pub mod map;
pub mod storage;

use anyhow::{Context, Result, ensure};
pub use direction::Direction;
use valence_protocol::{Decode, Packet, VarInt, decode::PacketFrame, packets::play::*};

pub const VERSION: &str = "1.20.1";
pub const PROTOCOL: i32 = 763;
const _: () = assert!(valence_protocol::PROTOCOL_VERSION == PROTOCOL);
pub const FACES: [Direction; 6] = [
    Direction::Up,
    Direction::Down,
    Direction::East,
    Direction::West,
    Direction::South,
    Direction::North,
];

#[derive(Debug, PartialEq)]
pub enum Terrain {
    // Cells in Leafish chunk-section order (y, z, x, with x fastest).
    Column { chunk: [i32; 2], blocks: Vec<u16> },
    Unload([i32; 2]),
    Blocks(Vec<([i32; 3], u16)>),
}

/// 1.20.1 overworld, with a selectable vertical range for bounded game modes.
pub fn terrain(frame: &PacketFrame, height: std::ops::Range<i32>) -> Result<Option<Terrain>> {
    ensure!(
        height.start >= -64 && height.end <= 320 && !height.is_empty(),
        "bad height"
    );
    let event = match frame.id {
        ChunkDataS2c::ID => {
            let msg = frame.decode::<ChunkDataS2c>()?;
            let mut data = msg.blocks_and_biomes;
            let mut blocks = Vec::with_capacity(height.len() * 256);
            for y in (-64..320).step_by(16) {
                let count = u16::decode(&mut data)?;
                ensure!(count <= 4096, "bad section size");
                let section = palette(&mut data, 4096)?;
                let lo = (height.start - y).clamp(0, 16) as usize * 256;
                let hi = (height.end - y).clamp(0, 16) as usize * 256;
                section.append(lo, hi, &mut blocks)?;
                palette(&mut data, 64)?;
            }
            ensure!(data.is_empty(), "unexpected chunk tail");
            Terrain::Column {
                chunk: [msg.pos.x, msg.pos.z],
                blocks,
            }
        }
        UnloadChunkS2c::ID => {
            let msg = frame.decode::<UnloadChunkS2c>()?;
            Terrain::Unload([msg.pos.x, msg.pos.z])
        }
        BlockUpdateS2c::ID => {
            let msg = frame.decode::<BlockUpdateS2c>()?;
            Terrain::Blocks(vec![(msg.position.into(), msg.block_id.0.try_into()?)])
        }
        ChunkDeltaUpdateS2c::ID => {
            let msg = frame.decode::<ChunkDeltaUpdateS2c>()?;
            let pos = msg.chunk_section_position;
            // Signed fields, X:22 Z:22 Y:20.
            let x = (pos >> 42) as i32 * 16;
            let z = ((pos << 22) >> 42) as i32 * 16;
            let y = ((pos << 44) >> 44) as i32 * 16;
            let mut edits = Vec::with_capacity(msg.blocks.len());
            for entry in msg.blocks.iter() {
                let value = entry.0;
                let off = |shift: u32| ((value >> shift) & 15) as i32;
                edits.push((
                    [x + off(8), y + off(0), z + off(4)],
                    (value >> 12).try_into()?,
                ));
            }
            Terrain::Blocks(edits)
        }
        _ => return Ok(None),
    };
    Ok(Some(event))
}

enum Palette {
    Single(u16),
    Packed { ids: Vec<u16>, data: map::Map },
}
impl Palette {
    fn append(self, lo: usize, hi: usize, out: &mut Vec<u16>) -> Result<()> {
        match self {
            Self::Single(id) => out.resize(out.len() + hi - lo, id),
            Self::Packed { ids, data } => {
                for i in lo..hi {
                    let idx = data.get(i);
                    out.push(if ids.is_empty() {
                        idx as u16
                    } else {
                        *ids.get(idx).context("invalid palette index")?
                    });
                }
            }
        }
        Ok(())
    }
}

// Modern counterpart to src/world/mod.rs section loading. Each entry is
// entirely inside one word. Single-valued palettes have no data words.
fn palette(input: &mut &[u8], len: usize) -> Result<Palette> {
    let bits = u8::decode(input)? as usize;
    let var = |input: &mut &[u8]| -> Result<u16> { Ok(VarInt::decode(input)?.0.try_into()?) };
    if bits == 0 {
        let id = var(input)?;
        ensure!(var(input)? == 0, "single palette with data");
        return Ok(Palette::Single(id));
    }
    let (min, max) = if len == 4096 { (4, 8) } else { (1, 3) };
    ensure!((min..=16).contains(&bits), "unsupported bit width");
    let mut ids = Vec::new();
    if bits <= max {
        let count = var(input)? as usize;
        ensure!((1..=1 << bits).contains(&count), "bad palette length");
        for _ in 0..count {
            ids.push(var(input)?);
        }
    }
    let count = var(input)? as usize;
    ensure!(count == len.div_ceil(64 / bits), "bad packed word count");
    let mut words = Vec::with_capacity(count);
    for _ in 0..count {
        words.push(u64::decode(input)?);
    }
    Ok(Palette::Packed {
        ids,
        data: map::Map::from_raw(words, bits, true),
    })
}

/// Server list check for a single address explicitly entered by the player.
/// Call on a worker thread, since both DNS and the request can block.
pub fn check_server(address: &str) -> Result<std::net::SocketAddr> {
    use std::{
        io::{Read, Write},
        net::{TcpStream, ToSocketAddrs},
        time::Duration,
    };
    use valence_protocol::{
        PacketDecoder, PacketEncoder,
        packets::{
            handshaking::{HandshakeC2s, handshake_c2s::HandshakeNextState},
            status::*,
        },
    };
    let timeout = Duration::from_secs(4);
    let (host, port) = address.rsplit_once(':').context("Expected server:port")?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let mut socket = (host, port.parse::<u16>()?)
        .to_socket_addrs()?
        .take(4)
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
        .context("Could not reach server")?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    let remote = socket.peer_addr()?;
    let mut encoder = PacketEncoder::new();
    encoder.append_packet(&HandshakeC2s {
        protocol_version: VarInt(PROTOCOL),
        server_address: host,
        server_port: remote.port(),
        next_state: HandshakeNextState::Status,
    })?;
    encoder.append_packet(&QueryRequestC2s)?;
    socket.write_all(&encoder.take())?;
    let mut decoder = PacketDecoder::new();
    let mut buf = [0u8; 4096];
    let start = std::time::Instant::now();
    loop {
        ensure!(start.elapsed() < timeout, "Server list request timed out");
        let n = socket.read(&mut buf)?;
        ensure!(n > 0, "Server closed during status request");
        decoder.queue_slice(&buf[..n]);
        if let Some(frame) = decoder.try_next_packet()? {
            let response = frame.decode::<QueryResponseS2c>()?;
            let status: serde_json::Value = serde_json::from_str(response.json)?;
            ensure!(
                status["version"]["protocol"] == PROTOCOL,
                "Expected Minecraft {VERSION} (protocol {PROTOCOL})"
            );
            return Ok(remote);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valence_protocol::{Encode, PacketDecoder, PacketEncoder, VarLong};
    #[test]
    fn padded_and_direct() -> Result<()> {
        for bits in [4u8, 5, 6, 7, 8, 15] {
            let mut bytes = vec![bits];
            if bits <= 8 {
                bytes.extend([2, 0, 1]);
            }
            let per = 64 / bits as usize;
            let count = 4096usize.div_ceil(per);
            VarInt(count as i32).encode(&mut bytes)?;
            for i in 0..count {
                let mut word = 0u64;
                for j in 0..per {
                    word |= (((i * per + j) % 2) as u64) << (j * bits as usize);
                }
                word.encode(&mut bytes)?;
            }
            let mut out = vec![];
            palette(&mut bytes.as_slice(), 4096)?.append(0, 4096, &mut out)?;
            assert!(out.iter().enumerate().all(|(i, v)| *v == (i % 2) as u16));
        }
        Ok(())
    }
    #[test]
    fn malformed_and_truncated_palettes() {
        for mut b in [
            &[0, 1, 1][..],
            &[4, 0],
            &[16, 1, 0],
            &[255],
            &[4, 2, 0, 1, 128, 2],
        ] {
            assert!(palette(&mut b, 4096).is_err());
        }
    }
    #[test]
    fn negative_section_positions() -> Result<()> {
        let mut encoder = PacketEncoder::new();
        encoder.append_packet(&ChunkDeltaUpdateS2c {
            chunk_section_position: -1,
            blocks: vec![VarLong((42 << 12) | 0x123)].into(),
        })?;
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet()?.unwrap();
        assert_eq!(
            terrain(&frame, -64..320)?,
            Some(Terrain::Blocks(vec![([-15, -13, -14], 42)]))
        );
        Ok(())
    }
}
