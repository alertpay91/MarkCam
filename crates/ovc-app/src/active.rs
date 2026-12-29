//! "Active effects": the lower part of the Effects tab, one list of everything chosen for
//! the picture (placed effects, weather, looks, the timer…). The eye hides an effect for a
//! moment and shows it again, in its place in the list; × takes it off; the heart puts it
//! under Favorites, the other view of the effect browser.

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
    Wheel,
    Stars,
    Card,
    Banner,
    /// The word from Learn words.
    Word,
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
            PicFx::Wheel => "Number wheel".into(),
            PicFx::Card => "End-of-lesson card".into(),
            PicFx::Stars => "Rewards".into(),
            PicFx::Banner => "Name banner".into(),
            PicFx::Word => "Learn words".into(),
        }
    }

    pub fn icon(self) -> theme::ChipIcon {
        match self {
            PicFx::Anim(_) => theme::ChipIcon::Sparkle,
            PicFx::Warp(_) => theme::ChipIcon::Wave,
            PicFx::Look(_) | PicFx::Filter(_) | PicFx::Vignette(_) | PicFx::Blur => theme::ChipIcon::Tone,
            PicFx::Opposite(..) | PicFx::Timer | PicFx::Dice | PicFx::Wheel | PicFx::Stars | PicFx::Card | PicFx::Banner | PicFx::Word => theme::ChipIcon::Sign,
        }
    }

    /// Its name in the settings (favorites, hidden effects); a timer, a word and a card aren't remembered.
    pub fn id(self) -> Option<String> {
        Some(match self {
            PicFx::Opposite(i, j) => format!("fx:opposite:{i}:{j}"),
            PicFx::Anim(k) => format!("fx:anim:{}", k.id()),
            PicFx::Warp(k) => format!("fx:warp:{}", k.id()),
            PicFx::Look(l) => format!("fx:look:{}", l.id()),
            PicFx::Filter(f) => format!("fx:filter:{}", f.id()),
            PicFx::Vignette(_) => "fx:vignette".into(),
            PicFx::Blur => "fx:blur".into(),
            PicFx::Dice => "fx:dice".into(),
            PicFx::Wheel => "fx:wheel".into(),
            PicFx::Stars => "fx:stars".into(),
            PicFx::Banner => "fx:banner".into(),
            PicFx::Timer | PicFx::Word | PicFx::Card => return None,
        })
    }

    pub fn from_id(id: &str) -> Option<PicFx> {
        PicFx::all().filter(|_| id.starts_with("fx:")).find(|p| p.id().as_deref() == Some(id))
    }

    /// All that have an id.
    pub fn all() -> impl Iterator<Item = PicFx> {
        (0..OPPOSITES.len())
            .flat_map(|i| [PicFx::Opposite(i, 0), PicFx::Opposite(i, 1)])
            .chain(AnimKind::ALL.into_iter().map(PicFx::Anim))
            .chain(WarpKind::ALL.into_iter().filter(|k| *k != WarpKind::None).map(PicFx::Warp))
            .chain(Look::ALL.into_iter().filter(|k| *k != Look::None).map(PicFx::Look))
            .chain(Filter::ALL.into_iter().filter(|k| *k != Filter::None).map(PicFx::Filter))
            .chain([PicFx::Vignette(0.5), PicFx::Blur, PicFx::Dice, PicFx::Wheel, PicFx::Stars, PicFx::Banner])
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
            PicFx::Opposite(..) | PicFx::Word => 4, // one word at a time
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
    v.extend(fx.anims.iter().map(|a| a.kind).filter(|k| !matches!(side, Some(Side::Anim(s)) if s == *k) && fx.word_anim != Some(*k)).map(PicFx::Anim));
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
    if fx.tools.wheel.on {
        v.push(PicFx::Wheel);
    }
    if fx.tools.card.shown.is_some() {
        v.push(PicFx::Card);
    }
    if fx.tools.stars_on {
        v.push(PicFx::Stars);
    }
    if fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) {
        v.push(PicFx::Banner);
    }
    if fx.word_on {
        v.push(PicFx::Word);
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
    /// What it is called among the favorites (`None`: can't be one).
    fav: Option<String>,
}

/// How a placed effect was set up when it was taken off, to come back the same.
#[derive(Clone, Copy)]
pub struct Placement {
    pos: [f32; 2],
    size: [f32; 2],
    scale: f32,
    angle: f32,
    opacity: f32,
    nudge: [f32; 2],
    remove_green: bool,
}

impl Placement {
    fn of(o: &Overlay) -> Self {
        Placement { pos: o.pos, size: o.size, scale: o.scale, angle: o.angle, opacity: o.opacity, nudge: o.nudge, remove_green: o.remove_green }
    }
    pub fn put(self, o: &mut Overlay) {
        (o.pos, o.size, o.scale, o.angle) = (self.pos, self.size, self.scale, self.angle);
        (o.opacity, o.nudge, o.remove_green) = (self.opacity, self.nudge, self.remove_green);
    }
}

/// `key` is a placed effect that is on now.
pub fn layer_on(fx: &Fx, key: &str) -> bool {
    fx.overlays.iter().any(|o| o.on && o.thumb_key.as_deref() == Some(key))
}

impl Studio {
    /// A click on an effect in the browser: off the picture, or (hidden) shown again.
    /// False when it isn't there yet (then it is added).
    pub fn click_effect(&mut self, fx: &mut Fx, key: &str) -> bool {
        let copies: Vec<usize> = (0..fx.overlays.len()).filter(|&i| fx.overlays[i].thumb_key.as_deref() == Some(key)).collect();
        let Some(&last) = copies.last() else { return false };
        if copies.iter().any(|&i| fx.overlays[i].on) {
            for &i in copies.iter().rev() {
                self.take_off(fx, i);
            }
        } else {
            for &i in &copies {
                fx.overlays[i].on = true;
            }
            self.selected = Some(last);
        }
        true
    }

    fn take_off(&mut self, fx: &mut Fx, i: usize) {
        let o = fx.overlays.remove(i);
        if let Some(k) = &o.thumb_key {
            self.placed.insert(k.clone(), Placement::of(&o));
        }
        self.selected = None;
    }

    /// Bring the list of whole-picture effects up to date with what is on: they are also
    /// switched on their own pages. Each keeps its place.
    fn sync_pics(&mut self, fx: &Fx) {
        let on = on_picture(fx);
        self.pics.retain_mut(|(p, hidden)| match on.iter().find(|o| o.same(*p)) {
            Some(o) => {
                (*p, *hidden) = (*o, false);
                true
            }
            None => *hidden,
        });
        for o in on {
            if !self.pics.iter().any(|(p, _)| p.same(o)) {
                self.pics.push((o, false));
            }
        }
    }

    /// The hidden whole-picture effects, for the settings.
    pub fn hidden_pics(&self) -> Vec<String> {
        self.pics.iter().filter(|(_, hidden)| *hidden).filter_map(|(p, _)| p.id()).collect()
    }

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
            PicFx::Wheel => fx.tools.wheel.on = false,
            PicFx::Card => fx.tools.card.shown = None,
            PicFx::Word => fx.clear_word(),
            PicFx::Stars => fx.tools.stars_on = false,
            PicFx::Banner => {
                if fx.banner.as_ref().is_some_and(|b| !b.is_leaving()) {
                    self.toggle_banner(fx, ctx);
                }
            }
        }
        if keep {
            match self.pics.iter_mut().find(|(o, _)| o.same(p)) {
                Some(e) => *e = (p, true),
                None => self.pics.push((p, true)),
            }
        } else {
            self.pics.retain(|(o, _)| !o.same(p));
        }
    }

    pub fn pic_on(&mut self, fx: &mut Fx, p: PicFx, ctx: &egui::Context) {
        // What it replaces stays in the list, hidden.
        for o in on_picture(fx).into_iter().filter(|o| p.replaces(*o)) {
            self.pic_off(fx, o, true, ctx);
        }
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
            PicFx::Wheel => fx.tools.wheel.on = true,
            PicFx::Card => fx.tools.card.shown = Some(std::time::Instant::now()),
            PicFx::Word => self.word_again(),
            PicFx::Stars => fx.tools.stars_on = true,
            PicFx::Banner => self.toggle_banner(fx, ctx),
        }
    }

    /// The lower part of the Effects tab.
    pub fn active_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, fx: &mut Fx) {
        self.sync_pics(fx);
        let mut rows: Vec<Row> = Vec::new();
        for (i, o) in fx.overlays.iter().enumerate() {
            let fav = o.thumb_key.as_deref().and_then(|k| self.lib.org_key_of(k));
            rows.push(Row { target: Target::Layer(i), name: o.name.clone(), icon: theme::ChipIcon::Picture, on: o.on, fav });
        }
        rows.extend(self.pics.iter().map(|&(p, hidden)| Row { target: Target::Pic(p), name: p.name(), icon: p.icon(), on: !hidden, fav: p.id() }));
        let any_on = rows.iter().any(|r| r.on);

        let (mut eye, mut remove, mut edit, mut heart) = (None::<(Target, bool)>, None::<Target>, None::<usize>, None::<String>);
        let (mut eye_all, mut remove_all) = (false, false);
        let room = ui.available_height();
        egui::TopBottomPanel::bottom("active-effects")
            .resizable(true)
            .default_height(230.0_f32.min(room * 0.42))
            .height_range(100.0..=(room * 0.65).max(110.0))
            .frame(egui::Frame::none().fill(theme::panel()).inner_margin(egui::Margin { left: 0.0, right: 0.0, top: 8.0, bottom: 0.0 }))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Active effects").strong().size(15.0));
                    if !rows.is_empty() {
                        ui.label(egui::RichText::new(format!("({})", rows.len())).color(theme::text_dim()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            remove_all = ui.button("Remove all").on_hover_text("Empty this list").clicked();
                            eye_all = ui
                                .button(if any_on { "Hide all" } else { "Show all" })
                                .on_hover_text("A clean picture for a moment. The effects stay in the list.")
                                .clicked();
                        });
                    }
                });
                if fx.clip && any_on {
                    ui.label(egui::RichText::new("Waiting: a video goes out without effects.").small().color(theme::warn()));
                }
                egui::ScrollArea::vertical().id_salt("active-effects-list").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if rows.is_empty() {
                        ui.label(egui::RichText::new("Nothing yet. Click an effect above to put it on the picture.").color(theme::text_dim()));
                    }
                    for r in &rows {
                        let (id, thumb, selected) = match r.target {
                            Target::Layer(i) => {
                                let ov = &fx.overlays[i];
                                let src = ov.source.as_ref();
                                let t = ov.thumb_key.as_deref().and_then(|k| self.thumbs.get_for(k, || src.and_then(library::effect_ref_of)));
                                (egui::Id::new(("active-layer", i)), t.map(|t| (t.id(), t.size_vec2())), self.selected == Some(i))
                            }
                            Target::Pic(p) => (egui::Id::new(("active-pic", format!("{:?}", p.icon()), p.name())), None, false),
                        };
                        let fav = r.fav.as_deref().map(|f| self.lib.is_favorite(f));
                        let c = theme::effect_row(ui, id, thumb, r.icon, &r.name, r.on, selected, fav);
                        if c.remove {
                            remove = Some(r.target);
                        } else if c.eye {
                            eye = Some((r.target, !r.on));
                        } else if c.heart {
                            heart = r.fav.clone();
                        } else if let Target::Layer(i) = r.target {
                            if c.resp.clicked() {
                                self.selected = Some(i);
                            }
                            c.resp.context_menu(|ui| {
                                if ui.button("Size, opacity, order…").clicked() {
                                    edit = Some(i);
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                });
            });

        match eye {
            Some((Target::Layer(i), on)) => {
                fx.overlays[i].on = on;
                self.selected = if on { Some(i) } else { self.selected.filter(|s| *s != i) };
            }
            Some((Target::Pic(p), true)) => self.pic_on(fx, p, ctx),
            Some((Target::Pic(p), false)) => self.pic_off(fx, p, true, ctx),
            None => {}
        }
        match remove {
            Some(Target::Layer(i)) => self.take_off(fx, i),
            Some(Target::Pic(p)) => self.remove_pic(fx, p, ctx),
            None => {}
        }
        if let Some(h) = heart {
            self.lib.toggle_favorite(&h);
        }
        if eye_all {
            if any_on {
                let layers = (0..fx.overlays.len()).filter(|&i| fx.overlays[i].on).collect();
                let pics: Vec<PicFx> = self.pics.iter().filter(|(_, hidden)| !hidden).map(|(p, _)| *p).collect();
                for o in &mut fx.overlays {
                    o.on = false;
                }
                for &p in &pics {
                    self.pic_off(fx, p, true, ctx);
                }
                self.hid_all = Some((fx.overlays.len(), layers, pics));
            } else {
                // Only what "Hide all" hid: the ones hidden before it stay hidden.
                let before = self.hid_all.take().filter(|(n, layers, pics)| *n == fx.overlays.len() && !(layers.is_empty() && pics.is_empty()));
                for (i, o) in fx.overlays.iter_mut().enumerate() {
                    o.on = before.as_ref().is_none_or(|b| b.1.contains(&i));
                }
                for (p, _) in self.pics.clone() {
                    if before.as_ref().is_none_or(|b| b.2.iter().any(|o| o.same(p))) {
                        self.pic_on(fx, p, ctx);
                    }
                }
            }
            self.selected = None;
        }
        if remove_all {
            for i in (0..fx.overlays.len()).rev() {
                self.take_off(fx, i);
            }
            for (p, _) in self.pics.clone() {
                self.remove_pic(fx, p, ctx);
            }
        }
        if let Some(i) = edit {
            self.selected = Some(i);
            self.tab = Tab::Layers;
        }
    }

    pub fn remove_pic(&mut self, fx: &mut Fx, p: PicFx, ctx: &egui::Context) {
        if on_picture(fx).iter().any(|o| o.same(p)) {
            self.pic_off(fx, p, false, ctx);
        }
        self.pics.retain(|(o, _)| !o.same(p));
    }

    /// The Favorites view of the effect browser. Effects to add go into `add`.
    pub fn favorites_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, fx: &mut Fx, have_face_models: bool, add: &mut Vec<library::Item>) {
        enum Fav {
            Item(library::Item),
            Pic(PicFx),
        }
        let favs: Vec<(String, Fav)> = self
            .lib
            .favorites()
            .into_iter()
            .filter_map(|id| {
                let f = match PicFx::from_id(&id) {
                    Some(p) => Fav::Pic(p),
                    None => Fav::Item(self.lib.item(&id)?),
                };
                Some((id, f))
            })
            .collect();
        if favs.is_empty() {
            ui.add_space(8.0);
            ui.label("No favorites yet.");
            ui.label(egui::RichText::new("Click the heart on an effect, above or in the list below, and it will wait for you here.").color(theme::text_dim()));
            return;
        }
        let on = on_picture(fx);
        egui::ScrollArea::vertical().id_salt("favorites").auto_shrink([false, false]).show(ui, |ui| {
            let gap = 8.0;
            let avail = ui.available_width();
            let cols = ((avail + gap) / (104.0 + gap)).floor().max(2.0) as usize;
            let tile = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            for row in favs.chunks(cols) {
                ui.horizontal(|ui| {
                    for (id, f) in row {
                        let heart = match f {
                            Fav::Item(it) => {
                                let ok = have_face_models || it.kind() != ovc_mcam::Kind::FaceMask;
                                let (resp, heart) = effect_tile(ui, &mut self.thumbs, it, tile, ok, layer_on(fx, &it.key), true);
                                if resp.clicked() {
                                    if !ok {
                                        self.load_err = Some("face masks need the face models — see Setup".into());
                                    } else if !self.click_effect(fx, &it.key) {
                                        add.push(it.clone());
                                    }
                                }
                                heart
                            }
                            Fav::Pic(p) => {
                                let is_on = on.iter().any(|o| o.same(*p));
                                let (resp, heart) = theme::icon_tile(ui, tile, p.icon(), &p.name(), is_on, true);
                                if resp.clicked() {
                                    if is_on {
                                        self.remove_pic(fx, *p, ctx);
                                    } else {
                                        self.pic_on(fx, *p, ctx);
                                    }
                                }
                                heart
                            }
                        };
                        if heart {
                            self.lib.toggle_favorite(id);
                        }
                    }
                });
            }
        });
    }
}
