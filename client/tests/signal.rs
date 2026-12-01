use std::{net::{Shutdown, TcpListener}, sync::mpsc, thread};

use log::{debug, info};

use crate::common::{Packet, SignallingConnection};

mod common;

#[test]
fn signal() {
    env_logger::builder().is_test(true).init();

    let listener = TcpListener::bind("0.0.0.0:6666").unwrap();

    let (receiver_tx, sender_rx) = mpsc::channel::<Packet>();
    let (sender_tx, receiver_rx) = mpsc::channel::<Packet>();

    let (receiver_stream, _) = listener.accept().unwrap();
    thread::spawn(move || {
        info!("Receiver connected: {:?}", receiver_stream.peer_addr());
        
        let mut connection = SignallingConnection::new(receiver_stream);
        connection.send(Packet::HelloReceiver);

        let Packet::Offer(offer) = receiver_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Offer(offer));

        let Packet::Answer(answer) = connection.recv() else {panic!()};
        debug!("Relaying offer from receiver: {answer}");
        receiver_tx.send(Packet::Answer(answer)).unwrap();

        let Packet::Candidate(candidate) = receiver_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Candidate(candidate));

        let Packet::Candidate(candidate) = connection.recv() else {panic!()};
        debug!("Relaying candidate from receiver: {candidate:?}");
        receiver_tx.send(Packet::Candidate(candidate)).unwrap();
    });

    let (sender_stream, _) = listener.accept().unwrap();
    thread::spawn(move || {
        info!("Sender connected: {:?}", sender_stream.peer_addr());

        let mut connection = SignallingConnection::new(sender_stream);
        connection.send(Packet::HelloSender);

        let Packet::Offer(offer) = connection.recv() else {panic!()};
        debug!("Relaying offer from sender: {offer}");
        sender_tx.send(Packet::Offer(offer)).unwrap();

        let Packet::Answer(answer) = sender_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Answer(answer));

        let Packet::Candidate(candidate) = connection.recv() else {panic!()};
        debug!("Relaying candidate from sender: {candidate:?}");
        sender_tx.send(Packet::Candidate(candidate)).unwrap();

        let Packet::Candidate(candidate) = sender_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Candidate(candidate));
    });

    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            stream.shutdown(Shutdown::Both).unwrap();
        }
    }
}