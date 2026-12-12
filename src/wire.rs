// Control frames use the project schemas. Replication keeps raft-rs's native protobuf.
use prost::Message as Codec;
use protobuf::Message as Native;
use raft::eraftpb::{Message, MessageType::*};
include!(concat!(env!("OUT_DIR"), "/edge.rs"));
use voter::Event::*;

pub fn encode(m: &Message) -> (u8, Vec<u8>) {
    let kind = m.get_msg_type();
    let event = match kind {
        MsgHeartbeat => {
            return (
                4,
                Leader {
                    node_id: m.from,
                    term: m.term,
                    to: m.to,
                    commit: m.commit,
                    heartbeat_context: m.context.to_vec(),
                }
                .encode_to_vec(),
            );
        }
        MsgHeartbeatResponse => HeartbeatAck(self::HeartbeatAck {
            context: m.context.to_vec(),
            commit: m.commit,
        }),
        MsgRequestVote | MsgRequestPreVote => RequestVote(VoteRequest {
            last_index: m.index,
            last_term: m.log_term,
            pre_vote: kind == MsgRequestPreVote,
            context: m.context.to_vec(),
            commit: m.commit,
            commit_term: m.commit_term,
        }),
        MsgRequestVoteResponse | MsgRequestPreVoteResponse => VoteResponse(self::VoteResponse {
            rejected: m.reject,
            pre_vote: kind == MsgRequestPreVoteResponse,
            commit: m.commit,
            commit_term: m.commit_term,
        }),
        _ => return (0, m.write_to_bytes().unwrap()),
    };
    (
        3,
        Voter {
            node_id: m.from,
            term: m.term,
            to: m.to,
            event: Some(event),
        }
        .encode_to_vec(),
    )
}

pub fn decode(frame: &[u8]) -> Option<Message> {
    let (&tag, data) = frame.split_first()?;
    let mut m = Message::default();
    match tag {
        0 => return Message::parse_from_bytes(data).ok(),
        4 => {
            let h = Leader::decode(data).ok()?;
            m.set_msg_type(MsgHeartbeat);
            m.from = h.node_id;
            m.to = h.to;
            m.term = h.term;
            m.commit = h.commit;
            m.context = h.heartbeat_context.into();
        }
        3 => {
            let v = Voter::decode(data).ok()?;
            m.from = v.node_id;
            m.to = v.to;
            m.term = v.term;
            match v.event? {
                RequestVote(q) => {
                    m.set_msg_type(if q.pre_vote {
                        MsgRequestPreVote
                    } else {
                        MsgRequestVote
                    });
                    m.index = q.last_index;
                    m.log_term = q.last_term;
                    m.context = q.context.into();
                    m.commit = q.commit;
                    m.commit_term = q.commit_term;
                }
                VoteResponse(r) => {
                    m.set_msg_type(if r.pre_vote {
                        MsgRequestPreVoteResponse
                    } else {
                        MsgRequestVoteResponse
                    });
                    m.reject = r.rejected;
                    m.commit = r.commit;
                    m.commit_term = r.commit_term;
                }
                HeartbeatAck(a) => {
                    m.set_msg_type(MsgHeartbeatResponse);
                    m.context = a.context.into();
                    m.commit = a.commit;
                }
            }
        }
        _ => return None,
    }
    Some(m)
}

#[test]
fn control_frame_roundtrip() {
    for kind in [
        MsgHeartbeat,
        MsgHeartbeatResponse,
        MsgRequestVote,
        MsgRequestPreVote,
        MsgRequestVoteResponse,
        MsgRequestPreVoteResponse,
    ] {
        let mut m = Message::default();
        m.set_msg_type(kind);
        m.from = 1;
        m.to = 2;
        m.term = 7;
        m.commit = 3;
        match kind {
            MsgRequestVote | MsgRequestPreVote => {
                m.index = 6;
                m.log_term = 5;
                m.commit_term = 2;
            }
            MsgRequestVoteResponse | MsgRequestPreVoteResponse => {
                m.reject = true;
                m.commit_term = 2;
            }
            _ => m.context = vec![9].into(),
        }
        let (tag, data) = encode(&m);
        assert_ne!(tag, 0);
        assert_eq!(decode(&[vec![tag], data].concat()), Some(m));
    }
}
