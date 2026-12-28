//! Desenho e controles em coordenadas de projeto (1120 x 700), escaladas para a janela.

use egui::epaint::{Mesh, PathStroke};
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, vec2,
};
use nice_plug::prelude::*;

pub const WIDTH: f32 = 1120.0;
pub const HEIGHT: f32 = 700.0;
pub const TITLE_FONT: &str = "titulo";

pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[derive(Clone, Copy)]
pub struct KnobStyle {
    pub body: Color32,
    pub rim: Color32,
    pub pointer: Color32,
    pub label: Color32,
}

pub struct Canvas<'a> {
    pub ui: &'a Ui,
    pub setter: ParamSetter<'a>,
    painter: Painter,
    origin: Pos2,
    scale: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(ui: &'a Ui, setter: ParamSetter<'a>) -> Self {
        let area = ui.clip_rect();
        let scale = (area.width() / WIDTH).min(area.height() / HEIGHT);
        let origin = area.center() - vec2(WIDTH, HEIGHT) * scale / 2.0;
        Self {
            ui,
            setter,
            painter: ui.painter().clone(),
            origin,
            scale,
        }
    }

    pub fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    pub fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(w, h) * self.scale)
    }

    fn stroke(&self, width: f32, color: Color32) -> Stroke {
        Stroke::new(width * self.scale, color)
    }

    /// Restringe o desenho a um retângulo enquanto `f` roda.
    pub fn clipped(&mut self, [x, y, w, h]: [f32; 4], f: impl FnOnce(&Self)) {
        let old = self.painter.clone();
        self.painter = old.with_clip_rect(self.area(x, y, w, h).intersect(old.clip_rect()));
        f(self);
        self.painter = old;
    }

    pub fn rect(&self, [x, y, w, h]: [f32; 4], radius: f32, fill: Color32) {
        self.painter
            .rect_filled(self.area(x, y, w, h), radius * self.scale, fill);
    }

    pub fn frame(&self, [x, y, w, h]: [f32; 4], radius: f32, width: f32, color: Color32) {
        self.painter.rect_stroke(
            self.area(x, y, w, h),
            radius * self.scale,
            self.stroke(width, color),
            StrokeKind::Inside,
        );
    }

    pub fn circle(&self, x: f32, y: f32, r: f32, fill: Color32) {
        self.painter
            .circle_filled(self.at(x, y), r * self.scale, fill);
    }

    pub fn ring(&self, x: f32, y: f32, r: f32, width: f32, color: Color32) {
        self.painter
            .circle_stroke(self.at(x, y), r * self.scale, self.stroke(width, color));
    }

    pub fn ellipse(&self, x: f32, y: f32, rx: f32, ry: f32, fill: Color32) {
        let radius = vec2(rx, ry) * self.scale;
        self.painter
            .add(Shape::ellipse_filled(self.at(x, y), radius, fill));
    }

    pub fn line(&self, points: &[[f32; 2]], width: f32, color: Color32) {
        let points = points.iter().map(|p| self.at(p[0], p[1])).collect();
        let stroke = PathStroke::from(self.stroke(width, color));
        self.painter.add(Shape::line(points, stroke));
    }

    pub fn convex(&self, points: &[[f32; 2]], fill: Color32) {
        let points = points.iter().map(|p| self.at(p[0], p[1])).collect();
        self.painter
            .add(Shape::convex_polygon(points, fill, Stroke::NONE));
    }

    /// Preenche a faixa entre duas curvas com o mesmo número de pontos.
    pub fn ribbon(&self, a: &[[f32; 2]], b: &[[f32; 2]], fill: Color32) {
        let mut mesh = Mesh::default();
        for (p, q) in a.iter().zip(b) {
            mesh.colored_vertex(self.at(p[0], p[1]), fill);
            mesh.colored_vertex(self.at(q[0], q[1]), fill);
        }
        for i in (0..2 * (a.len() as u32 - 1)).step_by(2) {
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 1, i + 2, i + 3);
        }
        self.painter.add(Shape::mesh(mesh));
        // As bordas da malha não têm antisserrilhado; uma linha fina resolve.
        self.line(a, 0.8, fill);
        self.line(b, 0.8, fill);
    }

    fn put_text(&self, x: f32, y: f32, anchor: Align2, text: &str, font: FontId, color: Color32) {
        self.painter.text(self.at(x, y), anchor, text, font, color);
    }

    pub fn title(&self, x: f32, y: f32, size: f32, anchor: Align2, text: &str, color: Color32) {
        let font = FontId::new(size * self.scale, FontFamily::Name(TITLE_FONT.into()));
        self.put_text(x, y, anchor, text, font, color);
    }

    pub fn label(&self, x: f32, y: f32, size: f32, anchor: Align2, text: &str, color: Color32) {
        let font = FontId::proportional(size * self.scale);
        self.put_text(x, y, anchor, text, font, color);
    }

    pub fn interact(&self, area: Rect, id: &str, sense: Sense) -> Response {
        self.ui
            .interact(area, self.ui.scope_id().with(id), sense)
            .on_hover_cursor(CursorIcon::PointingHand)
    }

    /// Botão giratório: arraste na vertical (Shift para ajuste fino), roda do mouse, ou clique
    /// duplo para voltar ao padrão. O rótulo vira o valor enquanto o botão está em uso.
    pub fn knob(&self, param: &FloatParam, [x, y]: [f32; 2], r: f32, label: &str, s: KnobStyle) {
        let center = self.at(x, y);
        let area = Rect::from_center_size(center, Vec2::splat(2.2 * r * self.scale));
        let response = self.interact(area, param.name(), Sense::click_and_drag());

        // Durante o áudio o valor só volta pelo host no próximo bloco, então o arraste é
        // acumulado aqui em vez de relido do parâmetro.
        let drag = response.id.with("arraste");
        let mut value = param.unmodulated_normalized_value();
        if response.drag_started() {
            self.setter.begin_set_parameter(param);
            self.ui.data_mut(|d| d.insert_temp(drag, value));
        }
        if response.dragged() {
            let fine = if self.ui.input(|i| i.modifiers.shift) {
                0.2
            } else {
                1.0
            };
            let step = -response.drag_delta().y / (180.0 * self.scale) * fine;
            let start = self.ui.data(|d| d.get_temp(drag)).unwrap_or(value);
            value = (start + step).clamp(0.0, 1.0);
            self.ui.data_mut(|d| d.insert_temp(drag, value));
            self.setter.set_parameter_normalized(param, value);
        }
        if response.drag_stopped() {
            self.setter.end_set_parameter(param);
        }
        let scroll = self.ui.input(|i| i.smooth_scroll_delta.y);
        let new = if response.double_clicked() {
            Some(param.default_normalized_value())
        } else if response.hovered() && scroll != 0.0 {
            Some((value + scroll / 1200.0).clamp(0.0, 1.0))
        } else {
            None
        };
        if let Some(new) = new {
            value = new;
            self.setter.begin_set_parameter(param);
            self.setter.set_parameter_normalized(param, value);
            self.setter.end_set_parameter(param);
        }

        let active = response.hovered() || response.dragged();
        let angle = |v: f32| (135.0 + 270.0 * v).to_radians();
        for i in 0..=10 {
            let (sin, cos) = angle(i as f32 / 10.0).sin_cos();
            let tick = |d: f32| [x + cos * (r + d), y + sin * (r + d)];
            self.line(&[tick(3.0), tick(6.0)], 1.2, s.label);
        }
        self.circle(x + 0.8, y + 2.2, r + 0.5, Color32::from_black_alpha(90));
        self.circle(x, y, r, s.rim);
        self.circle(x, y, r * 0.84, s.body);
        self.circle(x, y - r * 0.1, r * 0.62, s.body.gamma_multiply(0.85));
        self.circle(x, y, r * 0.58, s.body);
        let (sin, cos) = angle(value).sin_cos();
        let on_knob = |k: f32| [x + cos * r * k, y + sin * r * k];
        self.line(&[on_knob(0.25), on_knob(0.92)], 2.8, s.pointer);
        if active {
            self.ring(x, y, r, 1.6, s.pointer);
        }

        let value_text;
        let text = if active {
            value_text = param.normalized_value_to_string(value, true);
            value_text.as_str()
        } else {
            label
        };
        self.label(x, y + r + 13.0, 10.5, Align2::CENTER_CENTER, text, s.label);
    }

    fn toggle(&self, param: &BoolParam) {
        self.setter.begin_set_parameter(param);
        self.setter.set_parameter(param, !param.value());
        self.setter.end_set_parameter(param);
    }

    /// Pedaleira de metal com LED.
    pub fn footswitch(&self, param: &BoolParam, [x, y]: [f32; 2], led: [f32; 2], color: Color32) {
        let area = Rect::from_center_size(self.at(x, y), Vec2::splat(40.0 * self.scale));
        let response = self.interact(area, param.name(), Sense::click());
        if response.clicked() {
            self.toggle(param);
        }
        let pressed = response.is_pointer_button_down_on() as u8 as f32;
        self.circle(x + 1.0, y + 3.0, 19.0, Color32::from_black_alpha(100));
        self.circle(x, y, 18.5, hex(0x8D9296));
        self.circle(x, y, 16.0, hex(0x5E6367));
        self.circle(x, y, 12.5 - pressed, hex(0xD9DCDE));
        self.circle(x - 1.5, y - 2.0, 8.5 - pressed, hex(0xF4F5F6));
        self.led(led, param.value(), color);
    }

    pub fn led(&self, [x, y]: [f32; 2], on: bool, color: Color32) {
        self.circle(x, y, 6.0, hex(0x1B1B1B));
        if on {
            self.circle(x, y, 11.0, color.gamma_multiply(0.28));
            self.circle(x, y, 4.6, color);
            self.circle(x - 1.2, y - 1.4, 1.6, Color32::WHITE);
        } else {
            self.circle(x, y, 4.6, color.lerp_to_gamma(Color32::BLACK, 0.72));
        }
    }

    pub fn chip(
        &self,
        area: [f32; 4],
        id: &str,
        text: &str,
        on: bool,
        ink: Color32,
        paper: Color32,
    ) -> bool {
        let [x, y, w, h] = area;
        let response = self.interact(self.area(x, y, w, h), id, Sense::click());
        self.rect(area, 3.0, if on { ink } else { paper });
        self.frame(area, 3.0, if response.hovered() { 1.8 } else { 1.0 }, ink);
        let color = if on { paper } else { ink };
        self.label(
            x + w / 2.0,
            y + h / 2.0,
            // Botões altos, como os do menu de áudio, levam letra maior.
            if h > 26.0 { 13.0 } else { 9.5 },
            Align2::CENTER_CENTER,
            text,
            color,
        );
        response.clicked()
    }

    /// Uma opção por botão, lado a lado.
    pub fn selector<T: Enum + PartialEq + 'static>(
        &self,
        param: &EnumParam<T>,
        [x, y, w, h]: [f32; 4],
        ink: Color32,
        paper: Color32,
    ) {
        let names = T::variants();
        let step = w / names.len() as f32;
        let current = param.value().to_index();
        for (i, name) in names.iter().enumerate() {
            let area = [x + step * i as f32, y, step - 3.0, h];
            let id = format!("{}{name}", param.name());
            if self.chip(area, &id, name, i == current, ink, paper) {
                self.set_enum(param, i);
            }
        }
    }

    /// Um botão só, que avança para a próxima opção a cada clique.
    pub fn cycler<T: Enum + PartialEq + 'static>(
        &self,
        param: &EnumParam<T>,
        area: [f32; 4],
        prefix: &str,
        ink: Color32,
        paper: Color32,
    ) {
        let (names, current) = (T::variants(), param.value().to_index());
        let text = format!("{prefix}{}", names[current]);
        if self.chip(area, param.name(), &text, current != 0, ink, paper) {
            self.set_enum(param, (current + 1) % names.len());
        }
    }

    fn set_enum<T: Enum + PartialEq + 'static>(&self, param: &EnumParam<T>, index: usize) {
        self.setter.begin_set_parameter(param);
        self.setter.set_parameter(param, T::from_index(index));
        self.setter.end_set_parameter(param);
    }

    pub fn toggle_chip(
        &self,
        param: &BoolParam,
        area: [f32; 4],
        text: &str,
        ink: Color32,
        paper: Color32,
    ) {
        if self.chip(area, param.name(), text, param.value(), ink, paper) {
            self.toggle(param);
        }
    }

    /// Posição do ponteiro em coordenadas de projeto.
    pub fn pointer(&self) -> Option<[f32; 2]> {
        let p = self.ui.input(|i| i.pointer.interact_pos())? - self.origin;
        Some([p.x / self.scale, p.y / self.scale])
    }

    pub fn hovering(&self, [x, y, w, h]: [f32; 4]) -> bool {
        let area = self.area(x, y, w, h);
        self.ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| area.contains(p))
    }
}
