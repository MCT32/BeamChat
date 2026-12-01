use std::{net::UdpSocket, sync::mpsc::Sender};

use log::{error, trace};

use crate::packet::GamePacket;

pub fn game_thread(udp_socket: UdpSocket, game_data_sender: Sender<GamePacket>) {
    let mut buf = [0u8;1024];
    loop {
        match udp_socket.recv(&mut buf) {
            Ok(size) => {
                let packet: GamePacket = match serde_json::from_slice(&buf[..size]) {
                    Ok(packet) => packet,
                    Err(err) => {
                        error!("Invalid JSON line: {err}");
                        continue;
                    }
                };

                trace!("Got packet: {packet:?}");
                game_data_sender.send(packet).expect("Cannot send data to audio thread, the threat probably paniced");
            },
            Err(err) => {
                error!("Error getting data from stream: {err}");
                break;
            },
        };
    }
}