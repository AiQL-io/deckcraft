//! Extension points for live co-editing done outside DeckCraft.
//!
//! DeckCraft has no collaboration of its own. A sync layer (a separate crate) can install
//! [`LiveHooks`] on a [`Session`] and be told about every committed edit, bring other people's
//! edits in without making undo steps, take over undo and redo while a session is live, answer
//! commands DeckCraft doesn't have (`collab.join`…), and give the canvas others' cursors and
//! selections to draw. Without hooks nothing here runs and DeckCraft behaves as before.
//!
//! A committed edit is the end of an outermost command, of a pointer gesture or of an input
//! method's composition: drags and compositions in progress are never reported, and their end
//! is one edit.

use std::sync::{Arc, OnceLock};

use deckcraft_model::{Presentation, ShapeId, SlideId};
use serde_json::Value;

use crate::{Result, Session};

/// Someone else in a live session, as the canvas draws them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeerMark {
    pub name: String,
    /// sRGB.
    pub color: [u8; 3],
    /// The slide they are on.
    pub slide: Option<SlideId>,
    /// Their pointer, in slide points.
    pub pointer: Option<(f64, f64)>,
    /// What they have selected on that slide.
    pub shapes: Vec<ShapeId>,
    /// The shape whose text they are editing.
    pub editing: Option<ShapeId>,
}

/// What a sync layer plugs into a session. Every method has a default that does nothing.
pub trait LiveHooks: Send {
    /// Document `uid` was edited and the edit is committed: `before` is the document as of the
    /// previous call (or as installed), `after` the document now. `label` names the edit.
    fn committed(&mut self, _s: &mut Session, _uid: u64, _before: &Arc<Presentation>, _after: &Arc<Presentation>, _label: &str) {}

    /// Undo (or redo) asked for. `Some`: the hook handled it (and brought the document with
    /// [`Session::apply_external`]); `None`: DeckCraft's own history does it.
    fn history(&mut self, _s: &mut Session, _redo: bool) -> Option<Result<Value>> {
        None
    }

    /// Whether undo (or redo) can do something now; `None`: as DeckCraft's own history says.
    fn can_history(&self, _redo: bool) -> Option<bool> {
        None
    }

    /// A command DeckCraft doesn't have. `None`: not the hook's either.
    fn command(&mut self, _s: &mut Session, _id: &str, _params: &Value) -> Option<Result<Value>> {
        None
    }

    /// Time passes: the UI calls this once a frame, and every outermost command calls it first.
    fn tick(&mut self, _s: &mut Session) {}

    /// The local pointer over the canvas (`None`: off it), in slide points.
    fn pointer(&mut self, _slide: Option<SlideId>, _at: Option<(f64, f64)>) {}

    /// Others to draw on the canvas.
    fn peers(&self) -> Vec<PeerMark> {
        Vec::new()
    }

    /// Whether the UI should keep drawing frames (a session is live and messages may arrive).
    fn wants_frames(&self) -> bool {
        false
    }
}

/// Makes the hooks for each new [`Session`] (a host that can't reach the session it runs).
pub type Factory = fn() -> Option<Box<dyn LiveHooks>>;

static FACTORY: OnceLock<Factory> = OnceLock::new();

/// Every [`Session::new`] from now on gets hooks from `f`. Only the first call counts.
pub fn set_factory(f: Factory) {
    let _ = FACTORY.set(f);
}

pub(crate) fn from_factory() -> Option<Box<dyn LiveHooks>> {
    FACTORY.get().and_then(|f| f())
}

/// The hooks' state in a session.
#[derive(Default)]
pub(crate) struct Live {
    pub hooks: Option<Box<dyn LiveHooks>>,
    /// The document each was last reported as, by document uid.
    pub base: Vec<(u64, Arc<Presentation>)>,
}

impl Session {
    /// Install (or with `None` remove) the live hooks. Removing them forgets DeckCraft's own undo
    /// steps from the live session, which held other people's work.
    pub fn set_live_hooks(&mut self, hooks: Option<Box<dyn LiveHooks>>) {
        if hooks.is_none() && self.live.hooks.is_some() {
            for d in &mut self.docs {
                d.history.undo.clear();
                d.history.redo.clear();
            }
        }
        self.live.hooks = hooks;
        self.live.base = self.documents().iter().map(|d| (d.uid, d.doc.clone())).collect();
    }

    pub fn has_live_hooks(&self) -> bool {
        self.live.hooks.is_some()
    }

    /// Run `f` with the hooks taken out of the session (so they can use it).
    fn with_hooks<T>(&mut self, f: impl FnOnce(&mut dyn LiveHooks, &mut Session) -> T) -> Option<T> {
        let mut h = self.live.hooks.take()?;
        let r = f(h.as_mut(), self);
        if self.live.hooks.is_none() {
            self.live.hooks = Some(h);
        }
        Some(r)
    }

    /// Put `doc` in place of document `uid` as it is (others' edits, a live undo): no undo step,
    /// and no [`LiveHooks::committed`] for it. Refused (false) while a pointer gesture or a
    /// composition is open there; try again once it ended.
    pub fn apply_external(&mut self, uid: u64, doc: Arc<Presentation>) -> bool {
        let Some(st) = self.docs.iter_mut().find(|d| d.uid == uid) else { return false };
        if st.interaction.is_some() || st.composition.is_some() {
            return false;
        }
        if !Arc::ptr_eq(&st.doc, &doc) {
            st.doc = doc.clone();
            st.revision += 1;
            // A shape a duplicate was made from may be gone.
            st.last_duplicate = None;
            crate::clamp_selection(st);
        }
        match self.live.base.iter_mut().find(|(u, _)| *u == uid) {
            Some(b) => b.1 = doc,
            None => self.live.base.push((uid, doc)),
        }
        true
    }

    /// Report a committed edit of the active document, if there is one to report.
    pub(crate) fn live_settle(&mut self, label: &str) {
        if self.live.hooks.is_none() {
            return;
        }
        let Some(st) = self.active() else { return };
        if st.interaction.is_some() || st.composition.is_some() {
            return;
        }
        let (uid, after) = (st.uid, st.doc.clone());
        let before = match self.live.base.iter_mut().find(|(u, _)| *u == uid) {
            Some(b) if Arc::ptr_eq(&b.1, &after) => return,
            Some(b) => std::mem::replace(&mut b.1, after.clone()),
            None => {
                // First seen: the hooks learn of it as is.
                self.live.base.push((uid, after.clone()));
                after.clone()
            }
        };
        self.with_hooks(|h, s| h.committed(s, uid, &before, &after, label));
    }

    pub(crate) fn live_history(&mut self, redo: bool) -> Option<Result<Value>> {
        self.with_hooks(|h, s| h.history(s, redo)).flatten()
    }

    pub(crate) fn live_can_history(&self, redo: bool) -> Option<bool> {
        self.live.hooks.as_ref().and_then(|h| h.can_history(redo))
    }

    pub(crate) fn live_command(&mut self, id: &str, params: &Value) -> Option<Result<Value>> {
        self.with_hooks(|h, s| h.command(s, id, params)).flatten()
    }

    /// Let the hooks catch up (network, others' edits). The UI calls it once a frame.
    pub fn live_tick(&mut self) {
        if self.live.hooks.is_none() {
            return;
        }
        // An edit made outside a command (a panel's direct edit) is reported here.
        self.live_settle("Edit");
        self.with_hooks(|h, s| h.tick(s));
    }

    /// Where the local pointer is over the canvas.
    pub fn live_pointer(&mut self, slide: Option<SlideId>, at: Option<(f64, f64)>) {
        if let Some(h) = self.live.hooks.as_mut() {
            h.pointer(slide, at);
        }
    }

    /// Others to draw on the canvas (empty without hooks).
    pub fn live_peers(&self) -> Vec<PeerMark> {
        self.live.hooks.as_ref().map(|h| h.peers()).unwrap_or_default()
    }

    /// Whether the UI should keep drawing frames for the hooks.
    pub fn live_wants_frames(&self) -> bool {
        self.live.hooks.as_ref().is_some_and(|h| h.wants_frames())
    }
}
