use std::{io::{BufRead, BufReader}, net::{TcpListener, UdpSocket}, thread};
use env_logger::Env;
use log::{error, info, trace};
use clap::Parser;

use crate::{audio::audio_thread, game::game_thread, packet::{ControlPacket, GamePacket}};

mod packet;
mod audio;
mod util;
mod game;

const HOST: &str = "127.0.0.1";
const UDP_PORT: u16 = 5555;
const TCP_PORT: u16 = 5556;

#[derive(Parser, Debug)]
struct Cli {
}

fn main() {
    let cli = Cli::parse();

    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();

    let (game_data_sender, game_data_receiver) = std::sync::mpsc::channel::<GamePacket>();
    let audio_thread = thread::spawn(move || audio_thread(game_data_receiver));

    let udp_socket = match UdpSocket::bind((HOST, UDP_PORT)) {
        Ok(socket) => socket,
        Err(err) => {
            error!("Error binding UDP socket: {err}");
            return;
        },
    };
    let tcp_listener = match TcpListener::bind((HOST, TCP_PORT)) {
        Ok(listener) => listener,
        Err(err) => {
            error!("Error binding TCP listener: {err}");
            return;
        },
    };
    info!("Listening on {HOST}");
    info!("UDP port: {UDP_PORT}");
    info!("TCP port: {TCP_PORT}");

    let game_thread = thread::spawn(move || game_thread(udp_socket, game_data_sender));

    for stream in tcp_listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(err) => {
                error!("Incoming TCP connection failed: {err}");
                continue;
            }
        };

        // Might not matter if this fails
        let peer = match stream.peer_addr() {
            Ok(peer_addr) => peer_addr,
            Err(err) => {
                error!("Error getting address from connection: {err}");
                continue;
            },
        };

        info!("New connection: {peer}");

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        loop {
            line.clear();

            match reader.read_line(&mut line) {
                // Zero bytes means stream has closed
                Ok(0) => {
                    info!("TCP stream closed, waiting for new connection...");
                    break;
                },
                Ok(_) => {
                    let packet: ControlPacket = match serde_json::from_str(line.trim_end()) {
                        Ok(packet) => packet,
                        Err(err) => {
                            error!("Invalid JSON line: {err}");
                            continue;
                        }
                    };

                    trace!("Got control packet: {packet:?}");

                    match packet {
                        ControlPacket::Heartbeat => trace!("Received heartbeat"),
                    }
                },
                Err(err) => {
                    error!("Error getting data from stream: {err}");
                    break;
                },
            };
        }
    }
}
