use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::helpers::FileKind;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub danger_soft: Color32,
    pub folder: Color32,
    pub image: Color32,
    pub pdf: Color32,
    pub text_file: Color32,
    pub code: Color32,
    pub audio: Color32,
    pub video: Color32,
    pub archive: Color32,
    pub binary: Color32,
    pub backdrop: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg: Color32::from_rgb(17, 20, 27),
            panel: Color32::from_rgb(22, 26, 35),
            surface: Color32::from_rgb(28, 33, 45),
            surface_hover: Color32::from_rgb(38, 45, 61),
            border: Color32::from_rgb(44, 52, 70),
            border_strong: Color32::from_rgb(63, 74, 98),
            accent: Color32::from_rgb(91, 141, 239),
            accent_hover: Color32::from_rgb(114, 160, 255),
            accent_soft: Color32::from_rgba_unmultiplied(91, 141, 239, 40),
            on_accent: Color32::WHITE,
            text: Color32::from_rgb(232, 236, 244),
            text_secondary: Color32::from_rgb(156, 166, 188),
            text_muted: Color32::from_rgb(108, 119, 143),
            success: Color32::from_rgb(52, 199, 123),
            success_soft: Color32::from_rgba_unmultiplied(52, 199, 123, 32),
            warning: Color32::from_rgb(245, 166, 35),
            danger: Color32::from_rgb(235, 87, 99),
            danger_hover: Color32::from_rgb(245, 108, 119),
            danger_soft: Color32::from_rgba_unmultiplied(235, 87, 99, 36),
            folder: Color32::from_rgb(244, 184, 68),
            image: Color32::from_rgb(78, 205, 196),
            pdf: Color32::from_rgb(239, 108, 108),
            text_file: Color32::from_rgb(130, 177, 255),
            code: Color32::from_rgb(125, 211, 160),
            audio: Color32::from_rgb(192, 132, 252),
            video: Color32::from_rgb(251, 146, 60),
            archive: Color32::from_rgb(163, 177, 198),
            binary: Color32::from_rgb(126, 138, 163),
            backdrop: Color32::from_rgba_unmultiplied(8, 10, 14, 165),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg: Color32::from_rgb(243, 245, 249),
            panel: Color32::from_rgb(249, 250, 252),
            surface: Color32::WHITE,
            surface_hover: Color32::from_rgb(235, 239, 247),
            border: Color32::from_rgb(220, 226, 236),
            border_strong: Color32::from_rgb(191, 200, 214),
            accent: Color32::from_rgb(47, 111, 237),
            accent_hover: Color32::from_rgb(33, 93, 214),
            accent_soft: Color32::from_rgba_unmultiplied(47, 111, 237, 26),
            on_accent: Color32::WHITE,
            text: Color32::from_rgb(25, 34, 49),
            text_secondary: Color32::from_rgb(82, 96, 118),
            text_muted: Color32::from_rgb(131, 144, 164),
            success: Color32::from_rgb(22, 163, 74),
            success_soft: Color32::from_rgba_unmultiplied(22, 163, 74, 24),
            warning: Color32::from_rgb(217, 119, 6),
            danger: Color32::from_rgb(220, 38, 38),
            danger_hover: Color32::from_rgb(185, 28, 28),
            danger_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 22),
            folder: Color32::from_rgb(224, 159, 32),
            image: Color32::from_rgb(13, 148, 136),
            pdf: Color32::from_rgb(220, 68, 68),
            text_file: Color32::from_rgb(47, 111, 237),
            code: Color32::from_rgb(22, 163, 74),
            audio: Color32::from_rgb(147, 51, 234),
            video: Color32::from_rgb(234, 88, 12),
            archive: Color32::from_rgb(100, 116, 139),
            binary: Color32::from_rgb(120, 132, 150),
            backdrop: Color32::from_rgba_unmultiplied(15, 23, 42, 100),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    pub fn kind_color(self, kind: FileKind) -> Color32 {
        match kind {
            FileKind::Folder => self.folder,
            FileKind::Image => self.image,
            FileKind::Pdf => self.pdf,
            FileKind::Text => self.text_file,
            FileKind::Code => self.code,
            FileKind::Audio => self.audio,
            FileKind::Video => self.video,
            FileKind::Archive => self.archive,
            FileKind::Binary => self.binary,
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, p: Palette) {
    let mut visuals = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.faint_bg_color = p.panel;
    visuals.extreme_bg_color = if p.is_dark {
        Color32::from_rgb(14, 17, 23)
    } else {
        Color32::from_rgb(246, 248, 252)
    };
    visuals.code_bg_color = visuals.extreme_bg_color;
    visuals.override_text_color = None;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 110 } else { 35 }),
    };
    visuals.window_shadow = visuals.popup_shadow;

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.surface;
    visuals.widgets.inactive.weak_bg_fill = p.surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = p.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.surface_hover;
    visuals.widgets.open.weak_bg_fill = p.surface_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals.striped = false;
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(11.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.indent = 18.0;
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.spacing.interact_size = Vec2::new(32.0, 28.0);

    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(19.0, FontFamily::Proportional)),
    ]
    .into();

    ctx.set_style(style);
}

pub fn primary_button(text: impl Into<String>, p: Palette) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.into())
            .color(p.on_accent)
            .strong()
            .size(13.0),
    )
    .fill(p.accent)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 30.0))
}

pub fn danger_button(text: impl Into<String>, p: Palette) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.into())
            .color(Color32::WHITE)
            .strong()
            .size(13.0),
    )
    .fill(p.danger)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(0.0, 30.0))
}

pub fn secondary_button(text: impl Into<String>, p: Palette) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.into()).color(p.text).size(13.0))
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0))
}

pub fn subtle_button(text: impl Into<String>, p: Palette) -> egui::Button<'static> {
    egui::Button::new(
        egui::RichText::new(text.into())
            .color(p.text_secondary)
            .size(12.5),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(7))
    .min_size(Vec2::new(0.0, 26.0))
}

/// Paints a crisp rounded brand logo mark representing a networked drive/folder.
pub fn draw_logo_mark(ui: &mut egui::Ui, size: f32, p: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((size * 0.24) as u8), p.accent);

    let s = size;
    let x = rect.left();
    let y = rect.top();
    let white = Color32::WHITE;

    // Stylized folder silhouette
    let body = Rect::from_min_max(
        Pos2::new(x + s * 0.20, y + s * 0.34),
        Pos2::new(x + s * 0.80, y + s * 0.76),
    );
    let tab = Rect::from_min_max(
        Pos2::new(x + s * 0.20, y + s * 0.24),
        Pos2::new(x + s * 0.48, y + s * 0.42),
    );
    painter.rect_filled(tab, CornerRadius::same((s * 0.08) as u8), white);
    painter.rect_filled(body, CornerRadius::same((s * 0.09) as u8), white);

    // Three subtle network/drive indicator dots inside folder
    let dot_y = y + s * 0.56;
    let r = (s * 0.055).max(1.5);
    painter.circle_filled(Pos2::new(x + s * 0.36, dot_y), r, p.accent);
    painter.circle_filled(Pos2::new(x + s * 0.50, dot_y), r, p.accent);
    painter.circle_filled(Pos2::new(x + s * 0.64, dot_y), r, p.accent);
}

/// Paints a crisp vector icon for a file or folder entry.
pub fn paint_entry_icon(painter: &egui::Painter, rect: Rect, kind: FileKind, p: Palette) {
    let color = p.kind_color(kind);
    let s = rect.width().min(rect.height());
    let cx = rect.center().x;
    let cy = rect.center().y;

    if kind == FileKind::Folder {
        let tab = Rect::from_min_max(
            Pos2::new(cx - s * 0.44, cy - s * 0.36),
            Pos2::new(cx - s * 0.05, cy - s * 0.14),
        );
        let body = Rect::from_min_max(
            Pos2::new(cx - s * 0.44, cy - s * 0.22),
            Pos2::new(cx + s * 0.44, cy + s * 0.36),
        );
        let darker = color.gamma_multiply(0.82);
        painter.rect_filled(tab, CornerRadius::same(2), darker);
        painter.rect_filled(body, CornerRadius::same(3), color);
        // subtle highlight strip
        painter.line_segment(
            [
                Pos2::new(body.left() + 3.0, body.top() + 2.0),
                Pos2::new(body.right() - 3.0, body.top() + 2.0),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(55)),
        );
        return;
    }

    // Base document card
    let doc = Rect::from_min_max(
        Pos2::new(cx - s * 0.34, cy - s * 0.42),
        Pos2::new(cx + s * 0.34, cy + s * 0.42),
    );
    let fill = if p.is_dark {
        Color32::from_rgb(36, 42, 56)
    } else {
        Color32::from_rgb(245, 247, 251)
    };
    painter.rect_filled(doc, CornerRadius::same(2), fill);
    painter.rect_stroke(
        doc,
        CornerRadius::same(2),
        Stroke::new(1.2, color),
        StrokeKind::Inside,
    );

    // Top accent corner fold triangle indicator
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(doc.right() - s * 0.18, doc.top()),
            Pos2::new(doc.right(), doc.top() + s * 0.18),
        ),
        CornerRadius::same(1),
        color,
    );

    match kind {
        FileKind::Image => {
            // tiny sun + mountain
            painter.circle_filled(
                Pos2::new(cx - s * 0.12, cy - s * 0.10),
                s * 0.08,
                color,
            );
            let m1 = Pos2::new(cx - s * 0.22, cy + s * 0.24);
            let m2 = Pos2::new(cx - s * 0.02, cy + s * 0.02);
            let m3 = Pos2::new(cx + s * 0.10, cy + s * 0.14);
            let m4 = Pos2::new(cx + s * 0.22, cy + s * 0.04);
            let m5 = Pos2::new(cx + s * 0.24, cy + s * 0.24);
            painter.line_segment([m1, m2], Stroke::new(1.4, color));
            painter.line_segment([m2, m3], Stroke::new(1.4, color));
            painter.line_segment([m3, m4], Stroke::new(1.4, color));
            painter.line_segment([m4, m5], Stroke::new(1.4, color));
        }
        FileKind::Pdf => {
            // Colored band across middle
            let band = Rect::from_min_max(
                Pos2::new(doc.left() + 1.0, cy - s * 0.04),
                Pos2::new(doc.right() - 1.0, cy + s * 0.24),
            );
            painter.rect_filled(band, CornerRadius::same(1), color);
            painter.text(
                band.center(),
                egui::Align2::CENTER_CENTER,
                "PDF",
                egui::FontId::proportional((s * 0.25).max(6.0)),
                Color32::WHITE,
            );
        }
        FileKind::Text => {
            for i in 0..3 {
                let ly = cy - s * 0.06 + (i as f32) * s * 0.16;
                let right = if i == 2 {
                    cx + s * 0.08
                } else {
                    cx + s * 0.20
                };
                painter.line_segment(
                    [Pos2::new(cx - s * 0.20, ly), Pos2::new(right, ly)],
                    Stroke::new(1.3, color),
                );
            }
        }
        FileKind::Code => {
            let stroke = Stroke::new(1.4, color);
            // < >
            painter.line_segment(
                [
                    Pos2::new(cx - s * 0.08, cy - s * 0.08),
                    Pos2::new(cx - s * 0.20, cy + s * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(cx - s * 0.20, cy + s * 0.08),
                    Pos2::new(cx - s * 0.08, cy + s * 0.24),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + s * 0.08, cy - s * 0.08),
                    Pos2::new(cx + s * 0.20, cy + s * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(cx + s * 0.20, cy + s * 0.08),
                    Pos2::new(cx + s * 0.08, cy + s * 0.24),
                ],
                stroke,
            );
        }
        FileKind::Video => {
            let pts = vec![
                Pos2::new(cx - s * 0.11, cy - s * 0.08),
                Pos2::new(cx - s * 0.11, cy + s * 0.24),
                Pos2::new(cx + s * 0.16, cy + s * 0.08),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        FileKind::Audio => {
            painter.circle_filled(Pos2::new(cx - s * 0.06, cy + s * 0.18), s * 0.09, color);
            painter.line_segment(
                [
                    Pos2::new(cx + s * 0.02, cy + s * 0.18),
                    Pos2::new(cx + s * 0.02, cy - s * 0.16),
                ],
                Stroke::new(1.5, color),
            );
            painter.line_segment(
                [
                    Pos2::new(cx + s * 0.02, cy - s * 0.16),
                    Pos2::new(cx + s * 0.18, cy - s * 0.08),
                ],
                Stroke::new(1.8, color),
            );
        }
        FileKind::Archive => {
            for i in 0..3 {
                let ly = cy - s * 0.10 + (i as f32) * s * 0.14;
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(cx, ly), Vec2::new(s * 0.16, s * 0.07)),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        FileKind::Binary | FileKind::Folder => {
            painter.circle_filled(Pos2::new(cx, cy + s * 0.08), s * 0.09, color);
        }
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Back,
    Forward,
    Up,
    Home,
    Refresh,
    Upload,
    Download,
    FolderPlus,
    FilePlus,
    Search,
    Sun,
    Moon,
    Close,
    Trash,
    Edit,
    Check,
    SignOut,
    Settings,
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    p: Palette,
) -> egui::Response {
    let size = Vec2::splat(30.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let bg = if enabled && response.is_pointer_button_down_on() {
            p.accent_soft
        } else if enabled && response.hovered() {
            p.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        let border = if enabled && response.hovered() {
            Stroke::new(1.0, p.border)
        } else {
            Stroke::NONE
        };
        ui.painter().rect(rect, CornerRadius::same(7), bg, border, StrokeKind::Inside);

        let fg = if !enabled {
            p.text_muted.gamma_multiply(0.55)
        } else if response.hovered() {
            p.text
        } else {
            p.text_secondary
        };
        paint_icon(ui.painter(), rect.shrink(7.0), icon, fg);
    }
    response.on_hover_text(tooltip)
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let st = Stroke::new(1.6, color);

    match icon {
        Icon::Back => {
            painter.line_segment([Pos2::new(c.x + r * 0.65, c.y), Pos2::new(c.x - r * 0.55, c.y)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.1, c.y - r * 0.5), Pos2::new(c.x - r * 0.6, c.y)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.1, c.y + r * 0.5), Pos2::new(c.x - r * 0.6, c.y)], st);
        }
        Icon::Forward => {
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y), Pos2::new(c.x + r * 0.55, c.y)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.1, c.y - r * 0.5), Pos2::new(c.x + r * 0.6, c.y)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.1, c.y + r * 0.5), Pos2::new(c.x + r * 0.6, c.y)], st);
        }
        Icon::Up => {
            painter.line_segment([Pos2::new(c.x, c.y + r * 0.65), Pos2::new(c.x, c.y - r * 0.55)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.5, c.y - r * 0.1), Pos2::new(c.x, c.y - r * 0.6)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.5, c.y - r * 0.1), Pos2::new(c.x, c.y - r * 0.6)], st);
        }
        Icon::Home => {
            painter.line_segment([Pos2::new(c.x - r * 0.72, c.y - r * 0.02), Pos2::new(c.x, c.y - r * 0.7)], st);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.7), Pos2::new(c.x + r * 0.72, c.y - r * 0.02)], st);
            let house = Rect::from_min_max(
                Pos2::new(c.x - r * 0.52, c.y - r * 0.12),
                Pos2::new(c.x + r * 0.52, c.y + r * 0.68),
            );
            painter.rect_stroke(house, CornerRadius::same(1), st, StrokeKind::Inside);
        }
        Icon::Refresh => {
            let n = 16;
            let start = 0.4_f32;
            let end = std::f32::consts::TAU - 0.6;
            let mut pts = Vec::with_capacity(n + 1);
            for i in 0..=n {
                let t = start + (end - start) * (i as f32 / n as f32);
                pts.push(Pos2::new(c.x + r * 0.7 * t.cos(), c.y + r * 0.7 * t.sin()));
            }
            painter.add(egui::Shape::line(pts, st));
            let tip = Pos2::new(c.x + r * 0.7 * start.cos(), c.y + r * 0.7 * start.sin());
            painter.line_segment([tip, Pos2::new(tip.x - r * 0.4, tip.y)], st);
            painter.line_segment([tip, Pos2::new(tip.x, tip.y - r * 0.42)], st);
        }
        Icon::Upload => {
            painter.line_segment([Pos2::new(c.x, c.y + r * 0.3), Pos2::new(c.x, c.y - r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.42, c.y - r * 0.2), Pos2::new(c.x, c.y - r * 0.64)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.42, c.y - r * 0.2), Pos2::new(c.x, c.y - r * 0.64)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y + r * 0.62), Pos2::new(c.x + r * 0.65, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y + r * 0.32), Pos2::new(c.x - r * 0.65, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.65, c.y + r * 0.32), Pos2::new(c.x + r * 0.65, c.y + r * 0.62)], st);
        }
        Icon::Download => {
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.64), Pos2::new(c.x, c.y + r * 0.26)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.42, c.y - r * 0.14), Pos2::new(c.x, c.y + r * 0.28)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.42, c.y - r * 0.14), Pos2::new(c.x, c.y + r * 0.28)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y + r * 0.62), Pos2::new(c.x + r * 0.65, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y + r * 0.32), Pos2::new(c.x - r * 0.65, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.65, c.y + r * 0.32), Pos2::new(c.x + r * 0.65, c.y + r * 0.62)], st);
        }
        Icon::FolderPlus => {
            let f = Rect::from_min_max(
                Pos2::new(c.x - r * 0.72, c.y - r * 0.32),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.60),
            );
            painter.rect_stroke(f, CornerRadius::same(2), st, StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - r * 0.72, c.y - r * 0.32), Pos2::new(c.x - r * 0.72, c.y - r * 0.56)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.72, c.y - r * 0.56), Pos2::new(c.x - r * 0.15, c.y - r * 0.56)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.15, c.y - r * 0.56), Pos2::new(c.x + r * 0.05, c.y - r * 0.32)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.25, c.y + r * 0.14), Pos2::new(c.x + r * 0.25, c.y + r * 0.14)], st);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.11), Pos2::new(c.x, c.y + r * 0.39)], st);
        }
        Icon::FilePlus => {
            let f = Rect::from_min_max(
                Pos2::new(c.x - r * 0.54, c.y - r * 0.68),
                Pos2::new(c.x + r * 0.54, c.y + r * 0.68),
            );
            painter.rect_stroke(f, CornerRadius::same(2), st, StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - r * 0.24, c.y + r * 0.06), Pos2::new(c.x + r * 0.24, c.y + r * 0.06)], st);
            painter.line_segment([Pos2::new(c.x, c.y - r * 0.18), Pos2::new(c.x, c.y + r * 0.30)], st);
        }
        Icon::Search => {
            let sc = Pos2::new(c.x - r * 0.12, c.y - r * 0.12);
            painter.circle_stroke(sc, r * 0.48, st);
            painter.line_segment(
                [
                    Pos2::new(sc.x + r * 0.35, sc.y + r * 0.35),
                    Pos2::new(c.x + r * 0.68, c.y + r * 0.68),
                ],
                st,
            );
        }
        Icon::Sun => {
            painter.circle_stroke(c, r * 0.34, st);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::TAU / 8.0;
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.52 * a.cos(), c.y + r * 0.52 * a.sin()),
                        Pos2::new(c.x + r * 0.78 * a.cos(), c.y + r * 0.78 * a.sin()),
                    ],
                    st,
                );
            }
        }
        Icon::Moon => {
            let mut pts = Vec::new();
            for i in 0..=16 {
                let a = 0.65 + (std::f32::consts::TAU - 1.75) * (i as f32 / 16.0);
                pts.push(Pos2::new(c.x + r * 0.62 * a.cos(), c.y + r * 0.62 * a.sin()));
            }
            let first = pts[0];
            let last = pts[pts.len() - 1];
            painter.add(egui::Shape::line(pts, st));
            // Inner curve closing the crescent
            let mut inner = Vec::new();
            for i in 0..=10 {
                let t = i as f32 / 10.0;
                let p1 = first.lerp(last, t);
                let bulge = (t * std::f32::consts::PI).sin() * r * 0.42;
                inner.push(Pos2::new(p1.x - bulge, p1.y + bulge * 0.5));
            }
            painter.add(egui::Shape::line(inner, st));
        }
        Icon::Close => {
            painter.line_segment([Pos2::new(c.x - r * 0.5, c.y - r * 0.5), Pos2::new(c.x + r * 0.5, c.y + r * 0.5)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.5, c.y - r * 0.5), Pos2::new(c.x - r * 0.5, c.y + r * 0.5)], st);
        }
        Icon::Trash => {
            painter.line_segment([Pos2::new(c.x - r * 0.65, c.y - r * 0.36), Pos2::new(c.x + r * 0.65, c.y - r * 0.36)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.26, c.y - r * 0.62), Pos2::new(c.x + r * 0.26, c.y - r * 0.62)], st);
            let bin = Rect::from_min_max(
                Pos2::new(c.x - r * 0.48, c.y - r * 0.36),
                Pos2::new(c.x + r * 0.48, c.y + r * 0.66),
            );
            painter.rect_stroke(bin, CornerRadius::same(1), st, StrokeKind::Inside);
        }
        Icon::Edit => {
            painter.line_segment(
                [Pos2::new(c.x - r * 0.52, c.y + r * 0.52), Pos2::new(c.x + r * 0.42, c.y - r * 0.42)],
                Stroke::new(2.2, color),
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.62, c.y + r * 0.62), Pos2::new(c.x - r * 0.44, c.y + r * 0.44)],
                Stroke::new(1.5, color),
            );
        }
        Icon::Check => {
            painter.line_segment([Pos2::new(c.x - r * 0.55, c.y + r * 0.05), Pos2::new(c.x - r * 0.12, c.y + r * 0.48)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.12, c.y + r * 0.48), Pos2::new(c.x + r * 0.58, c.y - r * 0.42)], st);
        }
        Icon::SignOut => {
            painter.line_segment([Pos2::new(c.x - r * 0.6, c.y - r * 0.62), Pos2::new(c.x - r * 0.08, c.y - r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.6, c.y - r * 0.62), Pos2::new(c.x - r * 0.6, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.6, c.y + r * 0.62), Pos2::new(c.x - r * 0.08, c.y + r * 0.62)], st);
            painter.line_segment([Pos2::new(c.x - r * 0.15, c.y), Pos2::new(c.x + r * 0.65, c.y)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.3, c.y - r * 0.34), Pos2::new(c.x + r * 0.66, c.y)], st);
            painter.line_segment([Pos2::new(c.x + r * 0.3, c.y + r * 0.34), Pos2::new(c.x + r * 0.66, c.y)], st);
        }
        Icon::Settings => {
            painter.circle_stroke(c, r * 0.30, st);
            painter.circle_stroke(c, r * 0.62, Stroke::new(1.4, color));
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                painter.circle_filled(
                    Pos2::new(c.x + r * 0.66 * a.cos(), c.y + r * 0.66 * a.sin()),
                    r * 0.14,
                    color,
                );
            }
        }
    }
}
