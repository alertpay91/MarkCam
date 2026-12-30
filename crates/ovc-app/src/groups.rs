//! The effect list: categories and pages sorted into tabs (Face, Teaching…). "Edit" lets the
//! user put it all in their own order: drag a row up or down or onto another tab, rename,
//! hide, add tabs. Kept in `library.json` (`library::Organization::layout`).

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use active::PicFx;

/// A tab with its rows: `page:…` (one of `PAGES`), `cat:…` (a category of MarkCam's own, by
/// its original name) or `own:…` (a category the user made).
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub rows: Vec<String>,
}

/// What the user changed.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Empty: MarkCam's own order.
    pub groups: Vec<Group>,
    /// New names of pages.
    pub names: BTreeMap<String, String>,
    pub hidden: BTreeSet<String>,
}

pub struct Page {
    pub id: &'static str,
    pub page: FxPage,
    pub name: &'static str,
    /// Also found by these words.
    words: &'static str,
}

const fn page(id: &'static str, page: FxPage, name: &'static str, words: &'static str) -> Page {
    Page { id, page, name, words }
}

pub const PAGES: [Page; 12] = [
    page("page:words", FxPage::Words, "Learn words", "vocabulary quiz animals body parts food fruit vegetables feelings weather transport school home rooms clothes family jobs actions colors shapes toys numbers flashcards"),
    page("page:opposites", FxPage::Opposites, "Opposites", "big small tall short hot cold day night"),
    page("page:class", FxPage::Class, "Timer, dice, wheel", "clock countdown stopwatch roll spin number random"),
    page("page:rewards", FxPage::Rewards, "Rewards", "stars jar marbles rocket moon hidden picture points prize"),
    page("page:sounds", FxPage::Sounds, "Class sounds", "applause right wrong drum roll bell boing music"),
    page("page:card", FxPage::Card, "End-of-lesson card", "report praise great job goodbye bye"),
    page("page:distortion", FxPage::Distortion, "Distortions", "funny warp big eyes tiny head bulge swirl"),
    page("page:festive", FxPage::Festive, "Christmas & New Year", "santa snow fireworks holiday"),
    page("page:weather", FxPage::Weather, "Weather", "rain snow storm wind sun fog"),
    page("page:animated", FxPage::Animated, "Animated", "fire matrix confetti hearts bubbles balloons"),
    page("page:look", FxPage::Look, "Looks", "neon electricity comic cartoon style"),
    page("page:filter", FxPage::Filter, "Color filters", "blur vignette black white sepia"),
];

const MINE: &str = "mine";

const DEFAULTS: [(&str, &str, &[&str]); 5] = [
    ("face", "Face", &["cat:Reactions", "cat:Animal masks", "cat:Characters", "cat:Hair and beards", "cat:Fun on the head", "cat:Face fun", "page:distortion"]),
    (
        "teach",
        "Teaching",
        &["page:words", "page:opposites", "page:class", "page:rewards", "page:sounds", "page:card", "cat:With your name", "cat:Classroom", "cat:Letters and numbers"],
    ),
    ("stickers", "Stickers", &["cat:Animals", "cat:Body parts", "cat:Fruit", "cat:Vegetables", "cat:Food", "cat:School things", "cat:Home", "cat:Rooms", "cat:Clothes", "cat:Family and jobs", "cat:Actions", "cat:Colors and shapes", "cat:Things and places", "cat:Hands and stickers", "cat:Animated friends"]),
    ("picture", "Picture", &["page:festive", "page:weather", "page:animated", "cat:Borders", "page:look", "page:filter"]),
    (MINE, "Mine", &["cat:My effects"]),
];

impl Layout {
    /// The tabs with every row of `known` in one of them: what the user never placed (a new
    /// effect pack, a new category) goes where it belongs by default. Rows that don't exist
    /// (any more, or not found yet) are kept.
    pub fn full(&self, known: &[String]) -> Vec<Group> {
        let mut groups = self.groups.clone();
        if groups.is_empty() {
            groups = DEFAULTS.iter().map(|(id, name, rows)| Group { id: id.to_string(), name: name.to_string(), rows: rows.iter().map(|r| r.to_string()).collect() }).collect();
        }
        for k in known {
            if groups.iter().any(|g| g.rows.contains(k)) {
                continue;
            }
            let home = DEFAULTS.iter().find(|d| d.2.contains(&k.as_str()));
            let last = groups.len() - 1;
            let g = groups.iter().position(|g| g.id == home.map_or(MINE, |d| d.0)).unwrap_or(last);
            // After the row it follows in MarkCam's own order, if that is there.
            let before = home.map_or(&[][..], |d| &d.2[..d.2.iter().position(|r| r == k).unwrap_or(0)]);
            let rows = &mut groups[g].rows;
            let at = before.iter().rev().find_map(|b| rows.iter().position(|r| r == b)).map_or(rows.len(), |i| i + 1);
            rows.insert(at, k.clone());
        }
        groups
    }

    pub fn page_name(&self, p: &Page) -> String {
        self.names.get(p.id).cloned().unwrap_or_else(|| p.name.into())
    }
}

/// Put a row into a tab, in front of `before` (or at the end).
fn place(groups: &mut [Group], row: &str, group: &str, before: Option<&str>) {
    if !groups.iter().any(|g| g.id == group) {
        return;
    }
    for g in groups.iter_mut() {
        g.rows.retain(|r| r != row);
    }
    if let Some(g) = groups.iter_mut().find(|g| g.id == group) {
        let at = before.and_then(|b| g.rows.iter().position(|r| r == b)).unwrap_or(g.rows.len());
        g.rows.insert(at, row.to_string());
    }
}

/// Take a tab away; its rows join the one next to it.
fn delete_group(groups: &mut Vec<Group>, id: &str) {
    if let Some(i) = groups.iter().position(|g| g.id == id).filter(|_| groups.len() > 1) {
        let g = groups.remove(i);
        groups[i.saturating_sub(1)].rows.extend(g.rows);
    }
}

fn add_group(groups: &mut Vec<Group>) -> String {
    let id = (1..).map(|n| format!("g{n}")).find(|id| !groups.iter().any(|g| g.id == *id)).unwrap_or_default();
    groups.push(Group { id: id.clone(), name: "New tab".into(), rows: Vec::new() });
    id
}

struct Row {
    id: String,
    name: String,
    count: usize,
    on: usize,
    page: Option<FxPage>,
}

enum Edit {
    /// To this place among the rows shown in the open tab.
    Place(String, usize),
    /// To the end of another tab.
    To(String, String),
    Hide(String, bool),
    RenameRow(String, String),
    StepGroup(isize),
    RenameGroup(String),
    DeleteGroup,
    AddGroup,
    Reset,
}

/// How many effects are on a page, and how many of them are on the picture.
pub fn page_counts(p: FxPage, fx: &Fx) -> (usize, usize) {
    let anims = |f: &dyn Fn(AnimKind) -> bool| (AnimKind::ALL.iter().filter(|k| f(**k)).count(), fx.anims.iter().filter(|a| f(a.kind) && fx.word_anim != Some(a.kind)).count());
    match p {
        FxPage::Words => (words::TOPICS.iter().map(|t| t.1.len()).sum(), fx.word_on as usize),
        FxPage::Class => (3, fx.tools.timer.is_some() as usize + fx.tools.dice.is_some() as usize + fx.tools.wheel.on as usize),
        FxPage::Rewards => (rewards::Kind::ALL.len(), fx.tools.stars_on as usize),
        FxPage::Sounds => (sounds::Sound::ALL.len(), 0),
        FxPage::Card => (1, fx.tools.card.shown.is_some() as usize),
        FxPage::Opposites => (OPPOSITES.len(), fx.opposite.is_some() as usize),
        FxPage::Festive => anims(&|k| k.is_festive()),
        FxPage::Weather => anims(&|k| k.is_weather()),
        FxPage::Animated => anims(&|k| !k.is_weather() && !k.is_festive()),
        FxPage::Distortion => (WarpKind::ALL.len() - 1, (fx.warp.kind != WarpKind::None) as usize),
        FxPage::Look => (Look::ALL.len() - 1, (fx.look != Look::None) as usize),
        FxPage::Filter => (Filter::ALL.len() - 1, (fx.filter != Filter::None) as usize + (fx.vignette_amount > 0.0) as usize + fx.blur_on as usize),
    }
}

impl Studio {
    /// Everything that can be in the list.
    fn list_rows(&mut self, fx: &Fx) -> Vec<Row> {
        let on: Vec<String> = fx.overlays.iter().filter(|o| o.on).filter_map(|o| self.lib.category_of_key(o.thumb_key.as_deref()?)).collect();
        let cats = self.lib.categories().to_vec();
        let mut v: Vec<Row> = PAGES
            .iter()
            .map(|p| {
                let (count, on) = page_counts(p.page, fx);
                Row { id: p.id.into(), name: self.lib.layout().page_name(p), count, on, page: Some(p.page) }
            })
            .collect();
        for (name, count) in cats {
            let id = self.lib.row_id(&name);
            // Your own can be empty; one of MarkCam's with nothing left in it is gone.
            if count > 0 || id.starts_with("own:") {
                let on = on.iter().filter(|o| **o == name).count();
                v.push(Row { id, name, count, on, page: None });
            }
        }
        let mine = self.lib.row_id(library::MY_EFFECTS);
        if !v.iter().any(|r| r.id == mine) {
            v.push(Row { id: mine, name: library::MY_EFFECTS.into(), count: 0, on: 0, page: None });
        }
        v
    }

    fn open_row(&mut self, r: &Row) {
        match r.page {
            Some(p) => self.fx_page = Some(p),
            None => self.category = Some(r.name.clone()),
        }
    }

    /// The tabs and the rows of the open one.
    pub fn groups_ui(&mut self, ui: &mut egui::Ui, fx: &Fx, cat_action: &mut Option<CatAction>) {
        let rows = self.list_rows(fx);
        let known: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
        // A category made with "+ Category" goes into the tab that was open.
        if let Some(g) = self.new_in.clone() {
            if let Some(r) = known.iter().find(|k| k.starts_with("own:") && !self.lib.layout().full(&[]).iter().any(|g| g.rows.contains(k))).cloned() {
                self.new_in = None;
                self.lib.edit_layout(&known, |l| place(&mut l.groups, &r, &g, None));
            } else if self.cat_dialog.is_none() {
                self.new_in = None;
            }
        }
        let groups = self.lib.layout().full(&known);
        let cur = groups.iter().position(|g| g.id == self.fx_group).unwrap_or(0);
        self.fx_group = groups[cur].id.clone();
        let edit = self.edit_list;
        let mut act: Option<Edit> = None;

        // The tabs.
        let mut tabs: Vec<(String, egui::Rect)> = Vec::new();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        ui.horizontal_wrapped(|ui| {
            for g in &groups {
                let r = ui.add(egui::Button::new(egui::RichText::new(&g.name).size(15.0)).min_size(egui::vec2(0.0, 30.0)).fill(if g.id == self.fx_group { theme::accent_dim() } else { egui::Color32::TRANSPARENT }));
                if self.row_dragged && g.id != self.fx_group && pointer.is_some_and(|p| r.rect.contains(p)) {
                    ui.painter().rect_stroke(r.rect, 6.0, egui::Stroke::new(2.0_f32, theme::accent()));
                }
                if r.clicked() {
                    self.fx_group = g.id.clone();
                }
                tabs.push((g.id.clone(), r.rect));
            }
            if edit && ui.button("+ Tab").clicked() {
                act = Some(Edit::AddGroup);
            }
        });
        ui.add_space(2.0);
        if edit {
            ui.horizontal(|ui| {
                // The name of the open tab.
                if self.tab_name.as_ref().is_none_or(|t| t.0 != groups[cur].id) {
                    self.tab_name = Some((groups[cur].id.clone(), groups[cur].name.clone()));
                }
                if let Some((_, name)) = &mut self.tab_name {
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(120.0).char_limit(20)).on_hover_text("The name of this tab");
                    if r.changed() && !name.trim().is_empty() {
                        act = Some(Edit::RenameGroup(name.trim().to_string()));
                    }
                }
                if ui.add_enabled(cur > 0, egui::Button::new("‹")).on_hover_text("Move the tab to the left").clicked() {
                    act = Some(Edit::StepGroup(-1));
                }
                if ui.add_enabled(cur + 1 < groups.len(), egui::Button::new("›")).on_hover_text("Move the tab to the right").clicked() {
                    act = Some(Edit::StepGroup(1));
                }
                if ui.add_enabled(groups.len() > 1, egui::Button::new("Delete tab")).on_hover_text("What is in it moves to the tab next to it").clicked() {
                    act = Some(Edit::DeleteGroup);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Done").strong()).fill(theme::accent_dim())).clicked() {
                        self.edit_list = false;
                        self.row_name = None;
                    }
                });
            });
            ui.label(egui::RichText::new("Drag a row up or down, or onto another tab.").small().color(theme::text_dim()));
        }
        let hidden = self.lib.layout().hidden.clone();
        let shown: Vec<&Row> = groups[cur].rows.iter().filter_map(|id| rows.iter().find(|r| r.id == *id)).filter(|r| edit || !hidden.contains(&r.id)).collect();
        let mut dragged = false;
        egui::ScrollArea::vertical().id_salt(("effects-home", &groups[cur].id)).auto_shrink([false, false]).drag_to_scroll(!edit).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let top = ui.cursor().min.y;
            for (i, row) in shown.iter().enumerate() {
                if !edit {
                    let r = theme::list_row(ui, &row.name, row.count, row.on);
                    if r.clicked() {
                        self.open_row(row);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Edit the list").clicked() {
                            self.edit_list = true;
                            ui.close_menu();
                        }
                    });
                    continue;
                }
                let h = 32.0;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
                let off = hidden.contains(&row.id);
                let naming = self.row_name.as_ref().is_some_and(|n| n.0 == row.id);
                let handle = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x - 112.0, rect.max.y));
                if !naming {
                    let grip = ui.interact(handle, egui::Id::new(("effect-row", &row.id)), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
                    let over = grip.interact_pointer_pos().and_then(|p| tabs.iter().find(|t| t.1.contains(p)));
                    if grip.dragged() {
                        dragged = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if let Some(p) = grip.interact_pointer_pos().filter(|_| over.is_none()) {
                            let t = ((p.y - top) / h).floor().clamp(0.0, (shown.len() - 1) as f32) as usize;
                            if t != i {
                                act = Some(Edit::Place(row.id.clone(), t));
                            }
                        }
                    }
                    if grip.drag_stopped() {
                        if let Some((g, _)) = over.filter(|t| t.0 != groups[cur].id) {
                            act = Some(Edit::To(row.id.clone(), g.clone()));
                        }
                    }
                    let p = ui.painter();
                    if grip.dragged() || grip.hovered() {
                        p.rect_filled(rect, 6.0, if grip.dragged() { theme::accent_dim() } else { theme::card_hover() });
                    }
                    for dy in [-4.0, 0.0, 4.0] {
                        p.hline(rect.min.x + 9.0..=rect.min.x + 21.0, rect.center().y + dy, egui::Stroke::new(1.5_f32, theme::text_dim()));
                    }
                    let name = theme::one_line(ui, &row.name, 14.0, handle.width() - 36.0, if off { theme::text_dim() } else { theme::text() });
                    ui.painter().galley(egui::pos2(rect.min.x + 32.0, rect.center().y - name.size().y / 2.0), name, theme::text());
                }
                let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("effect-row-buttons", &row.id)).max_rect(rect.shrink2(egui::vec2(2.0, 3.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                c.spacing_mut().item_spacing.x = 4.0;
                if naming {
                    let mut done = c.button("OK").clicked();
                    if let Some((id, name)) = &mut self.row_name {
                        let r = c.add(egui::TextEdit::singleline(name).desired_width(c.available_width()).char_limit(40));
                        if !r.has_focus() && !r.lost_focus() && !done {
                            r.request_focus();
                        }
                        done |= r.lost_focus();
                        if done {
                            act = Some(Edit::RenameRow(id.clone(), name.trim().to_string()));
                        }
                    }
                    if done {
                        self.row_name = None;
                    }
                    continue;
                }
                if off {
                    if c.button("Show").on_hover_text("Back into the list").clicked() {
                        act = Some(Edit::Hide(row.id.clone(), false));
                    }
                    continue;
                }
                c.menu_button("•••", |ui| {
                    if i > 0 && ui.button("To the top").clicked() {
                        act = Some(Edit::Place(row.id.clone(), 0));
                        ui.close_menu();
                    }
                    if groups.len() > 1 {
                        ui.menu_button("Move to tab", |ui| {
                            for g in groups.iter().filter(|g| g.id != groups[cur].id) {
                                if ui.button(&g.name).clicked() {
                                    act = Some(Edit::To(row.id.clone(), g.id.clone()));
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                    if row.name != library::MY_EFFECTS && ui.button("Rename").clicked() {
                        self.row_name = Some((row.id.clone(), row.name.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Hide").on_hover_text("Leave it out of the list. It stays here, under Edit.").clicked() {
                        act = Some(Edit::Hide(row.id.clone(), true));
                        ui.close_menu();
                    }
                    if row.id.starts_with("own:") && ui.button("Delete (effects go back)").clicked() {
                        *cat_action = Some(CatAction::Delete(row.name.clone()));
                        ui.close_menu();
                    }
                });
                if c.add_enabled(i + 1 < shown.len(), egui::Button::new("⏷")).on_hover_text("Down").clicked() {
                    act = Some(Edit::Place(row.id.clone(), i + 1));
                }
                if c.add_enabled(i > 0, egui::Button::new("⏶")).on_hover_text("Up").clicked() {
                    act = Some(Edit::Place(row.id.clone(), i - 1));
                }
            }
            ui.add_space(6.0);
            if shown.is_empty() {
                ui.label(egui::RichText::new(if edit { "Nothing in this tab yet. Drag rows from the other tabs onto it." } else { "Nothing in this tab yet." }).color(theme::text_dim()));
                ui.add_space(6.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if edit {
                    if ui.button("+ Category").on_hover_text("Your own category. Then right-click an effect to move it in.").clicked() {
                        self.new_in = Some(groups[cur].id.clone());
                        *cat_action = Some(CatAction::New(None));
                    }
                    if ui.button("Back to MarkCam's order").on_hover_text("The original tabs, order and page names. Your categories and favorites stay.").clicked() {
                        act = Some(Edit::Reset);
                    }
                } else if ui.button("Edit the list").on_hover_text("Your own order, names and tabs").clicked() {
                    self.edit_list = true;
                }
                let deleted = self.lib.deleted_count();
                if deleted > 0 && ui.button(format!("Restore deleted effects ({deleted})")).on_hover_text("Bring back built-in effects and categories you deleted, and their original names").clicked() {
                    *cat_action = Some(CatAction::Restore);
                }
            });
        });
        self.row_dragged = dragged;

        let Some(act) = act else { return };
        let gid = groups[cur].id.clone();
        let mut open = None;
        match act {
            Edit::Place(row, t) => {
                // Among the rows that are shown; the others keep their places.
                let before = shown.iter().filter(|r| r.id != row).nth(t).map(|r| r.id.clone());
                self.lib.edit_layout(&known, |l| place(&mut l.groups, &row, &gid, before.as_deref()));
            }
            Edit::To(row, g) => self.lib.edit_layout(&known, |l| place(&mut l.groups, &row, &g, None)),
            Edit::Hide(row, hide) => self.lib.edit_layout(&known, |l| {
                if hide {
                    l.hidden.insert(row);
                } else {
                    l.hidden.remove(&row);
                }
            }),
            Edit::RenameRow(row, name) => {
                if let Some(p) = PAGES.iter().find(|p| p.id == row) {
                    self.lib.edit_layout(&known, |l| {
                        l.names.remove(p.id);
                        if !name.is_empty() && name != p.name {
                            l.names.insert(p.id.into(), name);
                        }
                    });
                } else if let Some(old) = rows.iter().find(|r| r.id == row).map(|r| r.name.clone()).filter(|_| !name.is_empty()) {
                    if !self.lib.rename_category(&old, &name) {
                        self.load_err = Some(format!("there is already a category called “{name}”"));
                    }
                }
            }
            Edit::StepGroup(by) => self.lib.edit_layout(&known, |l| {
                let to = cur as isize + by;
                if to >= 0 && (to as usize) < l.groups.len() {
                    l.groups.swap(cur, to as usize);
                }
            }),
            Edit::RenameGroup(name) => self.lib.edit_layout(&known, |l| l.groups[cur].name = name),
            Edit::DeleteGroup => {
                open = groups.get(if cur > 0 { cur - 1 } else { 1 }).map(|g| g.id.clone());
                self.lib.edit_layout(&known, |l| delete_group(&mut l.groups, &gid));
            }
            Edit::AddGroup => self.lib.edit_layout(&known, |l| open = Some(add_group(&mut l.groups))),
            Edit::Reset => {
                self.tab_name = None;
                self.lib.edit_layout(&known, |l| *l = Layout::default());
            }
        }
        if let Some(g) = open {
            self.fx_group = g;
        }
    }

    /// Search results that aren't effect files: pages, weather, looks, distortions…
    pub fn search_pics(&self, query: &str) -> (Vec<(String, FxPage)>, Vec<PicFx>) {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let hit = |s: &str| {
            let s = s.to_lowercase();
            words.iter().all(|w| s.contains(w.as_str()))
        };
        let pages = PAGES.iter().map(|p| (self.lib.layout().page_name(p), p)).filter(|(n, p)| hit(&format!("{n} {} {}", p.name, p.words))).map(|(n, p)| (n, p.page)).collect();
        (pages, PicFx::all().filter(|p| hit(&p.name())).collect())
    }

    pub fn sounds_ui(&mut self, ui: &mut egui::Ui) {
        let gap = ui.spacing().item_spacing.x;
        let w = (ui.available_width() - gap) / 2.0;
        for pair in sounds::Sound::ALL.chunks(2) {
            ui.horizontal(|ui| {
                for s in pair {
                    if ui.add_sized([w, 40.0], egui::Button::new(egui::RichText::new(s.name()).strong().size(15.0))).clicked() {
                        sounds::play(*s);
                    }
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut g = audio::Controls::get(&self.audio_ctl.sfx_gain);
            if ui.add(egui::Slider::new(&mut g, 0.0..=1.0).show_value(false).text("Volume")).changed() {
                audio::Controls::set(&self.audio_ctl.sfx_gain, g);
            }
            if ui.button("Stop").clicked() {
                sounds::stop();
            }
        });
        ui.add_space(6.0);
        let heard = self.audio_route && self.cable.is_some();
        ui.label(if heard {
            "The class hears these when MarkCam Microphone is the microphone in your class app. You hear them in your headphones."
        } else {
            "Now only you hear these. For the class to hear them, turn on MarkCam Microphone and choose it in your class app."
        });
        if !heard && ui.button("Open Audio").clicked() {
            self.tab = Tab::Audio;
        }
    }

    pub fn card_ui(&mut self, ui: &mut egui::Ui, fx: &mut Fx) {
        let (stars, goal) = (fx.tools.stars, fx.tools.goal);
        let card = &mut fx.tools.card;
        card.teacher = self.my_name.clone();
        let on = card.shown.is_some();
        let b = egui::Button::new(egui::RichText::new(if on { "Hide the card" } else { "Show the card" }).strong().size(15.0)).fill(theme::accent_dim());
        if ui.add_sized([ui.available_width(), 38.0], b).clicked() {
            card.shown = if on { None } else { Some(std::time::Instant::now()) };
        }
        ui.add_space(4.0);
        ui.label("Student's name (not saved)");
        ui.add(egui::TextEdit::singleline(&mut card.student).hint_text("Emma").desired_width(f32::INFINITY).char_limit(30));
        ui.add_space(4.0);
        ui.label(format!("What went well (up to {})", card::LINES));
        let used = card.ticked.len() + !card.note.trim().is_empty() as usize;
        ui.horizontal_wrapped(|ui| {
            for p in card::PRAISE {
                let ticked = card.ticked.contains(&p);
                if ui.add_enabled(ticked || used < card::LINES, egui::SelectableLabel::new(ticked, p)).clicked() {
                    if ticked {
                        card.ticked.retain(|t| *t != p);
                    } else {
                        card.ticked.push(p);
                    }
                }
            }
        });
        ui.add_space(4.0);
        ui.add_enabled(used < card::LINES || !card.note.is_empty(), egui::TextEdit::singleline(&mut card.note).hint_text("Something of your own").desired_width(f32::INFINITY).char_limit(36));
        ui.add_space(4.0);
        ui.checkbox(&mut card.with_stars, if stars > 0 { format!("With the rewards: {stars} of {goal} stars") } else { "With the rewards, once you give some".into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<String> {
        PAGES.iter().map(|p| p.id.to_string()).chain(["cat:Reactions", "cat:Animals", "cat:My effects", "own:Lesson 1", "cat:Something new"].map(String::from)).collect()
    }
    fn rows<'a>(g: &'a [Group], id: &str) -> &'a [String] {
        &g.iter().find(|g| g.id == id).unwrap().rows
    }

    #[test]
    fn everything_has_one_place() {
        let g = Layout::default().full(&known());
        for k in known() {
            assert_eq!(g.iter().flat_map(|g| &g.rows).filter(|r| **r == k).count(), 1, "{k}");
        }
        assert_eq!(rows(&g, "mine"), ["cat:My effects", "own:Lesson 1", "cat:Something new"]);
        for p in &PAGES {
            assert!(DEFAULTS.iter().any(|d| d.2.contains(&p.id)), "{} has no default tab", p.id);
        }
    }

    #[test]
    fn your_order_stays_and_new_things_join() {
        let mut l = Layout::default();
        l.groups = l.full(&known());
        place(&mut l.groups, "cat:Animals", "face", Some("cat:Reactions"));
        assert_eq!(rows(&l.groups, "face")[..2], ["cat:Animals", "cat:Reactions"]);
        place(&mut l.groups, "cat:Animals", "no such tab", None);
        assert_eq!(rows(&l.groups, "face")[0], "cat:Animals");
        // A page from a newer version: next to its neighbour, wherever that one is now.
        for g in &mut l.groups {
            g.rows.retain(|r| r != "page:rewards");
        }
        let g = l.full(&known());
        let t = rows(&g, "teach");
        assert_eq!(t.iter().position(|r| r == "page:rewards"), t.iter().position(|r| r == "page:class").map(|i| i + 1));
        // Tabs come and go, nothing gets lost.
        let id = add_group(&mut l.groups);
        place(&mut l.groups, "page:words", &id, None);
        assert_eq!(rows(&l.groups, &id), ["page:words"]);
        for g in l.groups.clone() {
            delete_group(&mut l.groups, &g.id);
        }
        assert_eq!(l.groups.len(), 1);
        let g = l.full(&known());
        assert!(known().iter().all(|k| g[0].rows.iter().filter(|r| *r == k).count() == 1));
    }
}
