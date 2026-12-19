use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

pub fn paint_wave_mark(painter: &egui::Painter, rect: Rect, color: Color32) {
    let cx = rect.left();
    let w = rect.width();
    let cy = rect.center().y;
    let h = rect.height();
    let bars = [0.30_f32, 0.62, 1.0, 0.56, 0.28];
    let step = w / bars.len() as f32;
    let stroke = Stroke::new((step * 0.42).max(1.8), color);
    for (i, amp) in bars.iter().enumerate() {
        let x = cx + step * (i as f32 + 0.5);
        let half = (h * 0.44 * amp).max(1.5);
        painter.line_segment([Pos2::new(x, cy - half), Pos2::new(x, cy + half)], stroke);
    }
}

pub fn paint_play(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    let pts = vec![
        Pos2::new(c.x - r * 0.55, c.y - r),
        Pos2::new(c.x + r * 0.95, c.y),
        Pos2::new(c.x - r * 0.55, c.y + r),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn paint_pause(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let h = rect.height() * 0.44;
    let w = rect.width() * 0.14;
    let gap = rect.width() * 0.13;
    let left = Rect::from_center_size(Pos2::new(c.x - gap - w * 0.5, c.y), Vec2::new(w, h));
    let right = Rect::from_center_size(Pos2::new(c.x + gap + w * 0.5, c.y), Vec2::new(w, h));
    painter.rect_filled(left, 1.0, color);
    painter.rect_filled(right, 1.0, color);
}

pub fn paint_clock(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let r = rect.width().min(rect.height()) * 0.38;
    let c = rect.center();
    painter.circle_stroke(c, r, stroke);
    painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.55)], stroke);
    painter.line_segment([c, Pos2::new(c.x + r * 0.45, c.y + r * 0.2)], stroke);
}

pub fn paint_file(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let p = rect.shrink(rect.width() * 0.18);
    let fold = p.width() * 0.32;
    let pts = vec![
        p.left_top(),
        Pos2::new(p.right() - fold, p.top()),
        Pos2::new(p.right(), p.top() + fold),
        p.right_bottom(),
        p.left_bottom(),
        p.left_top(),
    ];
    painter.add(egui::Shape::line(pts, stroke));
    painter.line_segment(
        [
            Pos2::new(p.right() - fold, p.top()),
            Pos2::new(p.right() - fold, p.top() + fold),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(p.right() - fold, p.top() + fold),
            Pos2::new(p.right(), p.top() + fold),
        ],
        stroke,
    );
}

pub fn paint_key(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let head = Pos2::new(rect.left() + rect.width() * 0.33, rect.center().y);
    let r = rect.height() * 0.22;
    painter.circle_stroke(head, r, stroke);
    let start = Pos2::new(head.x + r, head.y);
    let end = Pos2::new(rect.right() - rect.width() * 0.16, head.y);
    painter.line_segment([start, end], stroke);
    painter.line_segment([end, Pos2::new(end.x, end.y + r * 0.85)], stroke);
    let mid = Pos2::new(end.x - rect.width() * 0.14, end.y);
    painter.line_segment([mid, Pos2::new(mid.x, mid.y + r * 0.6)], stroke);
}

pub fn paint_list(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let l = rect.left() + rect.width() * 0.18;
    let r = rect.right() - rect.width() * 0.18;
    for frac in [0.28_f32, 0.50, 0.72] {
        let y = rect.top() + rect.height() * frac;
        painter.line_segment([Pos2::new(l, y), Pos2::new(r, y)], stroke);
    }
}

pub fn paint_refresh(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    let steps = 16;
    let start = -0.3_f32;
    let sweep = std::f32::consts::TAU * 0.78;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = start + sweep * (i as f32 / steps as f32);
            Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    painter.add(egui::Shape::line(pts, stroke));
    let tip = Pos2::new(c.x + start.cos() * r, c.y + start.sin() * r);
    painter.line_segment([tip, Pos2::new(tip.x - r * 0.45, tip.y - r * 0.05)], stroke);
    painter.line_segment([tip, Pos2::new(tip.x - r * 0.08, tip.y - r * 0.48)], stroke);
}

pub fn icon_button(
    ui: &mut egui::Ui,
    size: Vec2,
    tooltip: &str,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(0xEF, 0xEC, 0xE5)
    } else {
        Color32::from_rgb(0xFD, 0xFC, 0xFA)
    };
    let border = if resp.hovered() {
        Color32::from_rgb(0xCF, 0xC9, 0xBC)
    } else {
        Color32::from_rgb(0xE1, 0xDD, 0xD3)
    };
    let fg = if resp.hovered() {
        Color32::from_rgb(0x1F, 0x1E, 0x1B)
    } else {
        Color32::from_rgb(0x6E, 0x69, 0x5F)
    };
    ui.painter().rect(
        rect,
        6.0,
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    paint(ui.painter(), rect.shrink(4.0), fg);
    resp.on_hover_text(tooltip)
}

pub fn topbar_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    accent_dot: Option<Color32>,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let font_id = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, Color32::from_rgb(0x3D, 0x3A, 0x34));
    let dot_w = if accent_dot.is_some() { 11.0 } else { 0.0 };
    let total_w = 10.0 + 16.0 + 6.0 + dot_w + galley.size().x + 11.0;
    let height = 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, height), egui::Sense::click());
    let bg = if resp.hovered() {
        Color32::from_rgb(0xEF, 0xEC, 0xE5)
    } else {
        Color32::from_rgb(0xFD, 0xFC, 0xFA)
    };
    let border = if resp.hovered() {
        Color32::from_rgb(0xCF, 0xC9, 0xBC)
    } else {
        Color32::from_rgb(0xE1, 0xDD, 0xD3)
    };
    let ink = Color32::from_rgb(0x1F, 0x1E, 0x1B);
    let muted = Color32::from_rgb(0x6E, 0x69, 0x5F);
    ui.painter().rect(
        rect,
        6.0,
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Vec2::splat(16.0),
    );
    paint(ui.painter(), icon_rect, if resp.hovered() { ink } else { muted });
    let mut text_x = rect.left() + 32.0;
    if let Some(dc) = accent_dot {
        ui.painter()
            .circle_filled(Pos2::new(text_x + 3.0, rect.center().y), 3.0, dc);
        text_x += dot_w;
    }
    let text_pos = Pos2::new(text_x, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, ink);
    resp
}
