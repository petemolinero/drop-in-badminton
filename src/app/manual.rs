//! Changes outside the normal rotation: a player moved by hand (onto a court,
//! off one, or swapped) or a wait changed. A leader says who's making each
//! one, and tonight's log lists them.

use super::*;

/// A change waiting for a leader to say who's making it.
pub(super) struct ManualRequest {
    pub what: String,
    pub change: Manual,
}

#[derive(Clone, Copy)]
pub(super) enum Manual {
    Move(PlayerId, Target),
    Wait(PlayerId, i64),
}

/// "Court 2", "Next on Court 2" (as the Up next groups are titled).
fn place(spot: Spot) -> String {
    match spot {
        Spot::Court(c, _) => format!("Court {}", c + 1),
        Spot::Deck(g, _) => format!("Next on Court {}", g + 1),
    }
}

fn same_group(a: Spot, b: Spot) -> bool {
    match (a, b) {
        (Spot::Court(x, _), Spot::Court(y, _)) | (Spot::Deck(x, _), Spot::Deck(y, _)) => x == y,
        _ => false,
    }
}

impl DropInApp {
    /// What moving `id` to `target` amounts to, or `None` when it stays inside
    /// the normal rotation: nothing moves, or players only change places within
    /// a group (the teams change, not who plays).
    pub(super) fn describe_move(&self, id: PlayerId, target: Target) -> Option<String> {
        let s = &self.state;
        let name = s.name(id);
        let from = s.session.locate(id);
        match target {
            Target::Pool => from.map(|f| format!("{name} taken off {} and sent to waiting", place(f))),
            Target::Slot(to) => {
                if from.is_some_and(|f| same_group(f, to)) {
                    return None;
                }
                let occupant = s.session.slot(to).filter(|q| *q != id);
                let source = if s.session.present.contains_key(&id) { "waiting" } else { "the roster" };
                Some(match (from, occupant) {
                    (Some(f), Some(q)) => format!("{name} ({}) swapped with {} ({})", place(f), s.name(q), place(to)),
                    (Some(f), None) => format!("{name} moved from {} to {}", place(f), place(to)),
                    (None, Some(q)) => format!("{name} put on {} from {source}; {} sent to waiting", place(to), s.name(q)),
                    (None, None) => format!("{name} put on {} from {source}", place(to)),
                })
            }
        }
    }

    /// Ask which leader is making a change before making it.
    pub(super) fn ask_leader(&mut self, what: String, change: Manual) {
        self.manual = Some(ManualRequest { what, change });
    }

    fn apply_manual(&mut self, ctx: &egui::Context, req: ManualRequest, by: String) {
        let what = req.what;
        let note = if by.is_empty() { what.clone() } else { format!("{what} ({by})") };
        self.act(ctx, note, move |s| {
            let now = s.now();
            match req.change {
                Manual::Move(id, target) => s.move_player(id, target, now),
                Manual::Wait(id, ms) => s.set_wait(id, ms, now),
            }
            s.session.changes.push(ManualChange { at_ms: now, by, what });
        });
    }

    /// "Who's making this change?": a button for each leader.
    pub(super) fn leader_dialog_ui(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(req) = self.manual.take() else { return };
        let mut leaders: Vec<String> = self
            .state
            .players
            .values()
            .filter(|p| p.leader && !p.name.trim().is_empty())
            .map(|p| p.name.clone())
            .collect();
        leaders.sort_by_key(|n| n.to_lowercase());
        let mut chosen: Option<String> = None;
        let mut cancel = false;
        let modal = Modal::new(unique("leader"))
            .frame(Self::dialog_frame(pal))
            .backdrop_color(pal.scrim)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new("Who's making this change?").font(semibold(20.0)));
                ui.add_space(2.0);
                ui.label(
                    RichText::new("It's outside the normal rotation, so it's added to tonight's log.")
                        .font(regular(14.0))
                        .color(pal.fg2),
                );
                ui.add_space(12.0);
                Frame::NONE.fill(pal.bg2).corner_radius(6).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::ARROW_SWAP).font(icon_font(18.0)).color(pal.brand_fg));
                        ui.add(egui::Label::new(RichText::new(&req.what).font(regular(16.0)).color(pal.fg1)).wrap());
                    });
                });
                ui.add_space(16.0);
                if leaders.is_empty() {
                    ui.label(
                        RichText::new("No one is a leader yet. Turn on Leader for the people who run the night, in Players.")
                            .font(regular(14.0))
                            .color(pal.fg2),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        for name in &leaders {
                            if widgets::button(ui, pal, ButtonKind::Secondary, Some(icon::PERSON_STAR), name, 40.0).clicked() {
                                chosen = Some(name.clone());
                            }
                        }
                    });
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    cancel = true;
                }
                ui.add_space(20.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if leaders.is_empty() && widgets::button(ui, pal, ButtonKind::Primary, None, "Make the change", 34.0).clicked() {
                        chosen = Some(String::new());
                    }
                    if widgets::button(ui, pal, ButtonKind::Secondary, None, "Cancel", 34.0).clicked() {
                        cancel = true;
                    }
                });
            });
        match chosen {
            Some(by) => self.apply_manual(ctx, req, by),
            None if cancel || modal.should_close() => {}
            None => self.manual = Some(req),
        }
    }

    /// Tonight's log of changes made outside the normal rotation, newest first.
    pub(super) fn log_dialog(&mut self, ctx: &egui::Context, pal: &Palette) {
        if !self.log_open {
            return;
        }
        let screen = ctx.content_rect();
        let size = vec2((screen.width() - 160.0).min(620.0), (screen.height() - 240.0).clamp(320.0, 600.0));
        let changes = &self.state.session.changes;
        let mut close = false;
        let modal = Modal::new(unique("log")).frame(Self::dialog_frame(pal)).backdrop_color(pal.scrim).show(ctx, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            let count = match changes.len() {
                0 => None,
                1 => Some("1 change tonight".to_owned()),
                n => Some(format!("{n} changes tonight")),
            };
            if Self::dialog_title(ui, pal, "Log", count) {
                close = true;
            }
            ui.label(
                RichText::new("Changes made outside the normal rotation, and the leader who made each one.")
                    .font(regular(14.0))
                    .color(pal.fg2),
            );
            ui.add_space(12.0);
            if changes.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(icon::ARROW_SWAP).font(icon_font(48.0)).color(pal.fg3));
                    ui.add_space(6.0);
                    ui.label(RichText::new("No changes yet tonight").font(semibold(17.0)));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Moving a player by hand or changing a wait asks which leader is making the change, then lists it here.")
                            .font(regular(14.0))
                            .color(pal.fg3),
                    );
                });
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, c) in changes.iter().rev().enumerate() {
                    if i > 0 {
                        ui.add_space(6.0);
                        let y = ui.cursor().top();
                        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, pal.stroke2));
                        ui.add_space(7.0);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(fmt_date(c.at_ms, "%-I:%M %p")).font(semibold(14.0)).color(pal.fg3));
                        ui.add_space(8.0);
                        ui.label(RichText::new(icon::PERSON_STAR).font(icon_font(15.0)).color(pal.brand_fg));
                        let by = if c.by.is_empty() { "No leader" } else { c.by.as_str() };
                        ui.label(RichText::new(by).font(semibold(14.0)).color(pal.brand_fg));
                    });
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(RichText::new(&c.what).font(regular(16.0)).color(pal.fg1)).wrap());
                }
            });
        });
        if close || modal.should_close() {
            self.log_open = false;
        }
    }
}
