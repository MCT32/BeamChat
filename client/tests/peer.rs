use std::{collections::HashMap, io, net::{TcpStream, UdpSocket}, sync::mpsc::{Receiver, Sender}, time::{Duration, Instant}};

use bytes::{Bytes, BytesMut};
use cpal::{BufferSize, InputCallbackInfo, OutputCallbackInfo, SampleFormat, Stream, StreamConfig, traits::{DeviceTrait, HostTrait, StreamTrait}};
use log::{debug, info};
use opus::{Decoder, Encoder};
use rtc::{ice::candidate::{Candidate, CandidateConfig}, media_stream::MediaStreamTrack, peer_connection::{RTCPeerConnection, RTCPeerConnectionBuilder, configuration::{RTCConfigurationBuilder, media_engine::{MIME_TYPE_OPUS, MediaEngine}}, event::{RTCPeerConnectionEvent, RTCTrackEvent}, message::{RTCMessage, TaggedRTCMessage}, state::{RTCIceConnectionState, RTCPeerConnectionState}, transport::{CandidateHostConfig, RTCIceCandidate, RTCIceServer}}, rtp_transceiver::{RTCRtpSenderId, rtp_sender::{RTCRtpCodec, RTCRtpCodecParameters, RTCRtpCodingParameters, RTCRtpEncodingParameters, RtpCodecKind}}, sansio::Protocol, shared::{TaggedBytesMut, TransportContext, TransportProtocol}};
use uuid::Uuid;

use crate::common::{Packet, SignallingConnection};

mod common;

const SAMPLE_RATE: u32 = 48_000;
const BUFFER_SIZE: usize = ((SAMPLE_RATE as f32) * 0.02) as usize; // 20ms

fn create_pc() -> (RTCPeerConnection, u32, RTCRtpSenderId) {
    let codec_params = RTCRtpCodecParameters {
        rtp_codec: create_audio_codec(),
        payload_type: 111, // not sure what this does
        ..Default::default()
    };

    let mut media_engine = MediaEngine::default();
    media_engine.register_codec(codec_params, RtpCodecKind::Audio).unwrap();

    let mut pc = RTCPeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new()
            .with_ice_servers(vec![RTCIceServer {
                urls: vec!["stun:stun.l.google.com:19302".to_string()],
                ..Default::default()
            }])
            .build()
        )
        .with_media_engine(media_engine)
        .build(Instant::now())
        .unwrap();

    let track = create_audio_track();
    let ssrc = track.ssrcs().next().unwrap();
    let sender_id = pc.add_track(track).unwrap();

    (pc, ssrc, sender_id)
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

fn create_audio_codec() -> RTCRtpCodec {
    RTCRtpCodec {
        mime_type: MIME_TYPE_OPUS.to_owned(),
        clock_rate: SAMPLE_RATE,
        channels: 1,
        sdp_fmtp_line: "".to_owned(),
        rtcp_feedback: vec![],
    }
}

fn create_audio_track() -> MediaStreamTrack {
    MediaStreamTrack::new(
        "voice".to_string(),
        Uuid::new_v4().to_string(),
        "Voice".to_string(),
        RtpCodecKind::Audio,
        vec![RTCRtpEncodingParameters {
            rtp_coding_parameters: RTCRtpCodingParameters {
                ssrc: Some(rand::random::<u32>()),
                ..Default::default()
            },
            codec: create_audio_codec(),
            ..Default::default()
        }],
    )
}

fn audio_setup(audio_tx: Sender<Vec<u8>>, audio_rx: Receiver<Vec<u8>>) -> (Stream, Stream) {
    let host = cpal::default_host();

    let input_device = host.default_input_device().unwrap();
    let mut input_supported_configs_range = input_device.supported_input_configs().unwrap();
    let input_supported_config = input_supported_configs_range.find(|x| {
        x.sample_format() == SampleFormat::I16
        && x.channels() == 1
        && x.contains_rate(SAMPLE_RATE)
    }).and_then(|c| c.try_with_sample_rate(SAMPLE_RATE)).unwrap();
    let mut input_config: StreamConfig = input_supported_config.into();
    input_config.buffer_size = BufferSize::Fixed(BUFFER_SIZE as u32);

    let output_device = host.default_output_device().unwrap();
    let mut output_supported_configs_range = output_device.supported_output_configs().unwrap();
    let output_supported_config = output_supported_configs_range.find(|x| {
        x.sample_format() == SampleFormat::I16
        && x.channels() == 1
        && x.contains_rate(SAMPLE_RATE)
    }).and_then(|c| c.try_with_sample_rate(SAMPLE_RATE)).unwrap();
    let mut output_config: StreamConfig = output_supported_config.into();
    output_config.buffer_size = BufferSize::Fixed(BUFFER_SIZE as u32);

    let mut encoder = Encoder::new(SAMPLE_RATE, opus::Channels::Mono, opus::Application::Voip).unwrap();
    let mut decoder = Decoder::new(SAMPLE_RATE, opus::Channels::Mono).unwrap();

    let mut encoded_buf = [0u8; 4000];
    let input_stream = input_device.build_input_stream(
        input_config,
        move |samples: &[i16], _callback_info: &InputCallbackInfo| {
            let n = encoder.encode(samples, &mut encoded_buf).unwrap();

            let packet = encoded_buf[..n].to_vec();
            audio_tx.send(packet).unwrap();
        },
        |_| {},
        None
    ).unwrap();

    let mut decoded_buf = [0i16; BUFFER_SIZE];
    let output_stream = input_device.build_output_stream(
        output_config,
        move |samples: &mut [i16], _callback_info: &OutputCallbackInfo| {
            // TODO: Prevent backlog
            if let Ok(encoded) = audio_rx.try_recv() {
                // TODO: Try using FEC
                if let Ok(n) = decoder.decode(encoded.as_slice(), &mut decoded_buf, false) {
                    assert_eq!(n, decoded_buf.len());
                    samples.clone_from_slice(&decoded_buf);
                }
            }
        },
        |_| {},
        None
    ).unwrap();

    input_stream.play().unwrap();
    output_stream.play().unwrap();

    (input_stream, output_stream)
}

fn rtc_event_loop(mut pc: RTCPeerConnection, socket: UdpSocket, ssrc: u32, sender_id: RTCRtpSenderId, audio_tx: Sender<Vec<u8>>, audio_rx: Receiver<Vec<u8>>) {
    let mut buf = [0u8; 2000];
    let local_addr = socket.local_addr().unwrap();

    let mut track_to_receiver = HashMap::new();

    let mut sequence_number = 0;
    let mut timestamp = 0;

    loop {
        while let Ok(payload) = audio_rx.try_recv() {
            let packet = rtc::rtp::Packet {
                payload: Bytes::from(payload),
                header: rtc::rtp::Header {
                    version: 2,
                    payload_type: 111,
                    sequence_number,
                    timestamp,
                    ssrc,
                    ..Default::default()
                }
            };

            pc.rtp_sender(sender_id)
                .unwrap()
                .write_rtp(Instant::now(), packet)
                .unwrap();

            sequence_number += 1;
            timestamp += BUFFER_SIZE as u32;
        }

        while let Some(msg) = pc.poll_write() {
            socket.send_to(&msg.message, msg.transport.peer_addr).unwrap();
        }

        while let Some(event) = pc.poll_event() {
            match event {
                RTCPeerConnectionEvent::OnIceConnectionStateChangeEvent(state) => {
                    debug!("ICE Connection State: {state}");
                    if state == RTCIceConnectionState::Failed {
                        break;
                    }
                }
                RTCPeerConnectionEvent::OnConnectionStateChangeEvent(state) => {
                    debug!("Connection State: {state}");
                    if state == RTCPeerConnectionState::Failed {
                        return;
                    }
                }
                RTCPeerConnectionEvent::OnDataChannel(dc_event) => {
                    debug!("Data channel event: {:?}", dc_event);
                }
                RTCPeerConnectionEvent::OnTrack(track_event) => {
                    match track_event {
                        RTCTrackEvent::OnOpen(init) => {
                            debug!("Track opened: track_id={}, receiver_id={:?}",
                                init.track_id, init.receiver_id);
                            track_to_receiver.insert(init.track_id.clone(), init.receiver_id);
                        }
                        RTCTrackEvent::OnClose(track_id) => {
                            debug!("Track closed: {track_id}");
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        while let Some(TaggedRTCMessage { message, .. }) = pc.poll_read() {
            match message {
                RTCMessage::RtpPacket(track_id, rtp_packet) => {
                    debug!("Received RTP packet on track {track_id}");
                    // Process RTP packet

                    // TODO: Ficgure out how to check track
                    audio_tx.send(rtp_packet.payload.to_vec()).unwrap();
                }
                RTCMessage::RtcpPacket(receiver_id, _rtcp_packets) => {
                    debug!("Received RTCP packets on receiver {:?}", receiver_id);
                    // Process RTCP packets
                }
                RTCMessage::DataChannelMessage(channel_id, message) => {
                    debug!("Received data channel message on channel {:?}, {}", channel_id, String::from_utf8_lossy(&message.data));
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

            let (mut pc, ssrc, sender_id) = create_pc();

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

            let (rtc_tx, audio_rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let (audio_tx, rtc_rx) = std::sync::mpsc::channel::<Vec<u8>>();

            let (input_stream, output_stream) = audio_setup(audio_tx, audio_rx);

            rtc_event_loop(pc, socket, ssrc, sender_id, rtc_tx, rtc_rx);
        },
        common::Packet::HelloReceiver => {
            info!("I am a receiver");

            let (mut pc, ssrc, sender_id) = create_pc();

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

            let (rtc_tx, audio_rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let (audio_tx, rtc_rx) = std::sync::mpsc::channel::<Vec<u8>>();

            let (input_stream, output_stream) = audio_setup(audio_tx, audio_rx);

            rtc_event_loop(pc, socket, ssrc, sender_id, rtc_tx, rtc_rx);
        },
        _ => (),
    }
}