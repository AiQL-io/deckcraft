//! Others in a live session ([`deckcraft_engine::live`]): their selections and pointers on the
//! slide being shown, and the local pointer handed to the hooks. Nothing without live hooks.

use super::{Point, Pos2, SlideApp, Stroke, Ui, Xf, pos2};
use deckcraft_engine::Target;

/// Tell the hooks where the pointer is, and draw the others on this slide.
pub(super) fn peers(app: &mut SlideApp, ui: &Ui, painter: &egui::Painter, xf: Xf) {
    if !app.session.has_live_hooks() {
        return;
    }
    let Some(st) = app.session.active() else { return };
    let slide = (st.selection.target == Target::Slides).then(|| st.current_slide().map(|s| s.id)).flatten();
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| painter.clip_rect().contains(*p));
    let at = hover.map(|p| xf.to_slide(p)).map(|p| (p.x, p.y));
    app.session.live_pointer(slide, at);
    let Some(st) = app.session.active() else { return };
    for peer in app.session.live_peers() {
        if peer.slide.is_none() || peer.slide != slide {
            continue;
        }
        let [r, g, b] = peer.color;
        let color = egui::Color32::from_rgb(r, g, b);
        let stroke = Stroke::new(2.0, color);
        for id in peer.shapes.iter().chain(peer.editing.iter()) {
            let Some(sh) = st.shape(*id) else { continue };
            let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
            let a = x.affine();
            let c = [Point::new(0.0, 0.0), Point::new(x.w, 0.0), Point::new(x.w, x.h), Point::new(0.0, x.h)].map(|q| xf.to_screen(a * q));
            for i in 0..4 {
                painter.line_segment([c[i], c[(i + 1) % 4]], stroke);
            }
            label(painter, c[0] - egui::vec2(0.0, 2.0), &peer.name, color, egui::Align2::LEFT_BOTTOM);
        }
        if let Some((x, y)) = peer.pointer {
            let p = xf.to_screen(Point::new(x, y));
            let arrow: Vec<Pos2> = [(0.0, 0.0), (0.0, 16.0), (4.5, 12.0), (11.0, 11.0)].iter().map(|(dx, dy)| pos2(p.x + dx, p.y + dy)).collect();
            painter.add(egui::Shape::convex_polygon(arrow, color, Stroke::new(1.0, egui::Color32::WHITE)));
            label(painter, p + egui::vec2(12.0, 14.0), &peer.name, color, egui::Align2::LEFT_TOP);
        }
    }
}

fn label(painter: &egui::Painter, at: Pos2, text: &str, color: egui::Color32, align: egui::Align2) {
    let font = egui::FontId::proportional(11.0);
    let galley = painter.layout_no_wrap(text.to_string(), font, egui::Color32::WHITE);
    let rect = align.anchor_size(at, galley.size()).expand2(egui::vec2(4.0, 1.0));
    painter.rect_filled(rect, egui::CornerRadius::same(3), color);
    painter.galley(rect.min + egui::vec2(4.0, 1.0), galley, egui::Color32::WHITE);
}
