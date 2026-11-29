use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::Session;
use crate::live::LiveHooks;
use deckcraft_model::Presentation;

#[derive(Default)]
struct Seen {
    commits: Vec<String>,
    undos: usize,
}

struct Probe(Arc<Mutex<Seen>>);

impl LiveHooks for Probe {
    fn committed(&mut self, _s: &mut Session, _uid: u64, before: &Arc<Presentation>, after: &Arc<Presentation>, label: &str) {
        assert!(!Arc::ptr_eq(before, after));
        if let Ok(mut s) = self.0.lock() {
            s.commits.push(label.to_string());
        }
    }
    fn history(&mut self, _s: &mut Session, _redo: bool) -> Option<crate::Result<Value>> {
        if let Ok(mut s) = self.0.lock() {
            s.undos += 1;
        }
        Some(Ok(json!({"live": true})))
    }
    fn can_history(&self, _redo: bool) -> Option<bool> {
        Some(true)
    }
    fn command(&mut self, _s: &mut Session, id: &str, _p: &Value) -> Option<crate::Result<Value>> {
        (id == "collab.peers").then(|| Ok(json!({"status": "live"})))
    }
}

fn probed() -> (Session, Arc<Mutex<Seen>>) {
    let mut s = Session::with_new();
    let seen = Arc::new(Mutex::new(Seen::default()));
    s.set_live_hooks(Some(Box::new(Probe(seen.clone()))));
    (s, seen)
}

#[test]
fn each_committed_edit_is_reported_once() {
    let (mut s, seen) = probed();
    s.execute("shape.insert", &json!({"preset": "rect", "x": 10, "y": 10, "w": 50, "h": 40})).unwrap();
    s.execute("edit.selectAll", &json!({})).unwrap();
    let commits = seen.lock().unwrap().commits.clone();
    assert_eq!(commits.len(), 1, "{commits:?}");
}

#[test]
fn external_documents_make_no_undo_step_and_no_report() {
    let (mut s, seen) = probed();
    let uid = s.active().unwrap().uid;
    let undo_before = s.active().unwrap().history.undo.len();
    let mut other = (*s.active().unwrap().doc).clone();
    other.slides.clear();
    assert!(s.apply_external(uid, Arc::new(other)));
    s.live_tick();
    assert!(s.active().unwrap().doc.slides.is_empty());
    assert_eq!(s.active().unwrap().history.undo.len(), undo_before);
    assert!(seen.lock().unwrap().commits.is_empty());
}

#[test]
fn undo_and_unknown_commands_go_to_the_hooks() {
    let (mut s, seen) = probed();
    s.execute("shape.insert", &json!({"preset": "rect", "x": 10, "y": 10, "w": 50, "h": 40})).unwrap();
    let r = s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(r["live"], true);
    assert_eq!(seen.lock().unwrap().undos, 1);
    // DeckCraft's own undo didn't run: the shape is still there.
    assert!(!s.active().unwrap().shapes().is_empty());
    assert_eq!(s.execute("collab.peers", &json!({})).unwrap()["status"], "live");
    assert!(s.execute("collab.nothing", &json!({})).is_err());
}
