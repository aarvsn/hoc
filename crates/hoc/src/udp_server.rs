//! The DSUDP server thread.
//!
//! Binds `127.0.0.1:<port>` (default 26760) and speaks the
//! `DSUC`/`DSUS` protocol from [`hoc_core::udp_proto`] so PS4 Remote Play
//! and other motion-aware clients can consume pad data.
//!
//! The thread multiplexes two inputs:
//!
//! * datagrams from clients (requests → responses, interest registration),
//! * `PadData` frames pushed by controller workers at report rate.
//!
//! Clients must re-announce their interest every <5 seconds; stale client
//! entries are pruned, mirroring the original implementation.

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hoc_core::state::Ds4State;
use hoc_core::udp_proto::{self, ClientRequest, PadMeta};

use crate::service::{ControllerSnapshot, Shared, MAX_CONTROLLERS};

/// One pad frame queued for broadcast.
pub struct PadData {
    pub slot: u8,
    pub meta: PadMeta,
    pub state: Ds4State,
}

/// Interest bookkeeping for one client endpoint.
struct ClientInterests {
    all_pads: Option<Instant>,
    pad_ids: [Option<Instant>; MAX_CONTROLLERS],
    pad_macs: HashMap<[u8; 6], Instant>,
}

impl ClientInterests {
    fn new() -> ClientInterests {
        ClientInterests {
            all_pads: None,
            pad_ids: [None; MAX_CONTROLLERS],
            pad_macs: HashMap::new(),
        }
    }

    fn interested_in(&self, slot: u8, mac: &[u8; 6]) -> bool {
        if let Some(t) = self.all_pads {
            if t.elapsed() < INTEREST_TTL {
                return true;
            }
        }
        if (slot as usize) < MAX_CONTROLLERS {
            if let Some(t) = self.pad_ids[slot as usize] {
                if t.elapsed() < INTEREST_TTL {
                    return true;
                }
            }
        }
        if let Some(t) = self.pad_macs.get(mac) {
            if t.elapsed() < INTEREST_TTL {
                return true;
            }
        }
        false
    }

    /// Whether the whole entry is stale enough to drop.
    fn fully_stale(&self) -> bool {
        let any_live = self
            .all_pads
            .is_some_and(|t| t.elapsed() < INTEREST_TTL)
            || self.pad_ids.iter().any(|t| t.is_some_and(|t| t.elapsed() < INTEREST_TTL))
            || self.pad_macs.values().any(|t| t.elapsed() < INTEREST_TTL);
        !any_live
    }
}

/// Interest expiry, matching the original's 5 second rule.
const INTEREST_TTL: Duration = Duration::from_secs(5);

/// Handle used by workers to enqueue frames; cheap to clone.
pub struct UdpBroadcaster {
    tx: Mutex<Sender<PadData>>,
    enabled: Arc<AtomicBool>,
    port: Mutex<u16>,
    running: Arc<AtomicBool>,
}

impl UdpBroadcaster {
    /// Enqueue one frame for broadcast (no-op while disabled).
    pub fn push(&self, data: PadData) {
        if !self.enabled.load(Ordering::Relaxed) || !self.running.load(Ordering::Relaxed) {
            return;
        }
        let _ = self.tx.lock().unwrap().send(data);
    }

    pub fn port(&self) -> u16 {
        *self.port.lock().unwrap()
    }

    /// Signal the server thread to stop.
    pub fn shutdown(&self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

/// Server identity in DSUDP responses (arbitrary, clients treat it opaquely;
/// "HOC1" is a nice touch).
const SERVER_ID: u32 = 0x3143_4F48; // "HOC1" little-endian.

/// Spawn the UDP server thread.
pub fn spawn(shared: Shared, enabled: Arc<AtomicBool>, port: u16) -> Arc<UdpBroadcaster> {
    let (tx, rx): (Sender<PadData>, Receiver<PadData>) = std::sync::mpsc::channel();
    let running = Arc::new(AtomicBool::new(true));
    let port_cell = Mutex::new(port);

    std::thread::Builder::new()
        .name("hoc-udp".into())
        .spawn({
            let shared = shared.clone();
            let running = Arc::clone(&running);
            move || server_loop(shared, rx, running)
        })
        .expect("failed to spawn UDP server thread");

    shared.with(|s| s.udp_status = format!("listening on 127.0.0.1:{port}"));
    shared.log(&format!("DSUDP server listening on 127.0.0.1:{port}"));

    Arc::new(UdpBroadcaster {
        tx: Mutex::new(tx),
        enabled,
        port: port_cell,
        running,
    })
}

fn server_loop(shared: Shared, pad_rx: Receiver<PadData>, running: Arc<AtomicBool>) {
    let port = shared.read(|s| s.udp_port);
    let socket = match UdpSocket::bind(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            shared.log(&format!("DSUDP bind 127.0.0.1:{port} failed: {e}"));
            shared.with(|s| s.udp_status = "bind failed".into());
            return;
        }
    };
    if let Err(e) = socket.set_read_timeout(Some(Duration::from_millis(100))) {
        shared.log(&format!("DSUDP read timeout failed: {e}"));
    }

    let mut clients: HashMap<SocketAddr, ClientInterests> = HashMap::new();
    let mut recv_buf = [0u8; 1024];

    while running.load(Ordering::Relaxed) {
        // --- client datagrams ----------------------------------------------
        match socket.recv_from(&mut recv_buf) {
            Ok((len, peer)) => {
                if let Some(req) = udp_proto::decode_request(&recv_buf[..len]) {
                    handle_request(&socket, &shared, &mut clients, peer, req);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => {
                shared.log_verbose(&format!("DSUDP recv error: {e}"));
            }
        }

        // --- pad frames from workers ----------------------------------------
        while let Ok(data) = pad_rx.try_recv() {
            broadcast(&socket, &mut clients, data);
        }

        // --- prune stale clients -----------------------------------------------
        clients.retain(|_, interests| !interests.fully_stale());
    }
    shared.log("DSUDP server stopped");
}

fn handle_request(
    socket: &UdpSocket,
    shared: &Shared,
    clients: &mut HashMap<SocketAddr, ClientInterests>,
    peer: SocketAddr,
    req: ClientRequest,
) {
    match req {
        ClientRequest::VersionReq => {
            let pkt = udp_proto::encode_version_rsp(SERVER_ID);
            let _ = socket.send_to(&pkt, peer);
        }
        ClientRequest::ListPorts { pad_ids } => {
            for pad_id in pad_ids {
                if let Some(meta) = meta_for_slot(shared, pad_id) {
                    let pkt = udp_proto::encode_port_info(SERVER_ID, &meta);
                    let _ = socket.send_to(&pkt, peer);
                } else {
                    // Respond with a disconnected entry so clients see a
                    // closed slot (mirrors the original's portInfoGet).
                    let meta = PadMeta {
                        pad_id,
                        pad_state: udp_proto::PadState::Disconnected,
                        model: udp_proto::DsModel::None,
                        connection_type: udp_proto::DsConnection::None,
                        mac_address: [0; 6],
                        battery: udp_proto::DsBattery::None,
                        is_active: false,
                    };
                    let pkt = udp_proto::encode_port_info(SERVER_ID, &meta);
                    let _ = socket.send_to(&pkt, peer);
                }
            }
        }
        ClientRequest::PadDataReq { reg_flags, pad_id, mac } => {
            let entry = clients
                .entry(peer)
                .or_insert_with(ClientInterests::new);
            let now = Instant::now();
            if reg_flags == 0 {
                entry.all_pads = Some(now);
            } else {
                if reg_flags & 0x01 != 0 && (pad_id as usize) < MAX_CONTROLLERS {
                    entry.pad_ids[pad_id as usize] = Some(now);
                }
                if reg_flags & 0x02 != 0 {
                    entry.pad_macs.insert(mac, now);
                }
            }
        }
    }
}

fn broadcast(socket: &UdpSocket, clients: &mut HashMap<SocketAddr, ClientInterests>, data: PadData) {
    let PadData { slot, meta, state } = data;
    let pkt = udp_proto::encode_pad_data_rsp(SERVER_ID, &meta, &state);
    let mut recipients: Vec<SocketAddr> = Vec::new();
    for (peer, interests) in clients.iter() {
        if interests.interested_in(slot, &meta.mac_address) {
            recipients.push(*peer);
        }
    }
    for peer in recipients {
        let _ = socket.send_to(&pkt, peer);
    }
}

/// Build [`PadMeta`] for a slot from the GUI snapshots.
fn meta_for_slot(shared: &Shared, slot: u8) -> Option<PadMeta> {
    shared.read(|s| {
        s.controllers
            .iter()
            .find(|c: &&ControllerSnapshot| c.slot == slot)
            .map(|c| PadMeta {
                pad_id: c.slot,
                pad_state: udp_proto::PadState::Connected,
                model: udp_proto::DsModel::Ds4,
                connection_type: udp_proto::DsConnection::from(c.connection),
                mac_address: parse_mac(&c.mac),
                battery: PadMeta::battery_from_percent(c.battery, c.charging),
                is_active: true,
            })
    })
}

fn parse_mac(text: &str) -> [u8; 6] {
    let clean: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let mut out = [0u8; 6];
    for i in 0..6 {
        if clean.len() >= (i + 1) * 2 {
            out[i] = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).unwrap_or(0);
        }
    }
    out
}
