//! Drawing: the page rendered a band at a time, and what the panel shows
//! composed from it, with the bar, the titles and what slides or fades
//! over the page.

use super::*;

impl App {
    /// What the status bar shows, its clock reading `clock`: the battery,
    /// the network joined, the data partition's lock, the slot the system
    /// runs from, and the battery's temperature.
    pub fn bar<'a>(&self, clock: &'a str, info: &DeviceInfo) -> Bar<'a> {
        let battery = info.battery.as_ref();
        Bar {
            clock,
            battery: battery.map(|b| (b.level, b.charging().then_some(if b.quick { Bolt::Quick } else { Bolt::Charging }))),
            wlan: self.wlan_mark(),
            data: match self.state.data {
                Data::Erased => None,
                Data::Open => Some(true),
                Data::Closed | Data::Opening | Data::Failed(_) | Data::Locked { .. } => Some(false),
            },
            slot: info.slot.map(Slot::letter),
            temp: battery.and_then(|b| b.temp),
        }
    }

    /// Render the current page if what it shows has changed: the rows of
    /// it on screen, the rest as they come into view; or, where only some
    /// rows changed, those rows.
    pub fn frame(&mut self, f: &Fonts, info: &DeviceInfo) -> &Frame {
        self.update_wallpaper_blur();
        let w = self.pane_w();
        self.render(f, info, w)
    }

    /// [`App::frame`], drawing of a page rendered anew only its columns
    /// from the left edge to `wide`.
    fn render(&mut self, f: &Fonts, info: &DeviceInfo, wide: u32) -> &Frame {
        let w = self.pane_w();
        let hide_root_back = self.split_active() && self.stack.len() <= 2;
        if self.frame.is_some() && !self.stale.is_empty() {
            let t = self.theme();
            let screen = self.screen();
            for rows in std::mem::take(&mut self.stale) {
                let band = Band { rows, cols: (0, self.cols) };
                let cx = Ctx { t: &t, f, info, state: &self.state, term: self.term.as_ref(), band: Some(band) };
                let fresh = pages::render(screen, &cx);
                let mut canvas = self.frame.take().expect("checked above").canvas;
                if canvas.h != fresh.canvas.h {
                    // The page grew or shrank, as search results do as the
                    // query changes: draw the whole page anew below.
                    self.frame = None;
                    self.layer = None;
                    break;
                }
                canvas.replace(&fresh.canvas);
                let mut frame = Frame { canvas, ..fresh };
                if hide_root_back {
                    frame.back = false;
                }
                self.frame = Some(frame);
            }
        }
        if self.frame.is_none() {
            let t = self.theme();
            let screen = self.screen();
            let first = self.top().1.max(0.0) as u32;
            let band = Band { rows: (first, first + self.h), cols: (0, wide.min(w)) };
            let cx = Ctx { t: &t, f, info, state: &self.state, term: self.term.as_ref(), band: Some(band) };
            let mut frame = pages::render(screen, &cx);
            if hide_root_back {
                frame.back = false;
            }
            // A page drawn in part across holds its rows whole, the columns
            // of them drawn on as they are needed.
            self.cols = frame.canvas.cols().end;
            if self.cols < w {
                let mut whole = Canvas::unfilled(w, frame.canvas.h, frame.canvas.held());
                whole.replace(&frame.canvas);
                frame.canvas = whole;
            }
            self.height = frame.height(&t);
            self.frame = Some(frame);
            if self.follow_end {
                let max = self.max_scroll();
                self.top_mut().1 = max;
            }
            self.clamp_scroll();
            // A control to bring into view is scrolled to as the keys would
            // reveal it: there at once, or easing there.
            if let Some((action, eased)) = self.bring.take() {
                let frame = self.frame.as_ref().expect("rendered above");
                let row = focus::spots(&t, frame).into_iter().find(|s| s.stop == Stop::Hit(action) && s.group == Group::Page);
                if let Some(row) = row {
                    let target = self.reveal_on(Pane::Detail, &row, self.top().1);
                    match eased {
                        Some(now) => self.seek_to(target, now),
                        None => {
                            self.top_mut().1 = target;
                            self.snap = true;
                        }
                    }
                }
            }
            if std::mem::take(&mut self.snap) {
                let (title, bar) = self.bar_wanted().expect("rendered above");
                self.title.jump(title);
                self.bar.jump(bar);
            }
        }
        // The page the recovery starts on has nothing to go back to, so it
        // shows no way back even where its layout draws one. The file
        // manager keeps its way back to leave it when it is the only page.
        let root = self.stack.len() <= 1 && self.screen() != Screen::Files;
        if root
            && let Some(frame) = self.frame.as_mut()
        {
            frame.back = false;
        }
        self.frame.as_ref().expect("rendered above")
    }

    /// The current page rendered, all of it drawn.
    pub fn whole_frame(&mut self, f: &Fonts, info: &DeviceInfo) -> &Frame {
        let w = self.pane_w();
        let h = self.frame(f, info).canvas.h;
        self.draw_cols(f, info, w);
        self.draw_rows(f, info, 0.0, h as f32);
        self.frame.as_ref().expect("rendered above")
    }

    /// Draw a part of the current page not drawn yet: the rest of the
    /// columns of its rows drawn, then a band of rows below those or else
    /// above them, for a page at rest to have all of it drawn by the time
    /// it scrolls into view; that done, make the About page field's dither,
    /// for that page to open without making it. Whether any is left to do.
    pub fn draw_ahead(&mut self, f: &Fonts, info: &DeviceInfo) -> bool {
        let w = self.pane_w();
        let rise = self.field_rise();
        let Some(frame) = &self.frame else { return false };
        let (held, h) = (frame.canvas.held(), frame.canvas.h);
        if self.cols < w {
            self.draw_cols(f, info, w);
        } else if held.end < h {
            self.draw_rows(f, info, held.end as f32, (held.end + 1) as f32);
        } else if held.start > 0 {
            self.draw_rows(f, info, (held.start - 1) as f32, held.start as f32);
        } else if self.dither.as_ref().is_none_or(|d| !d.matches(w as usize, self.h as usize, rise)) {
            self.dither = Some(glow::Dither::rising(w as usize, self.h as usize, rise));
        }
        self.cols < w
            || self.frame.as_ref().is_some_and(|fr| !fr.canvas.whole())
            || self.dither.as_ref().is_none_or(|d| !d.matches(w as usize, self.h as usize, rise))
    }

    /// Draw the columns of the current page's rows drawn from where they
    /// were drawn to, on to `wide`.
    fn draw_cols(&mut self, f: &Fonts, info: &DeviceInfo, wide: u32) {
        let w = self.pane_w();
        let wide = wide.min(w);
        let Some(frame) = &self.frame else { return };
        if self.cols >= wide {
            return;
        }
        let held = frame.canvas.held();
        let t = self.theme();
        let band = Band { rows: (held.start, held.end), cols: (self.cols, wide) };
        let cx = Ctx { t: &t, f, info, state: &self.state, term: self.term.as_ref(), band: Some(band) };
        let part = pages::render(self.screen(), &cx).canvas;
        self.frame.as_mut().expect("drawn above").canvas.replace(&part);
        self.cols = wide;
        self.layer = None;
    }

    /// Draw the rows `from..to` of the current page it has not drawn yet,
    /// a band at least a quarter of a screen tall at a time; the rows drawn
    /// are drawn across first.
    fn draw_rows(&mut self, f: &Fonts, info: &DeviceInfo, from: f32, to: f32) {
        let Some(frame) = &self.frame else { return };
        let h = frame.canvas.h;
        let (from, to) = ((from.max(0.0) as u32).min(h), (to.max(0.0).ceil() as u32).min(h));
        let held = frame.canvas.held();
        let least = self.h / 4;
        let mut bands = Vec::new();
        if from < held.start {
            bands.push((from.min(held.start.saturating_sub(least)), held.start));
        }
        if to > held.end {
            bands.push((held.end, to.max(held.end + least).min(h)));
        }
        if bands.is_empty() {
            return;
        }
        let w = self.pane_w();
        self.draw_cols(f, info, w);
        let t = self.theme();
        let screen = self.screen();
        for rows in bands {
            let band = Band { rows, cols: (0, w) };
            let cx = Ctx { t: &t, f, info, state: &self.state, term: self.term.as_ref(), band: Some(band) };
            let part = pages::render(screen, &cx).canvas;
            self.frame.as_mut().expect("drawn above").canvas.join(&part);
        }
        self.layer = None;
    }

    pub(super) fn max_scroll(&self) -> f32 {
        (self.height - self.h as f32).max(0.0)
    }

    fn clamp_scroll(&mut self) {
        let max = self.max_scroll();
        let top = self.top_mut();
        top.1 = top.1.clamp(0.0, max);
    }

    /// Draw what the panel shows now: the page, the charging screen over it
    /// while a cable has just gone in, both as dark as the content stands
    /// as the panel goes off or comes up.
    pub fn compose(&mut self, out: &mut Canvas, f: &Fonts, info: &DeviceInfo, clock: &str, now: u64) {
        let charge = self.charging.as_ref().map_or(0.0, |c| c.shown.level(now));
        if charge < 1.0 {
            self.compose_page(out, f, info, clock, now);
        }
        let other_at = std::time::Instant::now();
        if charge > 0.0 {
            self.compose_charging(out, f, info, charge, now);
        }
        let curtain = self.curtain.level(now);
        out.dim(curtain);
        self.compose_prof[5] += other_at.elapsed().as_micros() as u64;
        if charge > 0.0 || curtain < 1.0 || self.split_active() {
            self.wallpaper_force = true;
            self.wallpaper_rows.clear();
            self.wallpaper_cur.clear();
            return;
        }
        let mut cur = std::mem::take(&mut self.wallpaper_cur);
        for row in &mut cur {
            row.0 = row.0.min(out.h);
            row.1 = row.1.min(out.h);
        }
        cur.retain(|&(a, b)| a < b);
        cur.sort_unstable();
        let mut rows: Vec<(u32, u32)> = Vec::new();
        for (a, b) in cur {
            match rows.last_mut() {
                Some((_, end)) if *end >= a => *end = (*end).max(b),
                _ => rows.push((a, b)),
            }
        }
        self.wallpaper_rows = rows;
    }

    /// The charging screen, `level` of the way over the page drawn on `out`.
    fn compose_charging(&mut self, out: &mut Canvas, f: &Fonts, info: &DeviceInfo, level: f32, now: u64) {
        let battery = info.battery.as_ref().expect("a cable went in on a phone whose battery is read");
        let (t, lang) = (self.full_theme(), self.state.lang);
        if !self.charge_art.as_ref().is_some_and(|a| a.shows(lang, battery)) {
            self.charge_art = Some(charge::Art::new(f, &t.m, lang, battery).expect("the screens' face takes the charging screen's weight"));
        }
        let since = self.charging.as_ref().map_or(now, |c| c.since);
        let dither = match &mut self.split {
            Some(sp) => sp
                .charge_dither
                .get_or_insert_with(|| glow::Dither::new(out.w as usize, out.h as usize)),
            None => {
                if self.dither.as_ref().is_none_or(|d| !d.matches(out.w as usize, out.h as usize, 0)) {
                    self.dither = Some(glow::Dither::new(out.w as usize, out.h as usize));
                }
                self.dither.as_mut().expect("inserted above")
            }
        };
        let art = self.charge_art.as_ref().expect("drawn above");
        if level >= 1.0 {
            charge::draw(out, art, &t.m, battery.level, now.saturating_sub(since), dither);
        } else {
            let screen = self.charge_canvas.get_or_insert_with(|| Canvas::new(out.w, out.h));
            charge::draw(screen, art, &t.m, battery.level, now.saturating_sub(since), dither);
            out.lay(screen, 0, 0, level);
        }
    }

    /// The visible part of the page, pulled past an end if it is, its large
    /// title fading as it scrolls, the bar and its title over a scrolled
    /// page, the `<`, the page sliding in or out over or under the page
    /// left, the status bar, any message, and the back cue while a swipe
    /// from an edge is under way. On wide landscape tablets in root view,
    /// composes the navigation sidebar on the left and the detail pane on
    /// the right before overlaying the full-width status bar and toast.
    fn compose_page(&mut self, out: &mut Canvas, f: &Fonts, info: &DeviceInfo, clock: &str, now: u64) {
        if self.toast.as_ref().is_some_and(|m| now >= m.1) {
            self.toast = None;
        }
        if self.split_active() {
            self.morph = None;
            self.compose_sidebar(f, info, now);
            let mut detail = self
                .split
                .as_mut()
                .map(|sp| std::mem::replace(&mut sp.detail_canvas, Canvas::new(0, 0)))
                .expect("split view active");
            self.compose_detail(&mut detail, f, info, now);
            {
                let sp = self.split.as_mut().expect("split view active");
                sp.compose_split(out, &detail, self.corners, now);
                sp.detail_canvas = detail;
            }
            let full_t = self.full_theme();
            self.draw_back_cue(out, &full_t, now);
            widgets::status_bar(out, &full_t, f, &self.bar(clock, info), full_t.pal.status);
            if let Some((text, _)) = &self.toast {
                widgets::toast(out, &full_t, f, text, self.held_below());
            }
            return;
        }
        let wall_at = std::time::Instant::now();
        self.paint_fixed_wallpaper(out);
        self.compose_prof[0] += wall_at.elapsed().as_micros() as u64;
        if self.morph.is_some() {
            let w = self.pane_w();
            let opening = self.turn.as_ref().is_some_and(|t| !t.back);
            self.render(f, info, if opening { 0 } else { w });
            let screen = self.screen();
            let caret_on = match self.frame.as_ref().is_some_and(|fr| fr.caret.is_some()) {
                true => self.caret_up(screen, now),
                false => {
                    self.blink = None;
                    self.caret_shown = false;
                    false
                }
            };
            if let Some(m) = &self.morph {
                if !m.at(now).1 {
                    let morph_at = std::time::Instant::now();
                    self.compose_morph(out, f, info, clock, now, caret_on);
                    self.compose_prof[4] += morph_at.elapsed().as_micros() as u64;
                    return;
                }
                self.morph = None;
                // The morph lands on the page it morphs to; its title has
                // already been drawn by the morph, so no entry reveal runs.
                self.title_screen = Some(self.screen());
                self.title_reveal = None;
                self.title_in = None;
            }
        }
        self.compose_detail(out, f, info, now);
        let top_at = std::time::Instant::now();
        let t = self.theme();
        self.draw_back_cue(out, &t, now);
        widgets::status_bar(out, &t, f, &self.bar(clock, info), t.pal.status);
        if self.toast.is_some() || self.turn.is_some() || self.cue.is_some() || matches!(self.drag, Drag::Edge { .. }) {
            self.mark_all_rows(out.h);
        }
        if let Some((text, _)) = &self.toast {
            widgets::toast(out, &t, f, text, self.held_below());
        }
        self.compose_prof[5] += top_at.elapsed().as_micros() as u64;
    }

    /// The top of what the page showing holds at the bottom of the screen,
    /// its strip or its keyboard, which a message over the page stands
    /// above: on the editor, the keys or the bar over its keyboard too.
    fn held_below(&self) -> Option<f32> {
        let frame = self.frame.as_ref()?;
        let t = self.theme();
        let h = t.m.h as f32;
        if let Some(dock) = &frame.dock {
            return Some(h - dock.canvas.h as f32);
        }
        if self.screen() == Screen::Editor && self.state.editor.as_ref().is_some_and(|ed| ed.under() != Under::Nothing) {
            return Some(self.editor_layout().strip);
        }
        frame.hits.iter().chain(&frame.keyboard_hits).any(|hit| matches!(hit.action, Action::Type(_))).then(|| h - widgets::keyboard_height(&t))
    }

    /// Compose the active content pane onto `out` (width `pane_w()`), including
    /// its scrolling/sliding transitions and edge-swipe back cue.
    fn compose_detail(&mut self, out: &mut Canvas, f: &Fonts, info: &DeviceInfo, now: u64) {
        let detail_at = std::time::Instant::now();
        let (mut p_render, mut p_paint, mut p_slide) = (0u64, 0u64, 0u64);
        let w = self.pane_w();
        // A page opened is drawn from its left edge as it slides in.
        let opening = self.turn.as_ref().is_some_and(|t| !t.back);
        // A wallpaper page is drawn whole at once, so no glyph lands in
        // chunks as it slides in or changes shape while the page settles.
        let wide = if opening && self.state.wallpaper.is_none() { 0 } else { w };
        let at = std::time::Instant::now();
        self.render(f, info, wide);
        p_render += at.elapsed().as_micros() as u64;
        let screen = self.screen();
        let scroll = self.top().1;
        let offset = (scroll + self.overscroll(now)).round();
        let caret_on = match self.frame.as_ref().is_some_and(|fr| fr.caret.is_some()) {
            true => self.caret_up(screen, now),
            false => {
                self.blink = None;
                self.caret_shown = false;
                false
            }
        };
        let t = self.theme();
        if self.frame.as_ref().is_some_and(|fr| fr.hero.is_some()) {
            let look = t.hero.glow;
            if self.glow.as_ref().is_none_or(|g| !std::ptr::eq(g.look(), look)) {
                self.glow = Some(GlowClock::new(look, now));
            }
        }
        if let Some((which, track)) = self.knob.take() {
            self.paint_knob(&t, f, which, track);
        }
        let shown = self.frame.as_ref().expect("rendered above");
        let key = (shown.title.clone(), self.state.dark, shown.buttons().count());
        if self.titles.as_ref().is_none_or(|(k, _, _)| *k != key) {
            let (big, small) = (widgets::big_title(&t, f, &key.0), widgets::small_title(&t, f, &key.0, key.2));
            self.titles = Some((key, Blurs::new(big), Blurs::new(small)));
        }
        if let Some(fold) = self.frame.as_ref().and_then(|fr| fr.fold) {
            let key = (fold.hint, self.state.dark);
            if self.search_words.as_ref().is_none_or(|(k, _)| *k != key) {
                self.search_words = Some((key, widgets::search_words(&t, f, fold.bar, fold.hint)));
            }
        }
        if self.chip.as_ref().is_none_or(|c| c.0 != t.dark) {
            let (art, x, y) = widgets::back_chip(&t);
            self.chip = Some((t.dark, art, x, y));
        }
        let button = self.frame.as_ref().is_some_and(|fr| fr.button.is_some());
        if button && self.button_chip.as_ref().is_none_or(|c| c.0 != t.dark) {
            let (art, x, y) = widgets::button_chip(&t);
            self.button_chip = Some((t.dark, art, x, y));
        }
        let slide = self.slid(now);
        if self.title_screen != Some(screen) {
            self.title_screen = Some(screen);
            let titled = screen != Screen::Home && self.frame.as_ref().is_some_and(|fr| fr.header || fr.hero.is_some());
            self.title_reveal = titled.then_some(now);
            self.title_in = titled.then_some(0.0);
        }
        if let Some(at) = self.title_reveal {
            let p = ((now.saturating_sub(at)) as f32 / TITLE_ENTER_MS as f32).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - p).powi(3);
            if p >= 1.0 {
                self.title_reveal = None;
                self.title_in = None;
            } else {
                self.title_in = Some(eased);
                self.dirty = true;
            }
        }
        if self.frame.as_ref().is_some_and(|fr| fr.hero.is_none()) {
            // What of the page is on screen, drawn if it has not been yet.
            // While it slides in, that is its columns come in, and a
            // quarter of the screen more each frame, so it is drawn across
            // early in the slide; all of it once a row of it is held.
            let wide = match (slide, &self.turn) {
                (Some((at, _, _)), Some(turn)) if !turn.back && self.row_press.is_none() => {
                    (w - at.clamp(0, w as i32) as u32).max(self.cols + w / 4)
                }
                _ => w,
            };
            let at = std::time::Instant::now();
            self.draw_cols(f, info, wide);
            self.draw_rows(f, info, offset, offset + self.h as f32);
            p_render += at.elapsed().as_micros() as u64;
        }
        // The row a finger holds, drawn once more as held down when it
        // starts darkening, and only that row: a finger that moves on
        // before then never waits for it.
        if let (Some(press), None) = (self.row_press.filter(|p| now >= p.rise), &self.row_art) {
            let page = &self.frame.as_ref().expect("rendered above").canvas;
            let (x, y, rw, rh) = row_part(press.rect, page);
            // A row of a page the tap replaced may lie past what the
            // page shown holds: there is nothing of it to draw held.
            if rw > 0 && rh > 0 {
                let pressed = t.pressed();
                let band = Band { rows: (y, y + rh), cols: (x, x + rw) };
                let cx = Ctx { t: &pressed, f, info, state: &self.state, term: self.term.as_ref(), band: Some(band) };
                let down = pages::render(screen, &cx).canvas;
                assert_eq!((down.w, down.h), (page.w, page.h), "a page held down is laid out as it was");
                self.row_art = Some((page.crop(x, y, rw, rh), down.crop(x, y, rw, rh)));
            }
        }
        let view = View {
            scroll,
            offset,
            bar: self.bar.level(now),
            title: self.title.level(now),
            light: self.light(offset),
            caret: caret_on,
            row: self.row_press.map_or(0.0, |p| p.level(now)),
            pressing: self.pressing(),
        };
        let slide_corners = if self.split_active() { 0.0 } else { self.corners };
        match slide {
            Some((at, shift, dim)) => {
                // The page shown is drawn on its own canvas, once for as
                // long as it shows the same, and slid from there with the
                // page left.
                // A page opened shows nothing of itself until its edge comes
                // in from the right: the page left alone shows.
                let back = self.turn.as_ref().expect("sliding").back;
                let wallpaper_on = self.state.wallpaper.is_some();
                if !back && at >= w as i32 {
                    let left = &self.turn.as_ref().expect("sliding").left;
                    let at_slide = std::time::Instant::now();
                    if wallpaper_on {
                        out.slide_over(left, left, at, shift, dim, slide_corners);
                    } else {
                        out.slide(left, left, at, shift, dim, slide_corners);
                    }
                    p_slide += at_slide.elapsed().as_micros() as u64;
                } else {
                    let still = self.frame.as_ref().is_some_and(|fr| fr.hero.is_none());
                    let page = match self.layer.take() {
                        Some((shown, c)) if still && shown == view && c.w == out.w && c.h == out.h => c,
                        kept => {
                            let mut c = kept
                                .map(|(_, c)| c)
                                .filter(|c| c.w == out.w && c.h == out.h)
                                .unwrap_or_else(|| Canvas::new(out.w, out.h));
                            if wallpaper_on {
                                // A wallpaper page draws only its content;
                                // clear the reused layer before drawing it.
                                c.clear(Rgba { r: 0, g: 0, b: 0, a: 0 });
                            }
                            let at = std::time::Instant::now();
                            self.title_overlaid = true;
                            self.paint_page(&mut c, &t, Some((f, info)), &view);
                            self.title_overlaid = false;
                            p_paint += at.elapsed().as_micros() as u64;
                            c
                        }
                    };
                    let turn = self.turn.as_ref().expect("sliding");
                    let (front, behind) = if back { (&turn.left, &page) } else { (&page, &turn.left) };
                    let at_slide = std::time::Instant::now();
                    if wallpaper_on {
                        out.slide_over(front, behind, at, shift, dim, slide_corners);
                    } else {
                        out.slide(front, behind, at, shift, dim, slide_corners);
                    }
                    p_slide += at_slide.elapsed().as_micros() as u64;
                    let (xoff, clip_x) = if back { (-shift as f32, (0, at)) } else { (at as f32, (at, w as i32)) };
                    self.paint_title_overlay(out, &t, scroll, offset, xoff, clip_x);
                    self.layer = Some((view, page));
                }
            }
            None => {
                self.layer = None;
                let at = std::time::Instant::now();
                self.paint_page(out, &t, Some((f, info)), &view);
                p_paint += at.elapsed().as_micros() as u64;
            }
        }
        let total = detail_at.elapsed().as_micros() as u64;
        let other = total.saturating_sub(p_render + p_paint + p_slide);
        self.compose_prof[1] += p_render;
        self.compose_prof[2] += p_paint;
        self.compose_prof[3] += p_slide;
        self.compose_prof[5] += other;
        self.shown = Some(view);
    }

    /// Draw the active or receding edge-swipe back cue along the physical
    /// left or right screen edge.
    fn draw_back_cue(&self, out: &mut Canvas, t: &Theme, now: u64) {
        match self.drag {
            Drag::Edge { start, from_left, armed, x, cy } => {
                let travel = if from_left { x - start } else { start - x };
                widgets::back_cue(out, t, from_left, cy, widgets::back_cue_depth(t, travel), armed);
            }
            _ => {
                if let Some((from_left, cy, s)) = self.cue {
                    widgets::back_cue(out, t, from_left, cy, s.at(now).0.max(0.0), false);
                }
            }
        }
    }

    /// How far the current page's title has revealed itself, from 0 while
    /// its slide is still running to 1 once settled.
    fn title_reveal(&self) -> f32 {
        match self.title_in {
            Some(progress) => 0.08 + 0.92 * progress,
            None => 1.0,
        }
    }

    /// Draw the page shown as `view` has it: all of it but the status bar,
    /// any message and the back cue, which lie over every page. Rows of its
    /// long list come into view are drawn with `fresh`; a page drawn again
    /// as it last showed has them drawn already.
    pub(super) fn paint_page(&mut self, out: &mut Canvas, t: &Theme, fresh: Option<(&Fonts, &DeviceInfo)>, view: &View) {
        let m = t.m;
        let screen = self.screen();
        let rise = self.field_rise();
        let (scroll, offset, pressing) = (view.scroll, view.offset, view.pressing);
        let mut touched: Vec<(u32, u32)> = Vec::new();
        // The light goes over its control, in the part of the screen the
        // control is drawn in, under whatever is laid over that part.
        let shine = |out: &mut Canvas, part: Group| {
            if let Some((g, r, radius, tint)) = view.light
                && g == part
            {
                out.fill_round_rect(r.x, r.y, r.w, r.h, radius, tint);
            }
        };
        let heading_reveal = self.title_reveal();
        let frame = self.frame.as_ref().expect("a page is drawn from its frame");
        let (_, big, small) = self.titles.as_mut().expect("a page's titles are drawn with it");
        // The row a finger holds darkens as part of the page, under what is
        // laid over the page.
        let press_row = |out: &mut Canvas| {
            if let (Some(press), Some((was, is))) = (self.row_press, &self.row_art) {
                let (x, y, _, _) = row_part(press.rect, &frame.canvas);
                out.relay(was, is, x as i32, y as i32 - offset as i32, view.row);
            }
        };

        if let Some(art) = &frame.hero {
            // With a wallpaper the field gives way to it: the picture is
            // painted whole, the cards scroll over it, and the version,
            // author and wordmark keep their fade over the picture itself.
            let wallpaper = self.state.wallpaper.as_ref();
            if wallpaper.is_some() {
                touched.extend(out.overlay_rows(&frame.canvas, offset as i32, offset as i32 + out.h as i32, 0));
                if self.row_press.is_some() || self.row_art.is_some() {
                    touched.push((0, out.h));
                }
                press_row(out);
                touched.push((0, m.dp(410.0).ceil().min(out.h as f32) as u32));
            } else {
                // The field fills the screen and fades as the page scrolls;
                // the cards scroll over it. The version and the author's line
                // fade and shrink away first, then the wordmark.
                let glow = self.glow.as_ref().expect("the About page keeps its field");
                let fade = (1.0 - scroll / m.dp(ABOUT_FIELD_DP)).clamp(0.0, 1.0);
                let top = (widgets::bar_bottom(t) + m.dp(ABOUT_FIELD_DP)) / m.h as f32;
                let mut field = glow::sample(glow, out.w as usize, out.h as usize, FIELD_CELL, top, t.pal.bg, fade);
                if rise > 0 {
                    field.rise(rise, t.pal.bg);
                }
                if self.dither.as_ref().is_none_or(|d| !d.matches(out.w as usize, out.h as usize, rise)) {
                    self.dither = Some(glow::Dither::rising(out.w as usize, out.h as usize, rise));
                }
                let dither = self.dither.as_mut().expect("dither initialized above");
                glow::paint(out, &field, fade, &glow::Layer { canvas: &frame.canvas, runs: &art.runs, offset: offset as isize }, dither);
                press_row(out);
            }
            if !self.title_overlaid {
                let range = m.dp(ABOUT_LOGO_DP) - widgets::bar_bottom(t);
                let v = (scroll / range).clamp(0.0, 1.0);
                let l = ((scroll - range) / m.dp(ABOUT_LOGO_FADE_DP)).clamp(0.0, 1.0);
                if heading_reveal < 1.0 {
                    let (wy, wh) = (art.wordmark.y, art.wordmark.h);
                    let (vy, vh) = (art.version.y, art.version.h);
                    let (ay, ah) = (art.author.y, art.author.h);
                    let (cy, ch) = (art.credit.y, art.credit.h);
                    let top = wy.min(vy).min(ay).min(cy);
                    let bottom = (wy + wh as f32).max(vy + vh as f32).max(ay + ah as f32).max(cy + ch as f32);
                    let clip_y0 = (bottom - heading_reveal * (bottom - top)).floor() as i32;
                    let clip = (0, clip_y0, out.w as i32, out.h as i32);
                    art.version.draw_clipped(out, 0.0, 0.0, t.hero.version, 1.0 - v, clip);
                    art.author.draw_clipped(out, 0.0, 0.0, t.hero.version, 1.0 - v, clip);
                    art.credit.draw_clipped(out, 0.0, 0.0, t.hero.version, 1.0 - v, clip);
                    art.wordmark.draw_clipped(out, 0.0, 0.0, t.hero.version, 1.0 - l, clip);
                } else {
                    art.version.draw_scaled(out, 0.0, 0.0, 1.0 - 0.1 * v, t.hero.version, 1.0 - v);
                    art.author.draw_scaled(out, 0.0, 0.0, 1.0 - 0.1 * v, t.hero.version, 1.0 - v);
                    art.credit.draw_scaled(out, 0.0, 0.0, 1.0 - 0.1 * v, t.hero.version, 1.0 - v);
                    art.wordmark.draw_scaled(out, 0.0, 0.0, 1.0 - 0.1 * l, t.hero.version, 1.0 - l);
                }
            }
        } else {
            // The page rows on screen above a long list's rows, those rows,
            // and the page colour past the ends; every pixel is written
            // once.
            let wallpaper_on = self.state.wallpaper.is_some();
            let h = out.h as f32;
            let span = frame.rows.as_ref().map(|r| ((r.edges[0] - offset).clamp(0.0, h), (r.bottom() - offset).clamp(0.0, h)));
            let (list_top, list_end) = span.unwrap_or((h, h));
            let first = (-offset).clamp(0.0, h) as usize;
            let last = (frame.canvas.h as f32 - offset).clamp(first as f32, list_top) as usize;
            if first < last {
                let from = offset as i32 + first as i32;
                if wallpaper_on {
                    touched.extend(out.overlay_rows(&frame.canvas, from, from + (last - first) as i32, first as i32));
                } else {
                    out.put_rows(&frame.canvas, from, from + (last - first) as i32, first as i32);
                }
            }
            if !wallpaper_on {
                out.fill_rect(0.0, 0.0, out.w as f32, first as f32, frame.bg);
                out.fill_rect(0.0, last as f32, out.w as f32, list_top - last as f32, frame.bg);
                let below = list_end.max(last as f32);
                out.fill_rect(0.0, below, out.w as f32, h - below, frame.bg);
            }
            if let Some(rows) = &frame.rows {
                // A long list's rows on screen, each drawn when it first
                // shows. Those more than half a screen away are let go, and
                // their canvases drawn over again for the rows coming in, as
                // a list view recycles its rows.
                let near = rows.within(offset - h * NEAR_SCREENS, offset + h * (1.0 + NEAR_SCREENS));
                self.spare.extend(self.drawn.extract_if(.., |(i, _)| !near.contains(i)).map(|(_, c)| c));
                for i in rows.within(offset, offset + h) {
                    let k = match self.drawn.iter().position(|(j, _)| *j == i) {
                        Some(k) => k,
                        None => {
                            let (f, info) = fresh.expect("a page drawn again as it last showed has its rows in view drawn");
                            let mut c = self.spare.pop().unwrap_or_else(|| Canvas::new(out.w, 0));
                            c.resize((rows.edges[i + 1] - rows.edges[i]) as u32);
                            let cx = Ctx { t, f, info, state: &self.state, term: self.term.as_ref(), band: None };
                            pages::row(screen, &cx, i, &mut c);
                            self.drawn.push((i, c));
                            self.drawn.len() - 1
                        }
                    };
                    if wallpaper_on {
                        touched.extend(out.overlay_rows(&self.drawn[k].1, 0, self.drawn[k].1.h as i32, (rows.edges[i] - offset) as i32));
                    } else {
                        out.put(&self.drawn[k].1, (rows.edges[i] - offset) as i32);
                    }
                }
            } else {
                // Off a long list, its rows' canvases are not kept.
                self.spare.clear();
            }
            if self.row_press.is_some() || self.row_art.is_some() {
                touched.push((0, out.h));
            }
            press_row(out);
            if let Some(keyboard) = &frame.keyboard {
                out.put(keyboard, (out.h - keyboard.h) as i32);
                touched.push((out.h - keyboard.h, out.h));
            }
            if let Some(fold) = &frame.fold {
                let top = (fold.bar.y - offset).max(0.0);
                touched.push((top.floor() as u32, (top + fold.bar.h).ceil().min(out.h as f32) as u32));
            }
            touched.push((0, m.dp(250.0).ceil().min(out.h as f32) as u32));
            if let Some(fold) = &frame.fold {
                let (_, words) = self.search_words.as_ref().expect("a folding search bar's words are made with its page");
                fold.draw(out, t, words, offset);
            }
            if frame.header && !self.title_overlaid {
                let scroll_level = (1.0 - frame.title_lift(scroll) / m.dp(TITLE_FADE_DP)).clamp(0.0, 1.0);
                let y = -frame.title_lift(offset);
                let mut blur = (1.0 - scroll_level) * m.dp(TITLE_BLUR_DP);
                if heading_reveal < 1.0 {
                    let (_, title_y, _, title_h) = big.bounds();
                    let oy = (title_y + y).round() as i32;
                    let cutoff = ((1.0 - heading_reveal) * title_h as f32).floor() as i32;
                    let sprite = big.get(0.0);
                    sprite.draw_clipped(out, 0.0, y, t.pal.text, scroll_level, (0, oy + cutoff, out.w as i32, oy + title_h as i32 + 1));
                    blur = 0.0;
                } else {
                    draw_faded(out, big, 0.0, y, t.pal.text, scroll_level, blur);
                }
                // The large title moves with overscroll and its blur reaches
                // past its own box; every row it can touch is restored from
                // the wallpaper next frame.
                let (_, title_y, _, title_h) = big.bounds();
                let pad = blur + m.dp(12.0);
                let top = (title_y + y - pad).max(0.0).floor() as u32;
                let bottom = (title_y + title_h as f32 + y + pad).min(out.h as f32).ceil() as u32;
                if top < bottom {
                    touched.push((top, bottom));
                }
            }
        }
        // The search page's round button and the home page's search bar
        // darken at once under a finger.
        if let Some(a) = pressing.filter(|a| matches!(a, Action::CloseSearch | Action::Open(Screen::Search))) {
            let r = frame.hits.iter().find(|h| h.action == a).expect("a button held down is on its page").rect;
            match frame.shown(r, offset) {
                Some(r) if a == Action::CloseSearch => widgets::cancel_held(out, t, r),
                Some(r) => widgets::search_bar_held(out, t, r),
                None => {}
            }
        }
        let bar = view.bar;
        let strip = frame.pinned.as_ref().map(|p| (p, pinned_top(t, p, offset)));
        shine(out, Group::Page);
        if bar > 0.0 && self.state.wallpaper.is_none() {
            match strip {
                // The strip under the bar is veiled with it, and the list
                // thins out below the strip.
                Some((p, top)) => widgets::strip_mask(out, t, frame.bg, bar, top.round(), top.round() + p.canvas.h as f32),
                None => {
                    let stops = if frame.hero.is_some() { &widgets::ABOUT_BAR_MASK[..] } else { &widgets::BAR_MASK[..] };
                    widgets::bar_mask(out, t, stops, frame.bg, bar);
                }
            }
        }
        if let Some((p, top)) = strip {
            if self.state.wallpaper.is_some() {
                touched.extend(out.overlay_rows(&p.canvas, 0, p.canvas.h as i32, top.round() as i32));
            } else {
                out.put(&p.canvas, top.round() as i32);
            }
            shine(out, Group::Strip);
        }
        if let Some(d) = &frame.dock {
            out.put(&d.canvas, (out.h - d.canvas.h) as i32);
            touched.push((out.h - d.canvas.h, out.h));
            shine(out, Group::Dock);
        }
        if frame.back {
            let (_, chip, x, y) = self.chip.as_ref().expect("a page's `<` is drawn with it");
            out.lay(chip, *x, *y, bar);
            if pressing == Some(Action::Back) {
                widgets::back_held(out, t);
            } else {
                widgets::back_arrow(out, t, t.pal.text);
            }
        }
        for (place, glyph, action) in frame.buttons() {
            let (_, chip, x, y) = self.button_chip.as_ref().expect("a page's round buttons are drawn with their chip");
            out.lay(chip, *x - widgets::button_pitch(t) as i32 * place as i32, *y, bar);
            if pressing == Some(action) {
                widgets::button_held(out, t, place, glyph);
            } else {
                widgets::button_glyph(out, t, place, glyph, t.pal.text);
            }
        }
        for (i, (glyph, action)) in frame.tools.iter().enumerate() {
            let r = widgets::tool_rect(t, i, frame.tools.len());
            let (chip, x, y) = widgets::tool_chip(t, i, frame.tools.len());
            out.lay(&chip, x, y, bar);
            widgets::tool_glyph(
                out,
                t,
                *glyph,
                r,
                if pressing == Some(*action) {
                    t.pal.accent
                } else {
                    t.pal.text
                },
            );
        }
        if frame.back || frame.button.is_some() || !frame.tools.is_empty() {
            shine(out, Group::Fixed);
        }
        let level = view.title;
        let blur = if frame.hero.is_some() { 0.0 } else { (1.0 - level) * m.dp(TITLE_BLUR_DP) };
        draw_faded(out, small, 0.0, 0.0, t.pal.text, level, blur);
        if let Some(dialog) = &frame.dialog {
            out.lay(&dialog.canvas, dialog.x, dialog.y, 1.0);
        }
        if let Some(caret) = frame.caret.as_ref().filter(|_| view.caret) {
            let down = if frame.dialog.is_some() { 0 } else { offset as i32 };
            out.lay(&caret.art, caret.x, caret.y - down, 1.0);
            let cy = caret.y as f32 - down as f32;
            touched.push(((cy - m.dp(50.0)).max(0.0) as u32, (cy + m.dp(50.0)).max(0.0).min(out.h as f32) as u32));
        }
        if frame.dialog.is_some() || frame.menu.is_some() {
            touched.push((0, out.h));
        }
        if view.light.is_some() {
            touched.push((0, out.h));
        }
        // A list open from a round button lies over all of it.
        if let Some(menu) = &frame.menu {
            out.lay(&menu.canvas, menu.at.0, menu.at.1, 1.0);
            shine(out, Group::Menu);
        }
        self.wallpaper_cur.extend(touched);
    }

    /// Where a page sliding in over the page left, or the page left
    /// sliding off, stands at `now`: how many pixels from the left edge the
    /// page in front stands, how many left of where it rests the page
    /// behind, and how dark that is; nothing once the slide is over. See
    /// [`Turn`].
    fn slid(&mut self, now: u64) -> Option<(i32, i32, f32)> {
        let turn = self.turn.as_mut()?;
        let spring = *turn.spring.get_or_insert_with(|| {
            if turn.back {
                Spring::new(now, -1000.0, 0.0, BACK_PERIOD)
            } else {
                Spring::new(now, 1000.0, -OPEN_SPEED * 1000.0, OPEN_PERIOD)
            }
        });
        let (x, done) = spring.at(now);
        if done {
            self.backdrop = self.turn.take().map(|t| t.left);
            return None;
        }
        // Where the page in front stands, in screen widths from the left
        // edge.
        let along = if turn.back { 1.0 + x / 1000.0 } else { x / 1000.0 };
        let w = self.pane_w() as f32;
        Some(((along * w).round() as i32, (BEHIND_SHIFT * w * (1.0 - along)).round() as i32, BEHIND_DIM * (1.0 - along)))
    }

    /// Whether the cursor of the text field on `screen` shows at `now`: it
    /// comes up whole on each page it shows on and at each edit, then
    /// blinks.
    fn caret_up(&mut self, screen: Screen, now: u64) -> bool {
        let key = (screen, self.edits);
        if self.blink.is_none_or(|(s, e, _)| (s, e) != key) {
            self.blink = Some((screen, self.edits, now));
        }
        self.caret_shown = self.blink_at(now).is_some_and(|(on, _)| on);
        self.caret_shown
    }

    /// Draw the entering page's title over the slide, at its horizontal
    /// offset, clipped to the visible columns and uncovering upward.
    fn paint_title_overlay(&mut self, out: &mut Canvas, t: &Theme, scroll: f32, offset: f32, xoff: f32, clip_x: (i32, i32)) {
        let reveal = self.title_reveal();
        let (x0, x1) = (clip_x.0.max(0), clip_x.1.min(out.w as i32));
        if x0 >= x1 {
            return;
        }
        if let Some(art) = self.frame.as_ref().and_then(|fr| fr.hero.as_ref()) {
            let (wy, wh) = (art.wordmark.y, art.wordmark.h);
            let (vy, vh) = (art.version.y, art.version.h);
            let (ay, ah) = (art.author.y, art.author.h);
            let (cy, ch) = (art.credit.y, art.credit.h);
            let top = wy.min(vy).min(ay).min(cy);
            let bottom = (wy + wh as f32).max(vy + vh as f32).max(ay + ah as f32).max(cy + ch as f32);
            let clip_y0 = if reveal >= 1.0 { 0.0 } else { bottom - reveal * (bottom - top) }.floor() as i32;
            let clip = (x0, clip_y0, x1, out.h as i32);
            let range = t.m.dp(ABOUT_LOGO_DP) - widgets::bar_bottom(t);
            let v = (scroll / range).clamp(0.0, 1.0);
            let l = ((scroll - range) / t.m.dp(ABOUT_LOGO_FADE_DP)).clamp(0.0, 1.0);
            art.version.draw_clipped(out, xoff, 0.0, t.hero.version, 1.0 - v, clip);
            art.author.draw_clipped(out, xoff, 0.0, t.hero.version, 1.0 - v, clip);
            art.credit.draw_clipped(out, xoff, 0.0, t.hero.version, 1.0 - v, clip);
            art.wordmark.draw_clipped(out, xoff, 0.0, t.hero.version, 1.0 - l, clip);
        } else if let Some(frame) = self.frame.as_ref().filter(|fr| fr.header) {
            let y = -frame.title_lift(offset);
            let scroll_level = (1.0 - frame.title_lift(scroll) / t.m.dp(TITLE_FADE_DP)).clamp(0.0, 1.0);
            if scroll_level <= 0.0 {
                return;
            }
            let blur = (1.0 - scroll_level) * t.m.dp(TITLE_BLUR_DP);
            let Some((_, big, _)) = self.titles.as_mut() else { return };
            let (_, title_y, _, title_h) = big.bounds();
            let oy = (title_y + y).round() as i32;
            let cutoff = if reveal >= 1.0 { 0 } else { ((1.0 - reveal) * title_h as f32).floor() as i32 };
            let sprite = big.get(if reveal >= 1.0 { blur } else { 0.0 });
            sprite.draw_clipped(out, xoff, y, t.pal.text, scroll_level, (x0, oy + cutoff, x1, oy + title_h as i32 + 1));
        }
    }

    /// Draw the search bar on its way between the home page and the search
    /// page; see [`Morph`].
    fn compose_morph(&mut self, out: &mut Canvas, f: &Fonts, info: &DeviceInfo, clock: &str, now: u64, caret_on: bool) {
        // The search morph owns its title movement; do not replay a page-entry
        // title reveal when the morph lands on the home page.
        self.title_screen = Some(self.screen());
        self.title_reveal = None;
        self.title_in = None;
        self.title_overlaid = false;
        let t = self.theme();
        let m = t.m;
        let mut morph = self.morph.take().expect("composing it");
        let (q, _) = morph.at(now);
        let (field, _) = widgets::search_layout(&t);
        let home = Rect::new(m.margin, m.content_top - morph.scroll, m.w as f32 - m.margin * 2.0, m.search_h);
        let along = |a: f32, b: f32| a + (b - a) * q;
        let bar = Rect::new(m.margin, along(home.y, field.y), along(home.w, field.w), m.search_h);
        let rise = bar.y - home.y;
        if !morph.into {
            // The home page's rows coming down with its bar.
            self.draw_rows(f, info, morph.scroll - rise, morph.scroll - rise + m.h as f32);
        }
        let frame = self.frame.as_ref().expect("rendered above");
        let wallpaper_on = self.state.wallpaper.is_some();
        if !wallpaper_on {
            out.fill_rect(0.0, 0.0, out.w as f32, out.h as f32, frame.bg);
        }
        if morph.into {
            // The search page's keyboard and what it shows under its
            // field, from its frame; that comes in once the bar is nearly
            // there.
            let (_, keys_top) = *morph.keyboard.get_or_insert_with(|| keyboard_strip(&t, frame));
            let (body, top) = morph.body.get_or_insert_with(|| {
                let top = (field.y + field.h).ceil() as i32;
                let mut body = Canvas::new(frame.canvas.w, (keys_top - top).max(0) as u32);
                body.put_rows(&frame.canvas, top, keys_top, 0);
                (body, top)
            });
            let (delay, span) = MORPH_BODY_MS;
            out.lay(body, 0, *top, (now.saturating_sub(morph.start + delay) as f32 / span as f32).min(1.0));
        } else {
            // The home page under its bar comes down with it.
            let below = m.content_top + m.search_h;
            let y = (below - morph.scroll + rise).floor() as i32;
            if wallpaper_on {
                out.overlay_rows(&frame.canvas, below.floor() as i32, frame.canvas.h as i32, y);
            } else {
                out.put_rows(&frame.canvas, below.floor() as i32, frame.canvas.h as i32, y);
            }
        }
        let title = morph.title.get_or_insert_with(|| Blurs::new(widgets::big_title(&t, f, pages::HOME_TITLE)));
        let level = (1.0 - q / MORPH_TITLE_GONE).clamp(0.0, 1.0);
        draw_faded(out, title, 0.0, rise - morph.scroll, t.pal.text, level, (1.0 - level) * m.dp(TITLE_BLUR_DP));
        if let Some((keys, top)) = &morph.keyboard {
            out.put(keys, (*top as f32 + (1.0 - q) * keys.h as f32).round() as i32);
        }
        widgets::search_capsule(out, &t, f, bar, self.state.lang.pick(texts::search::HINT));
        // The cursor shows from the start, going up with the field.
        if let Some(caret) = frame.caret.as_ref().filter(|_| morph.into && caret_on) {
            out.lay(&caret.art, caret.x, caret.y + (bar.y - field.y).round() as i32, 1.0);
        }
        let (disc, cross) = morph.cancel.get_or_insert_with(|| {
            let (disc, cross) = widgets::cancel_art(&t);
            (Blurs::new(disc), Blurs::new(cross))
        });
        let shown = ((q - MORPH_CANCEL.0) / (MORPH_CANCEL.1 - MORPH_CANCEL.0)).clamp(0.0, 1.0);
        let blur = (1.0 - shown) * m.dp(MORPH_CANCEL_BLUR_DP);
        draw_faded(out, disc, 0.0, 0.0, t.pal.search, shown, blur);
        draw_faded(out, cross, 0.0, 0.0, t.pal.text, shown, blur);
        self.morph = Some(morph);
        widgets::status_bar(out, &t, f, &self.bar(clock, info), t.pal.status);
        if let Some((text, _)) = &self.toast {
            widgets::toast(out, &t, f, text, self.held_below());
        }
        self.mark_all_rows(out.h);
    }

    /// Put the page back where it rests, for a page just opened or returned
    /// to; its first frame shows the bar as its scroll has it.
    pub(super) fn settle_page(&mut self) {
        self.height = 0.0;
        self.fling = None;
        self.glide = None;
        self.pull = 0.0;
        self.bounce = None;
        self.seek = None;
        self.adjusting = false;
        self.titles = None;
        self.glow = None;
        self.row_press = None;
        self.row_art = None;
        let hero = self.screen() == Screen::About;
        self.title = title_fade(hero);
        self.bar = bar_fade(hero);
        self.snap = true;
    }

    /// The shared storage's server started at `url`, or stopped.
    pub fn set_file_serve_url(&mut self, url: Option<String>) {
        if self.state.file_serve_url != url {
            self.state.file_serve_url = url;
            self.refresh();
        }
    }

    /// Show the user what the runtime has to say about work it was asked
    /// to do.
    pub fn report(&mut self, text: &str, now: u64) {
        self.say(text, now);
    }

    /// The screenshot [`Effect::Screenshot`] asked for went where `saved`
    /// says, or did not, as the system says why.
    /// Paint the chosen wallpaper once for this frame over the whole
    /// screen. It fills the screen only: pages draw over it while scrolling
    /// or sliding, leaving the picture still.
    /// The blur radius painted for the screen; while the appearance slider is
    /// being dragged it steps in twos so half as many full blurs are built.
    fn preview_blur(&self) -> u8 {
        let editing = self.screen() == Screen::WallpaperAppearance && self.state.appearance_edit.is_some();
        let blur = self.appearance_preview().blur;
        if editing {
            (blur.min(24).div_ceil(2) * 2).min(24)
        } else {
            blur
        }
    }

    fn update_wallpaper_blur(&mut self) {
        let blur = self.preview_blur();
        let editing = self.screen() == Screen::WallpaperAppearance
            && self.state.appearance_edit.is_some();
        let lowres = editing && self.preview_dragging();
        if self.wallpaper_lowres_blur != lowres {
            self.wallpaper_lowres_blur = lowres;
            self.state.wallpaper_blurred = None;
        }
        if let Some(image) = &self.state.wallpaper {
            if self.state.wallpaper_blurred.as_ref().is_none_or(|(held, _)| *held != blur) {
                if lowres {
                    let fp = image.fingerprint();
                    if self.preview_small.as_ref().is_none_or(|(held, _)| *held != fp) {
                        self.preview_small = Some((fp, image.reduced(420)));
                        self.preview_blur_cache.clear();
                    }
                    if let Some((_, cached)) = self.preview_blur_cache.iter().find(|(radius, _)| *radius == blur) {
                        self.state.wallpaper_blurred = Some((blur, cached.clone()));
                    } else {
                        let blurred = self.preview_small.as_ref().unwrap().1.blurred(blur);
                        if self.preview_blur_cache.len() >= 8 {
                            self.preview_blur_cache.remove(0);
                        }
                        self.preview_blur_cache.push((blur, blurred.clone()));
                        self.state.wallpaper_blurred = Some((blur, blurred));
                    }
                } else if editing {
                    let fp = image.fingerprint();
                    if self.preview_full_fp != Some(fp) {
                        self.preview_full_fp = Some(fp);
                        self.preview_full_blur.clear();
                    }
                    if let Some((_, cached)) = self.preview_full_blur.iter().find(|(radius, _)| *radius == blur) {
                        self.state.wallpaper_blurred = Some((blur, cached.clone()));
                    } else {
                        let blurred = image.blurred(blur);
                        if self.preview_full_blur.len() >= 3 {
                            self.preview_full_blur.remove(0);
                        }
                        self.preview_full_blur.push((blur, blurred.clone()));
                        self.state.wallpaper_blurred = Some((blur, blurred));
                    }
                } else {
                    self.preview_small = None;
                    self.preview_blur_cache.clear();
                    self.state.wallpaper_blurred = Some((blur, image.blurred(blur)));
                }
            }
        } else {
            self.state.wallpaper_blurred = None;
        }
    }

    fn paint_fixed_wallpaper(&mut self, out: &mut Canvas) {
        self.update_wallpaper_blur();
        self.wallpaper_cur.clear();
        let blur = self.preview_blur();
        let overlay = self.appearance_preview().overlay;
        let bg = self.theme().pal.bg;
        let dark = self.state.dark;
        let key = {
            let Some(original) = self.state.wallpaper.as_ref() else {
                self.wallpaper_rows.clear();
                return;
            };
            let image = self.state.wallpaper_blurred.as_ref().filter(|(radius, _)| *radius == blur).map_or(original, |(_, image)| image);
            (out.w, out.h, bg, dark, overlay, blur, image.fingerprint())
        };
        let stride = out.w as usize * 4;
        if self.wallpaper_base.as_ref().is_some_and(|(held, _)| *held == key) && !self.wallpaper_force {
            let base = &self.wallpaper_base.as_ref().unwrap().1;
            let rows = std::mem::take(&mut self.wallpaper_rows);
            for (a, b) in rows {
                let a = a.min(out.h);
                let b = b.min(out.h);
                if a < b {
                    let from = a as usize * stride;
                    let to = b as usize * stride;
                    out.data[from..to].copy_from_slice(&base.data[from..to]);
                }
            }
            return;
        }
        let editing = self.screen() == Screen::WallpaperAppearance
            && self.state.appearance_edit.is_some();
        let preview = editing && self.preview_dragging();
        if editing
            && !self.wallpaper_force
            && self.preview_base_at.is_some_and(|at| at.elapsed().as_millis() < 16)
            && let Some((_, base)) = self.wallpaper_base.as_ref()
        {
            let rows = std::mem::take(&mut self.wallpaper_rows);
            for (a, b) in rows {
                let (a, b) = (a.min(out.h), b.min(out.h));
                if a < b {
                    let (from, to) = (a as usize * stride, b as usize * stride);
                    out.data[from..to].copy_from_slice(&base.data[from..to]);
                }
            }
            return;
        }
        let original = self.state.wallpaper.as_ref().unwrap();
        let image = self.state.wallpaper_blurred.as_ref().filter(|(radius, _)| *radius == blur).map_or(original, |(_, image)| image);
        let base = if preview {
            // Preview the wallpaper through a one-third-size base, then
            // spread its rows over the full screen. This keeps a slider drag
            // from blending every full-resolution pixel again.
            let sw = (out.w / 3).max(1);
            let sh = (out.h / 3).max(1);
            let mut small = Canvas::new(sw, sh);
            image.paint_page(&mut small, bg, overlay, sh);
            let mut base = Canvas::new(out.w, out.h);
            if out.w as usize == sw as usize * 3 {
                for y in 0..out.h as usize {
                    let sy = (y * sh as usize / out.h as usize) * sw as usize * 4;
                    let src = &small.data[sy..sy + sw as usize * 4];
                    let dst = &mut base.data[y * stride..(y + 1) * stride];
                    for (x, px) in src.as_chunks::<4>().0.iter().enumerate() {
                        let px = [px[0], px[1], px[2], px[3]];
                        dst[x * 12..x * 12 + 4].copy_from_slice(&px);
                        dst[x * 12 + 4..x * 12 + 8].copy_from_slice(&px);
                        dst[x * 12 + 8..x * 12 + 12].copy_from_slice(&px);
                    }
                }
            } else {
                let xmap: Vec<usize> = (0..out.w as usize).map(|x| x * sw as usize / out.w as usize * 4).collect();
                for y in 0..out.h as usize {
                    let sy = (y * sh as usize / out.h as usize) * sw as usize * 4;
                    let src = &small.data[sy..sy + sw as usize * 4];
                    let dst = &mut base.data[y * stride..(y + 1) * stride];
                    for (x, &si) in xmap.iter().enumerate() {
                        dst[x * 4..x * 4 + 4].copy_from_slice(&src[si..si + 4]);
                    }
                }
            }
            base
        } else {
            let mut base = Canvas::new(out.w, out.h);
            image.paint_page(&mut base, bg, overlay, out.h);
            base
        };
        out.data.copy_from_slice(&base.data);
        self.wallpaper_base = Some((key, base));
        self.wallpaper_rows.clear();
        self.wallpaper_force = false;
        if editing {
            self.preview_base_at = Some(std::time::Instant::now());
        }
    }

    /// Note that the current frame drew page content over screen rows
    /// `from..to`, which the next frame restores from the wallpaper base.
    fn mark_screen_rows(&mut self, h: u32, from: u32, to: u32) {
        if self.state.wallpaper.is_some() {
            let (a, b) = (from.min(h), to.min(h));
            if a < b {
                self.wallpaper_cur.push((a, b));
            }
        }
    }

    fn mark_all_rows(&mut self, h: u32) {
        self.mark_screen_rows(h, 0, h);
    }


    pub fn screenshot_saved(&mut self, saved: Result<Shot, String>, now: u64) {
        let l = self.state.lang;
        let text = match saved {
            Ok(Shot::Album) => l.pick(fmt::SCREENSHOT_SAVED).to_string(),
            Ok(Shot::Held) => l.pick(fmt::SCREENSHOT_HELD).to_string(),
            Err(why) => fmt::screenshot_failed(l, &why),
        };
        self.say(&text, now);
    }

    /// The screenshots held while the owner's storage was closed did not go
    /// into the gallery's once it opened, as the system says why.
    pub fn screenshots_not_kept(&mut self, why: &str, now: u64) {
        self.say(&fmt::screenshots_not_kept(self.state.lang, why), now);
    }

    /// File transfer could not be turned on or off as the switch says: it
    /// shows how it stands, and why.
    pub fn file_transfer_failed(&mut self, on: bool, why: &str, now: u64) {
        self.state.file_transfer = on;
        self.refresh();
        self.say(why, now);
    }

    pub(super) fn say(&mut self, text: &str, now: u64) {
        self.toast = Some((text.to_string(), now + TOAST_MS));
        self.dirty = true;
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;
    use skyward_info::Charge;

    #[test]
    fn a_page_drawn_a_band_at_a_time_is_the_page_drawn_whole() {
        let (f, i) = (fonts(), info());
        let state = State::default();
        // The About page lies over its field and is drawn whole.
        let screens = [
            Screen::Decrypt,
            Screen::Home,
            Screen::Settings,
            Screen::Reboot,
            Screen::Wipe,
            Screen::FactoryReset,
            Screen::Mount,
            Screen::Install,
            Screen::Choose(Place::Storage),
            Screen::Specs,
            Screen::ScreenOff,
            Screen::Search,
            Screen::Backup,
            Screen::Restore,
            Screen::Advanced,
            Screen::WallpaperAppearance,
            Screen::WallpaperGallery,
            Screen::WallpaperImagePreview,
            Screen::Files,
            Screen::Firmware,
            Screen::FirmwareServers,
            Screen::FirmwareDetail,
            Screen::Terminal,
            Screen::Language,
            Screen::TimeZone,
            Screen::TimeZones(Region::Asia),
            Screen::Logs,
            Screen::Update,
            Screen::SkywardUpdate,
            Screen::License,
            Screen::FontLicense,
            Screen::Slot,
            Screen::Fastboot,
            Screen::Erase,
            Screen::CantStart,
            Screen::Unhandled,
            Screen::Avb,
        ];
        for t in [Theme::light(W, H, PPD), Theme::dark(W, H, PPD).pressed()] {
            for screen in screens {
                let cx = |band| Ctx { t: &t, f: &f, info: &i, state: &state, term: None, band };
                let whole = pages::render(screen, &cx(None)).canvas;
                let row = whole.w as usize * 4;
                let differs = |c: &Canvas| c.data.chunks(row).zip(whole.data.chunks(row)).position(|(a, b)| a != b);
                // Cuts through cards, text and icons, and a band one row
                // tall, the bands joined one under another.
                let mut cuts: Vec<u32> = [0, 1, 377, 1201, 3000, 3001, 4444, u32::MAX].map(|k| k.min(whole.h)).to_vec();
                cuts.dedup();
                let mut joined: Option<Canvas> = None;
                for rows in cuts.windows(2) {
                    let part = pages::render(screen, &cx(Some(Band { rows: (rows[0], rows[1]), cols: (0, W) }))).canvas;
                    assert_eq!((part.h, part.held()), (whole.h, rows[0]..rows[1]), "{screen:?}: a band is laid out as the whole");
                    match &mut joined {
                        Some(c) => c.join(&part),
                        None => joined = Some(part),
                    }
                }
                let joined = joined.expect("a page has rows");
                assert!(joined.whole(), "{screen:?}: the bands make the whole");
                assert_eq!(differs(&joined), None, "{screen:?}: the first row drawn otherwise in bands");
                // The page drawn across a part at a time, as one sliding
                // in, into a canvas holding all of it: cuts through cards
                // and text, and a part one column wide.
                let mut across = Canvas::unfilled(W, whole.h, 0..whole.h);
                for cols in [0, 1, 333, 720, W - 1, W].windows(2) {
                    let part = pages::render(screen, &cx(Some(Band { rows: (0, whole.h), cols: (cols[0], cols[1]) }))).canvas;
                    assert_eq!(part.cols(), cols[0]..cols[1], "{screen:?}: a part across holds its columns");
                    across.replace(&part);
                }
                assert_eq!(differs(&across), None, "{screen:?}: the first row drawn otherwise across");
            }
        }
    }

    #[test]
    fn a_page_at_rest_draws_the_rows_below_the_screen_a_band_at_a_time() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Settings, W, H, PPD);
        app.compose(&mut Canvas::new(W, H), &f, &i, "12:00", 0);
        assert_eq!(app.frame.as_ref().unwrap().canvas.held(), 0..H, "the page shown has the rows on screen drawn");
        let mut bands = 1;
        while app.draw_ahead(&f, &i) {
            bands += 1;
        }
        let t = app.theme();
        let whole = pages::render(Screen::Settings, &Ctx { t: &t, f: &f, info: &i, state: &app.state, term: None, band: None }).canvas;
        let page = &app.frame.as_ref().unwrap().canvas;
        assert!(whole.h > H + H / 4, "a page well over a screen long, drawn in {bands} more bands");
        assert!(page.whole() && page.data == whole.data, "the page drawn a band at a time is the page drawn whole");
    }

    #[test]
    fn a_page_typed_on_draws_again_only_what_changed_and_shows_what_it_would_drawn_anew() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Search, W, H, PPD);
        let mut out = Canvas::new(W, H);
        app.compose(&mut out, &f, &i, "12:00", 0);
        let anew = |app: &App| {
            let t = app.theme();
            pages::render(Screen::Search, &Ctx { t: &t, f: &f, info: &i, state: &app.state, term: None, band: None })
        };
        // A search long enough for more than a screen is drawn in the rows
        // it holds; the page drawn whole holds those same rows.
        let same = |drawn: &Frame, fresh: &Frame| {
            let held = drawn.canvas.held();
            let part = fresh.canvas.crop(0, held.start, drawn.canvas.w, held.len() as u32);
            drawn.canvas.data == part.data
        };
        for cap in [Cap::Char('b'), Cap::Char('f'), Cap::Space, Cap::Backspace, Cap::Shift, Cap::Char('q')] {
            let (x, y) = spot(&mut app, &f, &i, Action::Type(cap));
            app.touch(Touch::Down(0, x, y), &f, 0);
            assert!(app.frame.is_some() && !app.stale.is_empty() || cap == Cap::Shift, "{cap:?}: the key held is drawn again on its own");
            app.compose(&mut out, &f, &i, "12:00", 0);
            assert!(same(app.frame.as_ref().unwrap(), &anew(&app)), "{cap:?} held down");
            app.touch(Touch::Up(0), &f, 0);
            app.compose(&mut out, &f, &i, "12:00", 0);
            let (drawn, fresh) = (app.frame.as_ref().unwrap(), anew(&app));
            assert!(same(drawn, &fresh), "{cap:?} typed");
            assert_eq!(drawn.hits.iter().map(|h| h.action).collect::<Vec<_>>(), fresh.hits.iter().map(|h| h.action).collect::<Vec<_>>(), "{cap:?} typed");
        }
        assert_eq!(app.state.search, "bfQ");
    }

    #[test]
    fn the_home_card_tells_of_a_battery_too_low_to_install_on() {
        let f = fonts();
        // Where the first row under the card starts: the card is that much
        // taller with a notice in it.
        let under = |i: &DeviceInfo| {
            let mut app = App::new(Screen::Home, W, H, PPD);
            app.frame(&f, i).hits.iter().find(|h| h.action == Action::Open(Screen::Install)).expect("an install row").rect.y
        };
        let plain = under(&info());
        assert!(under(&DeviceInfo { battery: Some(battery_at(19, Charge::Discharging)), ..info() }) > plain, "short of 20% unplugged");
        assert_eq!(under(&DeviceInfo { battery: Some(battery_at(20, Charge::Discharging)), ..info() }), plain);
        assert!(under(&DeviceInfo { battery: Some(battery_at(14, Charge::Charging)), ..info() }) > plain, "short of 15% charging");
        assert_eq!(under(&DeviceInfo { battery: Some(battery_at(16, Charge::Charging)), ..info() }), plain);
        let (title, note) = fmt::battery_low(Lang::Hans, 14, true);
        assert_eq!((title.as_str(), note.as_str()), ("电量仅剩 14%", "充电至 15% 以上才能安装"));
    }

    #[test]
    fn the_home_card_tells_of_a_restart_into_the_other_slot_and_opens_the_slot_page() {
        let f = fonts();
        let i = DeviceInfo { slot: Some(Slot::B), ..info() };
        let mut app = App::new(Screen::Home, W, H, PPD);
        let slots = |active| BootSlots { active, bootable: [true, true], successful: [true, true] };
        app.set_boot_slots(Ok(slots(Slot::B)));
        assert!(app.frame(&f, &i).hits.iter().all(|h| h.action != Action::Open(Screen::Slot)), "the slot it runs from starts next");
        app.set_boot_slots(Ok(slots(Slot::A)));
        assert_eq!(tap(&mut app, &f, &i, Action::Open(Screen::Slot)), vec![Effect::ReadSlots]);
        assert_eq!(app.screen(), Screen::Slot);
        assert_eq!(fmt::next_boot(Lang::Hans, Slot::A, Slot::B), ("重启后从 A 槽位启动".into(), "当前运行的是 B 槽位".into()));
    }

    #[test]
    fn the_status_bar_carries_the_slot_the_data_partitions_lock_and_the_temperature() {
        let i = DeviceInfo { slot: Some(Slot::B), battery: Some(battery_at(64, Charge::Charging)), ..info() };
        let mut app = App::new(Screen::Home, W, H, PPD);
        let bar = app.bar("12:00", &i);
        assert_eq!((bar.slot, bar.temp, bar.battery), (Some("B"), Some(352), Some((64, Some(Bolt::Charging)))), "the temperature to the tenth");
        let quick = DeviceInfo { battery: Some(skyward_info::Battery { quick: true, ..battery_at(64, Charge::Charging) }), ..info() };
        assert_eq!(app.bar("12:00", &quick).battery, Some((64, Some(Bolt::Quick))), "a quick charger draws the stock bar's quick bolt");
        let out = DeviceInfo { battery: Some(battery_at(64, Charge::Discharging)), ..info() };
        assert_eq!(app.bar("12:00", &out).battery, Some((64, None)), "no bolt with the cable out");
        let lock = |app: &mut App, data: Data| {
            app.state.data = data;
            app.bar("12:00", &i).data
        };
        assert_eq!(lock(&mut app, Data::Locked { user: 0, keys: Keys::Digits, checking: false }), Some(false), "shut while its files are out of reach");
        assert_eq!(lock(&mut app, Data::Open), Some(true));
        assert_eq!(lock(&mut app, Data::Erased), None, "nothing to open once wiped");
        let none = app.bar("12:00", &info());
        assert_eq!((none.slot, none.temp), (None, None), "a phone without slots or a fuel gauge");
    }

    #[test]
    fn the_cursor_blinks_and_comes_up_whole_at_each_edit() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Search, &f, &i);
        let mut screen = Canvas::new(W, H);
        let mut shows = |app: &mut App, now: u64| {
            app.compose(&mut screen, &f, &i, "12:00", now);
            app.caret_shown
        };
        assert!(shows(&mut app, 1000), "it comes up whole on the page");
        assert_eq!(app.deadline(1200), Some(1500), "the loop wakes when it turns");
        assert!(!shows(&mut app, 1500), "half a second on it hides");
        assert!(shows(&mut app, 2000));
        assert!(!shows(&mut app, 2600));
        tap(&mut app, &f, &i, Action::Type(Cap::Char('b')));
        assert!(shows(&mut app, 2700), "an edit brings it back whole at once");
        assert!(!shows(&mut app, 3200));
        tap(&mut app, &f, &i, Action::CloseSearch);
        assert_eq!(app.screen(), Screen::Home, "the round button leaves the search");
        assert!(!shows(&mut app, 3300), "no cursor off the page");
        assert!(app.deadline(3300).is_none_or(|d| d > 10_000), "nor a wake for it, only for the screen going off");
    }

    #[test]
    fn the_search_bar_moves_up_into_the_search_page_and_back_down() {
        let (f, i) = (fonts(), info());
        let t = Theme::light(W, H, PPD);
        let m = t.m;
        let mut app = App::new(Screen::Home, W, H, PPD);
        let mut screen = Canvas::new(W, H);
        // The bar's top along a column through it, clear of the title and
        // the placeholder: the first row in the field's grey.
        let x = m.dp(300.0) as u32;
        let top = |screen: &Canvas| {
            (m.dp(40.0) as u32..H).find(|&y| screen.data[((y * W + x) * 4) as usize] == t.pal.search.r).map(|y| y as f32)
        };
        let grey = |screen: &Canvas, y: f32| screen.data[((y as u32 * W + W / 2) * 4) as usize];
        let (home, field) = (m.content_top, widgets::search_layout(&t).0.y);
        // The device card under the home page's bar.
        let card = m.content_top + m.search_h + m.after_search + m.dp(20.0);
        app.compose(&mut screen, &f, &i, "12:00", 0);
        assert_eq!(grey(&screen, card), t.pal.card.r);

        tap_at(&mut app, &f, &i, Action::Open(Screen::Search), 1000);
        assert_eq!(app.screen(), Screen::Search);
        assert_eq!(app.deadline(1000), Some(0), "it moves frame by frame");
        app.compose(&mut screen, &f, &i, "12:00", 1067);
        let along = crate::motion::settle(67, MORPH_PERIOD);
        let expected = home + (field - home) * along;
        let at = top(&screen).expect("the bar is on screen");
        assert!((at - expected).abs() <= 2.0, "up {along} of the way after 67 ms: at {at}, not {expected}");
        assert_eq!(grey(&screen, card), t.pal.bg.r, "the home page's cards go at once");
        app.compose(&mut screen, &f, &i, "12:00", 2500);
        assert!(app.morph.is_none(), "settled, the search page shows as itself");
        assert_eq!(top(&screen), Some(field.ceil()));

        tap_at(&mut app, &f, &i, Action::CloseSearch, 3000);
        assert_eq!(app.screen(), Screen::Home);
        app.compose(&mut screen, &f, &i, "12:00", 3067);
        let expected = field + (home - field) * along;
        let at = top(&screen).expect("the bar is on screen");
        assert!((at - expected).abs() <= 2.0, "down {along} of the way after 67 ms: at {at}, not {expected}");
        assert_eq!(grey(&screen, card + (at - home)), t.pal.card.r, "the cards come down under the bar");
        app.compose(&mut screen, &f, &i, "12:00", 4500);
        assert!(app.morph.is_none());
        assert_eq!(top(&screen), Some(home.ceil()));
    }
}
