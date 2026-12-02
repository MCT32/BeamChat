use std::{net::{Shutdown, TcpListener}, sync::mpsc, thread};

use env_logger::Env;
use log::{debug, info};

use crate::common::{Packet, SignallingConnection};

mod common;

fn main() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();

    let listener = TcpListener::bind("0.0.0.0:6666").unwrap();
    info!("Listening on {}", listener.local_addr().unwrap());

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

        let Packet::Candidates(candidates) = receiver_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Candidates(candidates));

        let Packet::Candidates(candidates) = connection.recv() else {panic!()};
        debug!("Relaying candidate from receiver: {candidates:?}");
        receiver_tx.send(Packet::Candidates(candidates)).unwrap();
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

        let Packet::Candidates(candidates) = connection.recv() else {panic!()};
        debug!("Relaying candidate from sender: {candidates:?}");
        sender_tx.send(Packet::Candidates(candidates)).unwrap();

        let Packet::Candidates(candidates) = sender_rx.recv().unwrap() else {panic!()};
        connection.send(Packet::Candidates(candidates));
    });

    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            stream.shutdown(Shutdown::Both).unwrap();
        }
    }
}