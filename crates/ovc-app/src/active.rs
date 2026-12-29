//! "Active effects": the lower part of the Effects tab. Everything that is on the picture
//! (placed effects, weather, looks, the timer…), and under it what was turned off and is
//! ready to come back. A click turns an effect on or off, × takes it off the list.

use super::*;

/// Something on the picture that isn't a placed layer.
#[derive(Clone, Copy, Debug)]
pub enum PicFx {
    Opposite(usize, usize),
    Anim(AnimKind),
    Warp(WarpKind),
    Look(Look),
    Filter(Filter),
    /// With its amount, to come back the same.
    Vignette(f32),
    Blur,
    Timer,
    Dice,
    Stars,
    Banner,
}

impl PicFx {
    pub fn name(self) -> String {
        match self {
            PicFx::Opposite(i, j) => OPPOSITES[i][j].0.into(),
            PicFx::Anim(k) => k.name().into(),
            PicFx::Warp(k) => k.name().into(),
            PicFx::Look(l) => l.name().into(),
            PicFx::Filter(f) => f.name().into(),
            PicFx::Vignette(_) => "Vignette".into(),
            PicFx::Blur => "Blur".into(),
            PicFx::Timer => "Timer".into(),
            PicFx::Dice => "Dice".into(),
            PicFx::Stars => "Reward stars".into(),
            PicFx::Banner => "Name banner".into(),
        }
    }

    fn icon(self) -> theme::ChipIcon {
        match self {
            PicFx::Anim(_) => theme::ChipIcon::Sparkle,
            PicFx::Warp(_) => theme::ChipIcon::Wave,
            PicFx::Look(_) | PicFx::Filter(_) | PicFx::Vignette(_) | PicFx::Blur => theme::ChipIcon::Tone,
            PicFx::Opposite(..) | PicFx::Timer | PicFx::Dice | PicFx::Stars | PicFx::Banner => theme::ChipIcon::Sign,
        }
    }

    /// The same effect (whatever its amount).
    pub fn same(self, o: PicFx) -> bool {
        match (self, o) {
            (PicFx::Opposite(a, b), PicFx::Opposite(c, d)) => (a, b) == (c, d),
            (PicFx::Anim(a), PicFx::Anim(b)) => a == b,
            (PicFx::Warp(a), PicFx::Warp(b)) => a == b,
            (PicFx::Look(a), PicFx::Look(b)) => a == b,
            (PicFx::Filter(a), PicFx::Filter(b)) => a == b,
            _ => std::mem::discriminant(&self) == std::mem::discriminant(&o),
        }
    }

    /// Only one of these can be on at a time: turning `self` on replaces `o`.
    fn replaces(self, o: PicFx) -> bool {
        let one_of = |p: PicFx| match p {
            PicFx::Warp(_) => 1,
            PicFx::Look(_) => 2,
            PicFx::Filter(_) => 3,
            PicFx::Opposite(..) => 4,
            _ => 0,
        };
        // Some opposites are distortions, so those two share the one distortion slot.
        let warps = |p: PicFx| match p {
            PicFx::Warp(_) => true,
            PicFx::Opposite(i, j) => matches!(OPPOSITES[i][j].2, Side::Warp(_)),
            _ => false,
        };
        !self.same(o) && ((one_of(self) != 0 && one_of(self) == one_of(o)) || (warps(self) && warps(o)))
    }
}

/// Everything on the picture besides the placed layers.
pub fn on_picture(fx: &Fx) -> Vec<PicFx> {
    let mut v = Vec::new();
    let side = fx.opposite.map(|(i, j)| OPPOSITES[i][j].2);
    if let Some((i, j)) = fx.opposite {
        v.push(PicFx::Opposite(i, j));
    }
    // An opposite's own animation / distortion is already listed under its word.
    v.extend(fx.anims.iter().map(|a| a.kind).filter(|k| !matches!(side, Some(Side::Anim(s)) if s == *k)).map(PicFx::Anim));
    if fx.warp.kind != WarpKind::None && !matches!(side, Some(Side::Warp(s)) if s == fx.warp.kind) {
        v.push(PicFx::Warp(fx.warp.kind));
    }
    if fx.look != Look::None {
        v.push(PicFx::Look(fx.look));
    }
    if fx.filter != Filter::None {
        v.push(PicFx::Filter(fx.filter));
    }
    if fx.vignette_amount > 0.0 {
        v.push(PicFx::Vignette(fx.vignette_amount));
    }
    if fx.blur_on {
        v.push(PicFx::Blur);
    }
    if fx.tools.timer.is_some() {
        v.push(PicFx::Timer);
    }
    if fx.tools.dice.is_some() {
        v.push(PicFx::Dice);
    }
    if fx.tools.stars_on {
        v.push(PicFx::Stars);
    }
    if fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) {
        v.push(PicFx::Banner);
    }
    v
}

#[derive(Clone, Copy)]
enum Target {
    Layer(usize),
    Pic(PicFx),
}

struct Row {
    target: Target,
    name: String,
    icon: theme::ChipIcon,
    on: bool,
}

/// A click on an effect in the browser: turn every copy of it on the picture on / off.
/// False when it isn't there yet (then it is added).
pub fn toggle_layers(fx: &mut Fx, key: &str, selected: &mut Option<usize>) -> bool {
    let copies: Vec<usize> = (0..fx.overlays.len()).filter(|&i| fx.overlays[i].thumb_key.as_deref() == Some(key)).collect();
    let Some(&last) = copies.last() else { return false };
    let on = !copies.iter().any(|&i| fx.overlays[i].on);
    for &i in &copies {
        fx.overlays[i].on = on;
    }
    if on {
        *selected = Some(last);
    } else if selected.is_some_and(|s| copies.contains(&s)) {
        *selected = None;
    }
    true
}

/// `key` is a placed effect that is on now.
pub fn layer_on(fx: &Fx, key: &str) -> bool {
    fx.overlays.iter().any(|o| o.on && o.thumb_key.as_deref() == Some(key))
}

impl Studio {
    fn pic_off(&mut self, fx: &mut Fx, p: PicFx, keep: bool, ctx: &egui::Context) {
        match p {
            PicFx::Opposite(..) => fx.set_opposite(None),
            PicFx::Anim(k) => fx.anims.retain(|a| a.kind != k),
            PicFx::Warp(_) => fx.warp.kind = WarpKind::None,
            PicFx::Look(_) => fx.look = Look::None,
            PicFx::Filter(_) => fx.filter = Filter::None,
            PicFx::Vignette(_) => fx.vignette_amount = 0.0,
            PicFx::Blur => fx.blur_on = false,
            PicFx::Timer => {
                // It waits where it was, and goes on from there.
                self.off_timer = fx.tools.timer.take().map(|mut t| {
                    let ran = t.is_running();
                    if ran {
                        t.pause_or_go();
                    }
                    (t, ran)
                });
            }
            PicFx::Dice => fx.tools.dice = None,
            PicFx::Stars => fx.tools.stars_on = false,
            PicFx::Banner => {
                if fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) {
                    self.toggle_banner(fx, ctx);
                }
            }
        }
        self.off_fx.retain(|o| !o.same(p));
        if keep {
            self.off_fx.push(p);
        }
    }

    fn pic_on(&mut self, fx: &mut Fx, p: PicFx, ctx: &egui::Context) {
        // What it replaces stays within reach.
        for o in on_picture(fx).into_iter().filter(|o| p.replaces(*o)) {
            self.pic_off(fx, o, true, ctx);
        }
        self.off_fx.retain(|o| !o.same(p));
        match p {
            PicFx::Opposite(i, j) => fx.set_opposite(Some((i, j))),
            PicFx::Anim(k) => {
                if !fx.anims.iter().any(|a| a.kind == k) {
                    fx.anims.push(ovc_effects::anim::Anim::new(k));
                }
            }
            PicFx::Warp(k) => fx.warp.kind = k,
            PicFx::Look(l) => fx.look = l,
            PicFx::Filter(f) => fx.filter = f,
            PicFx::Vignette(a) => fx.vignette_amount = a,
            PicFx::Blur => fx.blur_on = true,
            PicFx::Timer => {
                if let Some((mut t, ran)) = self.off_timer.take() {
                    if ran {
                        t.pause_or_go();
                    }
                    fx.tools.timer = Some(t);
                }
            }
            PicFx::Dice => fx.tools.roll(),
            PicFx::Stars => fx.tools.stars_on = true,
            PicFx::Banner => self.toggle_banner(fx, ctx),
        }
    }

    /// The lower part of the Effects tab.
    pub fn active_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, fx: &mut Fx) {
        let pics = on_picture(fx);
        // Turned on again from its own page: no longer waiting.
        self.off_fx.retain(|o| !pics.iter().any(|p| p.same(*o)));
        let layer = |(i, o): (usize, &Overlay)| Row { target: Target::Layer(i), name: o.name.clone(), icon: theme::ChipIcon::Picture, on: o.on };
        let pic = |p: PicFx, on: bool| Row { target: Target::Pic(p), name: p.name(), icon: p.icon(), on };
        let (mut on, mut off): (Vec<Row>, Vec<Row>) = fx.overlays.iter().enumerate().map(layer).partition(|r| r.on);
        on.extend(pics.iter().map(|&p| pic(p, true)));
        off.extend(self.off_fx.iter().map(|&p| pic(p, false)));

        let (mut toggle, mut remove, mut edit) = (None::<(Target, bool)>, None::<Target>, None::<usize>);
        let (mut all_off, mut clear_off) = (false, false);
        // Half of the tab at most, so there is always room to choose from.
        let most = (ui.available_height() * 0.6).max(120.0);
        egui::TopBottomPanel::bottom("active-effects")
            .resizable(true)
            .default_height(220.0_f32.min(most))
            .height_range(110.0..=most)
            .frame(egui::Frame::none().fill(theme::panel()).inner_margin(egui::Margin { left: 0.0, right: 0.0, top: 8.0, bottom: 0.0 }))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Active effects").strong().size(15.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        all_off = ui
                            .add_enabled(!on.is_empty(), egui::Button::new("Turn all off"))
                            .on_hover_text("Clean picture. They stay below, ready to turn on again. (The background stays.)")
                            .clicked();
                    });
                });
                if fx.clip && !on.is_empty() {
                    ui.label(egui::RichText::new("Waiting: a video goes out without effects.").small().color(theme::warn()));
                }
                ui.add_space(2.0);
                egui::ScrollArea::vertical().id_salt("active-effects-list").auto_shrink([false, false]).show(ui, |ui| {
                    if on.is_empty() {
                        ui.label(egui::RichText::new("Nothing is on. Click an effect above to turn it on.").color(theme::text_dim()));
                    }
                    for (rows, is_on) in [(&on, true), (&off, false)] {
                        if rows.is_empty() {
                            continue;
                        }
                        if !is_on {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Off, click to turn on").size(13.0).color(theme::text_dim()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    clear_off = ui.small_button("Clear").on_hover_text("Forget the effects that are off (they stay in the list above)").clicked();
                                });
                            });
                        }
                        let gap = 6.0;
                        // Room for the scroll bar.
                        let avail = ui.available_width() - 6.0;
                        let cols = ((avail + gap) / (160.0 + gap)).floor().max(2.0) as usize;
                        let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
                        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                        for line in rows.chunks(cols) {
                            ui.horizontal(|ui| {
                                for r in line {
                                    let (id, thumb, selected) = match r.target {
                                        Target::Layer(i) => {
                                            let ov = &fx.overlays[i];
                                            let src = ov.source.as_ref();
                                            let t = ov.thumb_key.as_deref().and_then(|k| self.thumbs.get_for(k, || src.and_then(library::effect_ref_of)));
                                            (egui::Id::new(("active-layer", i)), t.map(|t| (t.id(), t.size_vec2())), self.selected == Some(i))
                                        }
                                        Target::Pic(p) => (egui::Id::new(("active-pic", format!("{:?}", p.icon()), p.name())), None, false),
                                    };
                                    let c = theme::effect_chip(ui, id, w, thumb, r.icon, &r.name, r.on, selected);
                                    if c.remove {
                                        remove = Some(r.target);
                                    } else if c.resp.clicked() {
                                        toggle = Some((r.target, !r.on));
                                    }
                                    if let Target::Layer(i) = r.target {
                                        c.resp.context_menu(|ui| {
                                            if ui.button("Size, opacity, order…").clicked() {
                                                edit = Some(i);
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                }
                            });
                        }
                    }
                });
            });

        match toggle {
            Some((Target::Layer(i), on)) => {
                fx.overlays[i].on = on;
                if on {
                    self.selected = Some(i);
                } else if self.selected == Some(i) {
                    self.selected = None;
                }
            }
            Some((Target::Pic(p), true)) => self.pic_on(fx, p, ctx),
            Some((Target::Pic(p), false)) => self.pic_off(fx, p, true, ctx),
            None => {}
        }
        match remove {
            Some(Target::Layer(i)) => {
                fx.overlays.remove(i);
                self.selected = None;
            }
            Some(Target::Pic(p)) => {
                if pics.iter().any(|o| o.same(p)) {
                    self.pic_off(fx, p, false, ctx);
                }
                self.off_fx.retain(|o| !o.same(p));
            }
            None => {}
        }
        if all_off {
            for o in &mut fx.overlays {
                o.on = false;
            }
            for p in pics {
                self.pic_off(fx, p, true, ctx);
            }
            self.selected = None;
        }
        if clear_off {
            fx.overlays.retain(|o| o.on);
            self.off_fx.clear();
            self.selected = None;
        }
        if let Some(i) = edit {
            self.selected = Some(i);
            self.tab = Tab::Layers;
        }
    }
}
