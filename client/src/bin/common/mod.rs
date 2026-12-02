use std::{io::{BufRead, BufReader, Write}, net::TcpStream};

use rtc::peer_connection::{sdp::RTCSessionDescription, transport::RTCIceCandidateInit};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub enum Packet {
    HelloSender,
    HelloReceiver,
    Offer(RTCSessionDescription),
    Answer(RTCSessionDescription),
    Candidates(Vec<RTCIceCandidateInit>),
}

pub struct SignallingConnection {
    stream: TcpStream,
    buffer: BufReader<TcpStream>,
}

impl SignallingConnection {
    pub fn new(stream: TcpStream) -> Self {
        let buffer = BufReader::new(stream.try_clone().unwrap());

        Self {
            stream,
            buffer,
        }
    }

    pub fn recv(&mut self) -> Packet {
        let mut buf = String::new();
        self.buffer.read_line(&mut buf).unwrap();

        serde_json::from_str(&buf).unwrap()
    }

    pub fn send(&mut self, packet: Packet) {
        self.stream.write(&(serde_json::to_string(&packet).unwrap() + "\n").into_bytes()).unwrap();
    }
}