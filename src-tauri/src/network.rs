use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub const SERVER_PORT: u16 = 25565;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanAddress {
    pub address: String,
    pub interface: String,
    pub preferred: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub port: u16,
    pub local_address: String,
    pub lan_addresses: Vec<LanAddress>,
}

fn route_preferred_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_unspecified() => Some(address),
        _ => None,
    }
}

fn is_virtual_interface(name: &str) -> bool {
    let lowered = name.to_lowercase();
    ["vethernet", "virtualbox", "vmware", "hyper-v", "loopback", "wsl", "docker", "vbox", "tailscale", "zerotier"]
        .iter()
        .any(|marker| lowered.contains(marker))
}

pub fn connection_info() -> ConnectionInfo {
    let preferred = route_preferred_ipv4();
    let mut addresses: Vec<LanAddress> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(address) if !address.is_loopback() && !address.is_link_local() && !address.is_unspecified() => {
                Some((interface.name.clone(), address))
            }
            _ => None,
        })
        .map(|(name, address)| LanAddress {
            preferred: Some(address) == preferred,
            interface: name,
            address: address.to_string(),
        })
        .collect();
    addresses.retain(|entry| entry.preferred || !is_virtual_interface(&entry.interface));
    addresses.sort_by_key(|entry| (!entry.preferred, !entry.address.starts_with("192.168."), entry.address.clone()));
    addresses.dedup_by(|left, right| left.address == right.address);
    ConnectionInfo {
        port: SERVER_PORT,
        local_address: format!("localhost:{SERVER_PORT}"),
        lan_addresses: addresses,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub online_players: u32,
    pub max_players: u32,
    pub version_name: Option<String>,
    pub protocol: Option<i64>,
    pub motd: Option<String>,
    pub latency_ms: u32,
    pub sample: Vec<String>,
}

#[derive(Deserialize)]
struct StatusResponse {
    version: Option<StatusVersion>,
    players: Option<StatusPlayers>,
    description: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct StatusVersion {
    name: Option<String>,
    protocol: Option<i64>,
}

#[derive(Deserialize)]
struct StatusPlayers {
    max: Option<u32>,
    online: Option<u32>,
    sample: Option<Vec<StatusPlayer>>,
}

#[derive(Deserialize)]
struct StatusPlayer {
    name: Option<String>,
}

fn write_varint(buffer: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    loop {
        if value & !0x7F == 0 {
            buffer.push(value as u8);
            return;
        }
        buffer.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

async fn read_varint(stream: &mut TcpStream) -> std::io::Result<i32> {
    let mut result: i32 = 0;
    for position in 0..5 {
        let byte = stream.read_u8().await?;
        result |= ((byte & 0x7F) as i32) << (7 * position);
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "VarInt too long"))
}

fn framed(payload: Vec<u8>) -> Vec<u8> {
    let mut packet = Vec::with_capacity(payload.len() + 5);
    write_varint(&mut packet, payload.len() as i32);
    packet.extend(payload);
    packet
}

fn flatten_description(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Object(map) => {
            let mut text = map.get("text").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
            if let Some(serde_json::Value::Array(extra)) = map.get("extra") {
                for part in extra {
                    text.push_str(&flatten_description(part));
                }
            }
            text
        }
        serde_json::Value::Array(parts) => parts.iter().map(flatten_description).collect(),
        _ => String::new(),
    }
}

async fn exchange(host: &str, port: u16) -> std::io::Result<PingResult> {
    let mut stream = TcpStream::connect((host, port)).await?;
    stream.set_nodelay(true)?;
    let mut handshake = Vec::new();
    write_varint(&mut handshake, 0x00);
    write_varint(&mut handshake, -1);
    write_varint(&mut handshake, host.len() as i32);
    handshake.extend(host.as_bytes());
    handshake.extend(port.to_be_bytes());
    write_varint(&mut handshake, 1);
    stream.write_all(&framed(handshake)).await?;
    stream.write_all(&framed(vec![0x00])).await?;

    let length = read_varint(&mut stream).await?;
    if !(1..=1_048_576).contains(&length) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid status length"));
    }
    let packet_id = read_varint(&mut stream).await?;
    if packet_id != 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected packet"));
    }
    let json_length = read_varint(&mut stream).await?;
    if !(0..=1_048_576).contains(&json_length) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid status payload"));
    }
    let mut json = vec![0u8; json_length as usize];
    stream.read_exact(&mut json).await?;
    let status: StatusResponse = serde_json::from_slice(&json)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;

    let started = Instant::now();
    let mut ping = vec![0x01];
    ping.extend(42i64.to_be_bytes());
    stream.write_all(&framed(ping)).await?;
    let latency_ms = match tokio::time::timeout(Duration::from_secs(2), async {
        let _ = read_varint(&mut stream).await?;
        let _ = read_varint(&mut stream).await?;
        stream.read_i64().await
    })
    .await
    {
        Ok(Ok(_)) => started.elapsed().as_millis() as u32,
        _ => started.elapsed().as_millis() as u32,
    };

    let players = status.players;
    Ok(PingResult {
        online_players: players.as_ref().and_then(|p| p.online).unwrap_or(0),
        max_players: players.as_ref().and_then(|p| p.max).unwrap_or(0),
        sample: players
            .and_then(|p| p.sample)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|player| player.name)
            .collect(),
        version_name: status.version.as_ref().and_then(|v| v.name.clone()),
        protocol: status.version.and_then(|v| v.protocol),
        motd: status.description.as_ref().map(flatten_description),
        latency_ms,
    })
}

pub async fn ping_local_server() -> Option<PingResult> {
    tokio::time::timeout(Duration::from_secs(3), exchange("127.0.0.1", SERVER_PORT))
        .await
        .ok()?
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_varints() {
        let mut buffer = Vec::new();
        write_varint(&mut buffer, 25565);
        assert_eq!(buffer, vec![0xdd, 0xc7, 0x01]);
        buffer.clear();
        write_varint(&mut buffer, -1);
        assert_eq!(buffer, vec![0xff, 0xff, 0xff, 0xff, 0x0f]);
    }

    #[test]
    fn flattens_chat_components() {
        let value = serde_json::json!({"text": "A ", "extra": [{"text": "Minecraft"}, " Server"]});
        assert_eq!(flatten_description(&value), "A Minecraft Server");
    }
}
