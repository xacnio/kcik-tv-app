//! The other side of the browser extension's interop test (extension/chrome/tests/interop.test.js):
//! reads a request (JSON) from the file named first, writes the answer (JSON) to the second.

use kciktv_messenger::nostr::prelude::*;
use kciktv_messenger::proto;
use serde_json::{Value, json};

/// The recipient: `to` (a device key), with `kem` (its ML-KEM key, base64) when given.
fn to(req: &Value) -> proto::To {
    proto::To { pk: PublicKey::from_hex(req["to"].as_str().unwrap()).unwrap(), kem: req["kem"].as_str().map(String::from) }
}

/// This device's ML-KEM keys: `kem_seed` (hex), when given.
fn kems(req: &Value) -> Vec<proto::KemSecret> {
    req["kem_seed"].as_str().map(|s| vec![proto::KemSecret { seed: s.into(), created: 1 }]).unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let req: Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let s = |k: &str| req[k].as_str().unwrap().to_string();
    let pk = |k: &str| PublicKey::from_hex(&s(k)).unwrap();
    let keys = |k: &str| Keys::parse(&s(k)).unwrap();
    let out = match s("op").as_str() {
        "open" => {
            let wrap = Event::from_json(req["wrap"].to_string()).unwrap();
            let m = proto::open_message(&keys("sk"), &kems(&req), &wrap).unwrap();
            json!({ "id": m.id, "text": m.text, "from": m.sender_identity.to_hex(), "device": m.sender_device.to_hex(), "to": m.to.to_hex(), "reply_to": m.reply_to })
        }
        "seal" => {
            let o = proto::seal_message(&keys("sk"), &pk("me"), &pk("peer"), &s("text"), None, &[to(&req)]).unwrap();
            json!({ "id": o.id, "wrap": serde_json::from_str::<Value>(&o.wraps[0].1.as_json()).unwrap() })
        }
        "grant" => {
            let o = proto::parse_link_offer(&s("offer")).unwrap();
            let base = proto::LinkGrant {
                v: 1,
                identity: s("identity"),
                kick_id: 42,
                kick_name: "ali".into(),
                contacts: vec![proto::GrantContact { identity: s("contact"), kick_id: 7, kick_name: "berk".into(), devices: vec![s("contact_device")], verified: true, kick_verified: true }],
                ..Default::default()
            };
            let history = vec![proto::GrantConversation {
                peer: s("contact"),
                messages: vec![proto::GrantMessage { id: "a".repeat(64), mine: true, text: "selam".into(), at: 100, reply_to: None }],
            }];
            let wraps: Vec<Value> = proto::link_grants(&base, history)
                .iter()
                .map(|g| serde_json::from_str(&proto::seal_link_grant(&keys("sk"), &o.device.into(), &o.secret, g).unwrap().as_json()).unwrap())
                .collect();
            json!({ "name": o.name, "wraps": wraps })
        }
        "directory" => {
            let dir = proto::Directory::new(42, "ali", vec![proto::Device { pk: s("device"), name: "phone".into(), added: 1, kem: None }]);
            let ev = proto::directory_event(&keys("sk"), &dir).unwrap();
            serde_json::from_str(&ev.as_json()).unwrap()
        }
        "safety" => json!({ "code": proto::safety_code(&pk("a"), &pk("b")) }),
        "bio" => json!({ "code": proto::bio_code(&pk("identity"), req["kick_id"].as_i64().unwrap()) }),
        "presence_seal" => {
            let c = proto::Control::Presence { online: true, seen: 1_700_000_000, ask: true };
            let w = proto::seal_presence(&keys("sk"), &pk("me"), &pk("peer"), &c, &[to(&req)]).unwrap();
            serde_json::from_str(&w[0].1.as_json()).unwrap()
        }
        "presence_open" => {
            let wrap = Event::from_json(req["wrap"].to_string()).unwrap();
            let (sender, rumor) = proto::unwrap_ephemeral(&keys("sk"), &kems(&req), &wrap).unwrap();
            let c = proto::control_from_rumor(sender, rumor).unwrap();
            json!({ "from": c.sender_identity.to_hex(), "device": c.sender_device.to_hex(), "to": c.to.to_hex(), "control": serde_json::to_value(&c.control).unwrap() })
        }
        "receipt_seal" => {
            let c = proto::Control::Receipt { read: true, ids: vec!["a".repeat(64)] };
            let w = proto::seal_control(&keys("sk"), &pk("me"), &pk("peer"), &c, &[to(&req)]).unwrap();
            serde_json::from_str(&w[0].1.as_json()).unwrap()
        }
        "push_seal" => {
            let c = proto::Control::Push { url: req["url"].as_str().map(String::from) };
            let w = proto::seal_control(&keys("sk"), &pk("me"), &pk("peer"), &c, &[to(&req)]).unwrap();
            serde_json::from_str(&w[0].1.as_json()).unwrap()
        }
        "control_open" => {
            let wrap = Event::from_json(req["wrap"].to_string()).unwrap();
            let (sender, rumor) = proto::unwrap(&keys("sk"), &kems(&req), &wrap).unwrap();
            let c = proto::control_from_rumor(sender, rumor).unwrap();
            json!({ "from": c.sender_identity.to_hex(), "device": c.sender_device.to_hex(), "to": c.to.to_hex(), "control": serde_json::to_value(&c.control).unwrap() })
        }
        "key_open" => json!({ "identity": proto::import_key(&s("text"), &s("password")).unwrap().public_key().to_hex() }),
        "key_seal" => json!({ "text": proto::export_key(&keys("sk"), &s("password")).unwrap() }),
        "parse_directory" => {
            let ev = Event::from_json(req["event"].to_string()).unwrap();
            let p = proto::parse_directory(&ev).unwrap();
            json!({ "identity": p.identity.to_hex(), "kick_id": p.directory.kick_id, "devices": p.directory.devices.iter().map(|d| d.pk.clone()).collect::<Vec<_>>() })
        }
        "kem_public" => json!({ "kem": proto::KemSecret { seed: s("seed"), created: 1 }.public() }),
        other => panic!("unknown op {other}"),
    };
    std::fs::write(&args[2], out.to_string()).unwrap();
}
