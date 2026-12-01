use std::{io, net::{TcpStream, UdpSocket}, time::{Duration, Instant}};

use bytes::BytesMut;
use log::{debug, info};
use rtc::{ice::candidate::{Candidate, CandidateConfig}, peer_connection::{RTCPeerConnection, RTCPeerConnectionBuilder, configuration::RTCConfigurationBuilder, event::{RTCDataChannelEvent, RTCPeerConnectionEvent, RTCTrackEvent}, message::{RTCMessage, TaggedRTCMessage}, state::{RTCIceConnectionState, RTCPeerConnectionState}, transport::{CandidateHostConfig, RTCIceCandidate, RTCIceServer}}, sansio::Protocol, shared::{TaggedBytesMut, TransportContext, TransportProtocol}};

use crate::common::{Packet, SignallingConnection};

mod common;

fn create_pc() -> (RTCPeerConnection, usize) {
    let mut pc = RTCPeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new()
            .with_ice_servers(vec![RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".to_string()],
                ..Default::default()
            }])
            .build()
        )
        .build(Instant::now())
        .unwrap();

    let dc = pc.create_data_channel("data", None).unwrap();
    let channel_id = dc.id();

    (pc, channel_id)
}

fn create_local_candidate() -> (Candidate, UdpSocket) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let candidate = CandidateHostConfig {
        base_config: CandidateConfig {
            network: "udp".to_string(),
            address: "127.0.0.1".to_string(),
            port: socket.local_addr().unwrap().port(),
            component: 1,
            ..Default::default()
        },
        ..Default::default()
    }
        .new_candidate_host()
        .unwrap();

    (candidate, socket)
}

fn rtc_event_loop(mut pc: RTCPeerConnection, socket: UdpSocket, channel_id: usize) {
    let mut buf = [0u8; 2000];
    let local_addr = socket.local_addr().unwrap();

    loop {
        while let Some(msg) = pc.poll_write() {
            socket.send_to(&msg.message, msg.transport.peer_addr).unwrap();
        }

        while let Some(event) = pc.poll_event() {
            match event {
                RTCPeerConnectionEvent::OnIceConnectionStateChangeEvent(state) => {
                    println!("ICE Connection State: {state}");
                    if state == RTCIceConnectionState::Failed {
                        break;
                    }
                }
                RTCPeerConnectionEvent::OnConnectionStateChangeEvent(state) => {
                    println!("Connection State: {state}");
                    if state == RTCPeerConnectionState::Failed {
                        return;
                    }
                }
                RTCPeerConnectionEvent::OnDataChannel(dc_event) => {
                    match dc_event {
                        RTCDataChannelEvent::OnOpen(opened_id) => {
                            if opened_id == channel_id {
                                if let Some(mut dc) = pc.data_channel(channel_id) {
                                    dc.send_text(Instant::now(), "Hello").unwrap();
                                }
                            }
                        }
                        _ => println!("Data channel event: {:?}", dc_event),
                    }
                }
                RTCPeerConnectionEvent::OnTrack(track_event) => {
                    match track_event {
                        RTCTrackEvent::OnOpen(init) => {
                            println!("Track opened: track_id={}, receiver_id={:?}",
                                init.track_id, init.receiver_id);
                        }
                        RTCTrackEvent::OnClose(track_id) => {
                            println!("Track closed: {track_id}");
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        while let Some(TaggedRTCMessage { message, .. }) = pc.poll_read() {
            match message {
                RTCMessage::RtpPacket(track_id, _rtp_packet) => {
                    println!("Received RTP packet on track {track_id}");
                    // Process RTP packet
                }
                RTCMessage::RtcpPacket(receiver_id, _rtcp_packets) => {
                    println!("Received RTCP packets on receiver {:?}", receiver_id);
                    // Process RTCP packets
                }
                RTCMessage::DataChannelMessage(channel_id, message) => {
                    println!("Received data channel message on channel {:?}, {}", channel_id, String::from_utf8_lossy(&message.data));
                    // Process data channel message
                }
                // RTCMessage is #[non_exhaustive]: a wildcard arm is required.
                _ => {}
            }
        }

        let now = Instant::now();
        let deadline = pc.poll_timeout()
            .unwrap_or(now + Duration::from_secs(86_400));
        let delay = deadline.saturating_duration_since(now);

        if delay.is_zero() {
            pc.handle_timeout(Instant::now()).unwrap();
            continue;
        }

        socket.set_read_timeout(Some(delay)).unwrap();

        match socket.recv_from(&mut buf) {
            Ok((n, peer_addr)) => {
                pc.handle_read(TaggedBytesMut {
                    now: Instant::now(),
                    transport: TransportContext {
                        local_addr,
                        peer_addr,
                        ecn: None,
                        transport_protocol: TransportProtocol::UDP,
                    },
                    message: BytesMut::from(&buf[..n]),
                }).unwrap();
            }
            Err(e) if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) => {
                pc.handle_timeout(Instant::now()).unwrap();
            }
            Err(_e) => panic!(),
        }
    }
}

#[test]
fn peer() {
    env_logger::builder().is_test(true).init();

    let stream = TcpStream::connect("127.0.0.1:6666").unwrap();

    let mut connection = SignallingConnection::new(stream);

    match connection.recv() {
        Packet::HelloSender => {
            info!("I am a sender");

            let (mut pc, channel_id) = create_pc();

            // Send offer
            let offer = pc.create_offer(None).unwrap();
            pc.set_local_description(Instant::now(), offer.clone()).unwrap();

            connection.send(Packet::Offer(offer.clone()));
            debug!("Sent offer: {offer}");

            let Packet::Answer(answer) = connection.recv() else {panic!()};
            debug!("Received receiver's answer: {answer}");
            pc.set_remote_description(Instant::now(), answer).unwrap();

            // TODO: STUN candidate
            let (candidate, socket) = create_local_candidate();

            let init = RTCIceCandidate::from(&candidate).to_json().unwrap();
            pc.add_local_candidate(init.clone()).unwrap();
            connection.send(Packet::Candidate(init.clone()));
            debug!("Sent ICE candidate: {init:?}");

            let Packet::Candidate(candidate) = connection.recv() else {panic!()};
            debug!("Received receivers's candidate: {candidate:?}");
            pc.add_remote_candidate(candidate).unwrap();

            rtc_event_loop(pc, socket, channel_id);
        },
        common::Packet::HelloReceiver => {
            info!("I am a receiver");

            let (mut pc, channel_id) = create_pc();

            let Packet::Offer(offer) = connection.recv() else {panic!()};
            debug!("Received sender's offer: {offer}");
            pc.set_remote_description(Instant::now(), offer).unwrap();

            let answer = pc.create_answer(None).unwrap();
            pc.set_local_description(Instant::now(), answer.clone()).unwrap();

            connection.send(Packet::Answer(answer.clone()));
            debug!("Sent answer: {answer}");

            let Packet::Candidate(candidate) = connection.recv() else {panic!()};
            debug!("Received sender's candidate: {candidate:?}");
            pc.add_remote_candidate(candidate).unwrap();

            // TODO: STUN candidate
            let (candidate, socket) = create_local_candidate();

            let init = RTCIceCandidate::from(&candidate).to_json().unwrap();
            pc.add_local_candidate(init.clone()).unwrap();
            connection.send(Packet::Candidate(init.clone()));
            debug!("Sent ICE candidate: {init:?}");

            rtc_event_loop(pc, socket, channel_id);
        },
        _ => (),
    }
}