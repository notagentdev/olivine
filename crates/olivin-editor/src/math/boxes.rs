//! What the typesetter has no command for (`\llap`, `\rlap`, `\smash`, `\raise`, `\lower`, `\textstyle`, MathJax's
//! `\jot`, a number under its line), done on its box tree after layout. A part is marked with a colour that holds the
//! operation ([`op`]); [`apply`] does it, takes the colour away and fits the boxes around it again.

use latex_rust::{BoxContent, Color, Dim, MathBox, MathFont};

pub(crate) const LLAP: u8 = 4;
pub(crate) const RLAP: u8 = 5;
pub(crate) const CLAP: u8 = 15;
pub(crate) const SMASH: u8 = 6;
pub(crate) const SMASH_TOP: u8 = 7;
/// The glyph of the part drawn as three dashes on its ink (`\tripledash` of mhchem).
pub(crate) const DASH: u8 = 8;
/// An environment whose first row stands in its place, on the baseline: a `matrix` cell is laid out in text style.
pub(crate) const TEXT_STYLE: u8 = 9;
/// MathJax's `\jot` (3 pt) between the rows of an environment, over the distance of TeX's lines.
pub(crate) const JOT: u8 = 10;
/// The baseline of an environment at its last row (bussproofs).
pub(crate) const LAST_BASELINE: u8 = 11;
/// Stands at the top of the room under a numbered line.
const UNDER: u8 = 12;
/// An environment of which only the first row is drawn, where it would stand without the others.
pub(crate) const FIRST_ROW: u8 = 13;
/// A part that is measured and then takes no room and is not drawn.
pub(crate) const VANISH: u8 = 14;
/// A fraction whose own rule is invisible, without changing its layout.
pub(crate) const NO_FRACTION_RULE: u8 = 16;
/// Extract a marked substack cell laid out in a forced script style.
pub(crate) const SCRIPT_STYLE: u8 = 17;
/// Remove the backend's inter-pair gaps in an alignat environment.
pub(crate) const ALIGNAT: u8 = 18;
/// As ALIGNAT, for the aligned backend's additional leading strut.
pub(crate) const ALIGNEDAT: u8 = 19;
/// Center the display-style rows of a split fraction.
pub(crate) const DISPLAY_STACK: u8 = 20;
/// Distribute extra line width between alignment pairs in a full-width display.
pub(crate) const FLALIGN: u8 = 21;

/// Force script or scriptscript layout independently of the surrounding style.
pub(crate) fn script_style(body: &str, scriptscript: bool) -> String {
    let marked = format!("\\textcolor[RGB]{{1,5,1}}{{{body}}}");
    let cell = if scriptscript { format!("{{}}^{{{marked}}}") } else { marked };
    op(SCRIPT_STYLE, &format!("\\substack{{{cell}}}"))
}

fn take_script(node: &mut MathBox) -> Option<MathBox> {
    if matches!(&node.content, BoxContent::Color(color, _) if color.r == 1 && color.g == 5 && color.b == 1)
        && let BoxContent::Color(_, inner) = &mut node.content
    {
        let mut result = std::mem::replace(inner.as_mut(), MathBox::empty());
        result.shift = Dim::zero();
        return Some(result);
    }
    match &mut node.content {
        BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
            kids.iter_mut().find_map(take_script)
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => take_script(inner),
        BoxContent::Frame { inner, .. } => take_script(inner),
        _ => None,
    }
}

/// The colour of the line marker of [`super::pass::MARKER`].
pub(crate) const MARKER: Color = Color::rgb(1, 2, 3);
const RAISE: u8 = 3;
const FRACTION_RULE: u8 = 4;

/// Encode hundredths of a point for the marked fraction's own rule.
pub(crate) fn fraction_rule(hundredths: u8, body: &str) -> String {
    format!("\\textcolor[RGB]{{1,{FRACTION_RULE},{hundredths}}}{{{body}}}")
}

/// `body` marked with the operation `code`.
pub(crate) fn op(code: u8, body: &str) -> String {
    format!("\\textcolor[RGB]{{1,2,{code}}}{{{body}}}")
}

/// `body` raised by `em` (lowered when negative), to a hundredth of an em, within ±1.27 em.
pub(crate) fn raise(em: f32, body: &str) -> String {
    let code = (128. + (em * 100.).round()).clamp(1., 255.) as u8;
    format!("\\textcolor[RGB]{{1,{RAISE},{code}}}{{{body}}}")
}

/// The width of `\longrightarrow` in a script, where the text of an arrow stands.
const LONG_ARROW: &str = "2.303em";

/// What stands over an arrow: `visible`, and invisible rows that make the arrow as wide as each of `room` and as a
/// long arrow. With nothing visible it takes no room.
fn over_arrow(visible: &str, room: &[&str]) -> String {
    let pad = |text: &str| format!("\\hspace{{4mu}}{{{text}}}\\hspace{{4mu}}");
    let mut rows = Vec::new();
    if !visible.is_empty() {
        rows.push(pad(visible));
    }
    rows.extend(room.iter().filter(|text| !text.is_empty()).map(|text| format!("\\hphantom{{{}}}", pad(text))));
    rows.push(format!("\\hspace{{{LONG_ARROW}}}"));
    let array = format!("\\begin{{array}}{{c}}{}\\end{{array}}", rows.join("\\\\"));
    op(if visible.is_empty() { VANISH } else { FIRST_ROW }, &array)
}

/// The kinds of arrows of mhchem and amscd.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrow {
    Right,
    Left,
    Both,
    /// `<-->`: an arrow to the left over one to the right.
    LeftRight,
    /// `<=>`: harpoons.
    Equilibrium,
    /// `<=>>`: the harpoon back is short.
    RightLies,
    /// `<<=>`: the harpoon forth is short.
    LeftLies,
}

/// A long arrow that grows with the text over and under it.
pub(crate) fn arrow(kind: Arrow, over: &str, under: &str) -> String {
    // The glyph stretched over the room; the text over it is drawn by one glyph only.
    let stretched = |glyph: &str, visible: bool| {
        let top = if visible { over_arrow(over, &[under]) } else { over_arrow("", &[over, under]) };
        format!("\\overset{{{top}}}{{{glyph}}}")
    };
    // A short glyph, centred in the room of the long one.
    let short = |glyph: &str, visible: bool| {
        let top = if visible { over_arrow(over, &[under]) } else { over_arrow("", &[over, under]) };
        format!("\\overset{{{top}}}{{{{{glyph}\\hspace{{0em}}}}}}")
    };
    let pair = |top: String, bottom: String, apart: f32| {
        format!("{{{}{}}}", op(RLAP, &raise(apart, &top)), raise(-apart, &bottom))
    };
    let core = match kind {
        Arrow::Right => stretched("\\rightarrow", true),
        Arrow::Left => stretched("\\leftarrow", true),
        Arrow::Both => stretched("\\leftrightarrow", true),
        Arrow::LeftRight => pair(stretched("\\leftarrow", true), stretched("\\rightarrow", false), 0.2),
        Arrow::Equilibrium => pair(stretched("\\rightharpoonup", true), stretched("\\leftharpoondown", false), 0.12),
        Arrow::RightLies => pair(stretched("\\rightharpoonup", true), short("\\leftharpoondown", false), 0.12),
        Arrow::LeftLies => pair(short("\\rightharpoonup", true), stretched("\\leftharpoondown", false), 0.12),
    };
    // mhchem lowers the text under the arrows of equilibria by 6 mu, under `<-->` by 2 mu.
    let under = match kind {
        _ if under.is_empty() => return core,
        Arrow::Right | Arrow::Left | Arrow::Both => under.to_owned(),
        Arrow::LeftRight => raise(-2. / 18., under),
        _ => raise(-6. / 18., under),
    };
    format!("\\underset{{{under}}}{{{core}}}")
}

pub(crate) fn em(value: &Dim) -> f32 {
    f32::from_bits(value.to_ieee32_bits())
}

fn dim(value: f32) -> Dim {
    Dim::from_ieee32_bits(value.to_bits())
}

/// The operation of a marking colour, and its parameter.
fn operation(colour: &Color) -> Option<(u8, u8)> {
    let [r, g, b] = [colour.r, colour.g, colour.b];
    (r == 1
        && ((g == 2 && b != 3)
            || g == RAISE
            || (g == super::companion::MARK && (1..=12).contains(&b))
            || (g == FRACTION_RULE && b != 0)))
        .then_some((g, b))
}

/// Width, height and depth of `node` from its children again, after one of them changed.
fn refit(node: &mut MathBox) {
    let (width, height, depth) = match &node.content {
        BoxContent::HList(kids) => kids.iter().fold((0., 0f32, 0f32), |(w, h, d), kid| {
            (w + em(&kid.width), h.max(em(&kid.height) + em(&kid.shift)), d.max(em(&kid.depth) - em(&kid.shift)))
        }),
        BoxContent::Overlap(kids) => kids.iter().fold((0f32, 0f32, 0f32), |(w, h, d), kid| {
            (w.max(em(&kid.width)), h.max(em(&kid.height) + em(&kid.shift)), d.max(em(&kid.depth) - em(&kid.shift)))
        }),
        BoxContent::VList(kids) => {
            let Some(first) = kids.first() else { return };
            let depth = kids.iter().skip(1).fold(em(&first.depth), |d, kid| d + em(&kid.height) + em(&kid.depth));
            (kids.iter().fold(0f32, |w, kid| w.max(em(&kid.width))), em(&first.height), depth)
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => {
            (em(&inner.width), em(&inner.height), em(&inner.depth))
        }
        _ => return,
    };
    node.width = dim(width);
    node.height = dim(height);
    node.depth = dim(depth);
}

fn hlist(children: Vec<MathBox>) -> MathBox {
    let mut node = MathBox::hpack(children);
    refit(&mut node);
    node
}

/// The first vertical list in `node`, depth first.
fn first_vlist(node: &mut MathBox) -> Option<&mut MathBox> {
    if matches!(node.content, BoxContent::VList(_)) {
        return Some(node);
    }
    match &mut node.content {
        BoxContent::HList(kids) | BoxContent::Overlap(kids) => kids.iter_mut().find_map(first_vlist),
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => first_vlist(inner),
        BoxContent::Frame { inner, .. } => first_vlist(inner),
        _ => None,
    }
}

/// Refits every box on the way from `node` to its first vertical list, after that list changed.
fn refit_to_vlist(node: &mut MathBox) -> bool {
    let found = match &mut node.content {
        BoxContent::VList(_) => true,
        BoxContent::HList(kids) | BoxContent::Overlap(kids) => {
            kids.iter_mut().any(|kid| contains_vlist(kid) && refit_to_vlist(kid))
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => refit_to_vlist(inner),
        _ => false,
    };
    if found {
        refit(node);
    }
    found
}

fn contains_vlist(node: &MathBox) -> bool {
    match &node.content {
        BoxContent::VList(_) => true,
        BoxContent::HList(kids) | BoxContent::Overlap(kids) => kids.iter().any(contains_vlist),
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => contains_vlist(inner),
        BoxContent::Frame { inner, .. } => contains_vlist(inner),
        _ => false,
    }
}

/// A row gap of an environment: an empty box with only depth.
fn is_gap(node: &MathBox) -> bool {
    matches!(node.content, BoxContent::Empty) && em(&node.width) == 0. && em(&node.height) == 0.
}

/// TeX's distance of lines with `\jot` (in em of 10 pt): 12 pt from baseline to baseline, at least 1 pt between
/// the lines, and 3 pt more.
fn jot(list: &mut MathBox) {
    let BoxContent::VList(kids) = &mut list.content else { return };
    for index in 1..kids.len().saturating_sub(1) {
        let (Some(above), Some(below)) = (kids.get(index - 1), kids.get(index + 1)) else { continue };
        if !kids.get(index).is_some_and(is_gap) || is_gap(above) || is_gap(below) {
            continue;
        }
        let candidate = 1.5 - em(&above.depth) - em(&below.height);
        let gap = if candidate < 0.3 { 0.4 } else { candidate };
        if let Some(kid) = kids.get_mut(index) {
            kid.depth = dim(gap);
        }
    }
    refit(list);
}

/// Only the backend's pair separators participate in justification. The widest
/// row, including its equation number, sets the spare space for every row.
fn pair_gaps(node: &mut MathBox, aligned: bool, available: Option<f32>) {
    let Some(list) = first_vlist(node) else { return };
    let extra = available.map(|width| (width - em(&list.width)).max(0.));
    if let BoxContent::VList(rows) = &mut list.content {
        for row in rows {
            let BoxContent::HList(parts) = &mut row.content else { continue };
            // Numbered align rows wrap the actual row and its number in a three-part list.
            let body = if !aligned
                && parts.len() == 3
                && matches!(parts.get(1).map(|p| &p.content), Some(BoxContent::Kern(_)))
            {
                parts.first_mut()
            } else {
                None
            };
            if let Some(body) = body {
                set_row_gaps(body, 0, extra);
                refit(row);
            } else {
                set_row_gaps(row, usize::from(aligned), extra);
            }
        }
        refit(list);
    }
    refit_to_vlist(node);
}

fn set_row_gaps(row: &mut MathBox, offset: usize, extra: Option<f32>) {
    let BoxContent::HList(parts) = &mut row.content else { return };
    let separators = parts.iter_mut().skip(offset + 2).step_by(3);
    let count = separators.len();
    if count == 0 {
        return;
    }
    for part in separators {
        if matches!(part.content, BoxContent::Kern(_)) {
            let width = extra.map_or(0., |space| em(&part.width) + space / count as f32);
            *part = MathBox::kern(dim(width));
        }
    }
    refit(row);
}

/// The aligned backend gives its single column right alignment; center its padded cells instead.
fn center_display_stack(node: &mut MathBox) {
    let Some(list) = first_vlist(node) else { return };
    if let BoxContent::VList(rows) = &mut list.content {
        for row in rows {
            let BoxContent::HList(parts) = &mut row.content else { continue };
            let Some(cell) = parts.get_mut(1) else { continue };
            let BoxContent::HList(padded) = &mut cell.content else { continue };
            if padded.len() != 2 || !matches!(padded.first().map(|part| &part.content), Some(BoxContent::Kern(_))) {
                continue;
            }
            let Some(first) = padded.first_mut() else { continue };
            let half = first.width.clone() / Dim::from_i64(2);
            first.width = half.clone();
            padded.push(MathBox::kern(half));
            refit(cell);
            refit(row);
        }
        refit(list);
    }
    refit_to_vlist(node);
}

/// The ink of a glyph box, in em: left, bottom, right, top.
pub(crate) fn ink(node: &MathBox, font: &MathFont) -> Option<(f32, f32, f32, f32)> {
    let BoxContent::Glyph { glyph_id, scale, .. } = &node.content else { return None };
    let face = font.face();
    let rect = face.glyph_bounding_box(latex_rust::ttf_parser::GlyphId(*glyph_id))?;
    let unit = em(scale) / f32::from(face.units_per_em());
    Some((
        f32::from(rect.x_min) * unit,
        f32::from(rect.y_min) * unit,
        f32::from(rect.x_max) * unit,
        f32::from(rect.y_max) * unit,
    ))
}

/// The first glyph of `node` replaced by three dashes on its ink, from its left end to its right end.
fn dash(node: &mut MathBox, font: &MathFont) -> bool {
    if let Some((left, bottom, right, top)) = ink(node, font) {
        let width = em(&node.width);
        let gap = (right - left) / 8.;
        let piece = ((right - left - 2. * gap) / 3.).max(0.);
        let bar = || MathBox::rule(dim(piece), dim(top - bottom), Dim::zero()).with_shift(dim(bottom));
        let shift = node.shift.clone();
        *node = hlist(vec![
            MathBox::kern(dim(left)),
            bar(),
            MathBox::kern(dim(gap)),
            bar(),
            MathBox::kern(dim(gap)),
            bar(),
            MathBox::kern(dim(width - right)),
        ]);
        node.shift = shift;
        return true;
    }
    let found = match &mut node.content {
        BoxContent::HList(kids) | BoxContent::Overlap(kids) | BoxContent::VList(kids) => {
            kids.iter_mut().any(|kid| dash(kid, font))
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => dash(inner, font),
        _ => false,
    };
    if found {
        refit(node);
    }
    found
}

/// Hide only the rule of the fraction immediately enclosed by a marker. A fraction is an
/// overlap of numerator, rule and denominator; rows may wrap it in a one-child hlist.
fn hide_fraction_rule(node: &mut MathBox) -> bool {
    match &mut node.content {
        BoxContent::HList(kids) if kids.len() == 1 => kids.first_mut().is_some_and(hide_fraction_rule),
        BoxContent::Overlap(kids) if kids.len() == 3 => {
            let Some(rule) = kids.get_mut(1) else { return false };
            if !matches!(rule.content, BoxContent::Rule) {
                return false;
            }
            rule.content = BoxContent::Empty;
            true
        }
        _ => false,
    }
}

/// Resize the immediately marked fraction, leaving nested fractions untouched.
fn resize_fraction_rule(node: &mut MathBox, height: f32) -> bool {
    match &mut node.content {
        BoxContent::HList(kids) if kids.len() == 1 => {
            let changed = kids.first_mut().is_some_and(|kid| resize_fraction_rule(kid, height));
            if changed {
                refit(node);
            }
            changed
        }
        BoxContent::Overlap(kids) if kids.len() == 3 => {
            let Some(rule) = kids.get_mut(1) else { return false };
            if !matches!(rule.content, BoxContent::Rule) {
                return false;
            }
            let old = em(&rule.height);
            let extra = (height - old).max(0.) / 2.;
            rule.shift = dim(em(&rule.shift) + (old - height) / 2.);
            rule.height = dim(height);
            if let Some(num) = kids.first_mut() {
                num.shift = dim(em(&num.shift) + extra);
            }
            if let Some(den) = kids.get_mut(2) {
                den.shift = dim(em(&den.shift) - extra);
            }
            refit(node);
            true
        }
        _ => false,
    }
}

/// Does the marked operations in `node`; true when its size may have changed.
pub(crate) fn apply(node: &mut MathBox, font: &MathFont, available: Option<f32>) -> bool {
    let mut changed = false;
    match &mut node.content {
        BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
            for kid in kids {
                changed |= apply(kid, font, available);
            }
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => changed |= apply(inner, font, available),
        BoxContent::Frame { inner, .. } => changed |= apply(inner, font, available),
        _ => {}
    }
    if changed {
        refit(node);
    }
    let BoxContent::Color(colour, inner) = &mut node.content else { return changed };
    let Some((kind, code)) = operation(colour) else { return changed };
    let mut inner = std::mem::replace(inner.as_mut(), MathBox::empty());
    let outer = em(&node.shift);
    let mut result = match (kind, code) {
        (super::companion::MARK, id) => super::companion::draw(id, inner),
        (FRACTION_RULE, amount) => {
            resize_fraction_rule(&mut inner, f32::from(amount) / 1000.);
            inner
        }
        (RAISE, amount) => {
            // The color marker bypasses the row's italic correction for a single variable.
            // Compound rows and scripted bases already include their own correction.
            if let BoxContent::Glyph { ch, .. } = &inner.content
                && ch.is_alphabetic()
                && !inner.italic.is_zero()
            {
                let correction = MathBox::kern(inner.italic.clone());
                inner = hlist(vec![inner, correction]);
            }
            inner.shift = dim(em(&inner.shift) + (f32::from(amount) - 128.) / 100.);
            inner
        }
        (_, LLAP) => {
            let width = inner.width.clone();
            hlist(vec![MathBox::kern(-width), inner])
        }
        (_, RLAP) => {
            let width = inner.width.clone();
            hlist(vec![inner, MathBox::kern(-width)])
        }
        (_, CLAP) => {
            let half = inner.width.clone() / Dim::from_i64(2);
            hlist(vec![MathBox::kern(-half.clone()), inner, MathBox::kern(-half)])
        }
        (_, SMASH) => {
            let mut wrapped = hlist(vec![inner]);
            wrapped.height = Dim::zero();
            wrapped.depth = Dim::zero();
            wrapped
        }
        (_, SMASH_TOP) => {
            let mut wrapped = hlist(vec![inner]);
            wrapped.height = Dim::zero();
            wrapped
        }
        (_, DASH) => {
            dash(&mut inner, font);
            inner
        }
        (_, SCRIPT_STYLE) => take_script(&mut inner).unwrap_or(inner),
        (_, DISPLAY_STACK) => {
            center_display_stack(&mut inner);
            inner
        }
        (_, ALIGNAT | ALIGNEDAT | FLALIGN) => {
            if code != FLALIGN {
                pair_gaps(&mut inner, code == ALIGNEDAT, None);
            } else if let Some(width) = available.filter(|w| w.is_finite() && *w > 0.) {
                pair_gaps(&mut inner, false, Some(width));
            }
            inner
        }
        (_, TEXT_STYLE) => {
            let row = first_vlist(&mut inner).and_then(|list| match &mut list.content {
                BoxContent::VList(rows) => rows.first_mut().map(|row| std::mem::replace(row, MathBox::empty())),
                _ => None,
            });
            match row {
                Some(MathBox { content: BoxContent::HList(cells), .. }) => hlist(
                    cells
                        .into_iter()
                        .filter(|cell| !(matches!(cell.content, BoxContent::Rule) && em(&cell.width) == 0.))
                        .collect(),
                ),
                Some(other) => other,
                None => inner,
            }
        }
        (_, JOT) => {
            if let Some(list) = first_vlist(&mut inner) {
                jot(list);
                refit_to_vlist(&mut inner);
            }
            inner
        }
        (_, LAST_BASELINE) => {
            if let Some(list) = first_vlist(&mut inner)
                && let BoxContent::VList(rows) = &list.content
                && let Some(last) = rows.last()
                && rows.len() > 1
            {
                let lift = em(&list.depth) - em(&last.depth);
                list.shift = dim(em(&list.shift) + lift);
                refit_to_vlist(&mut inner);
            }
            inner
        }
        (_, FIRST_ROW) => {
            if let Some(list) = first_vlist(&mut inner) {
                let before = em(&list.depth);
                if let BoxContent::VList(rows) = &mut list.content {
                    rows.truncate(1);
                }
                refit(list);
                let removed = before - em(&list.depth);
                list.shift = dim(em(&list.shift) - removed);
                refit_to_vlist(&mut inner);
            }
            inner
        }
        (_, VANISH) => MathBox::empty(),
        (_, NO_FRACTION_RULE) => {
            hide_fraction_rule(&mut inner);
            inner
        }
        _ => inner,
    };
    result.shift = dim(outer + em(&result.shift));
    *node = result;
    true
}

/// Where the operations `UNDER` stand, from the top of `node` whose baseline lies at `parent` less its shift, in
/// em: the walk of `latex_rust`'s SVG renderer. `colour` picks the marker.
pub(crate) fn positions(node: &MathBox, parent: f32, colour: Color, out: &mut Vec<f32>) {
    let baseline = parent - em(&node.shift);
    match &node.content {
        BoxContent::HList(kids) | BoxContent::Overlap(kids) => {
            for kid in kids {
                positions(kid, baseline, colour, out);
            }
        }
        BoxContent::VList(kids) => {
            let mut below = 0.;
            for (index, kid) in kids.iter().enumerate() {
                let at = if index == 0 { baseline } else { baseline + below + em(&kid.height) };
                positions(kid, at, colour, out);
                below += if index == 0 { em(&kid.depth) } else { em(&kid.height) + em(&kid.depth) };
            }
        }
        BoxContent::Color(found, _) if *found == colour => out.push(baseline),
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => positions(inner, baseline, colour, out),
        BoxContent::Frame { inner, .. } => positions(inner, baseline, colour, out),
        _ => {}
    }
}

/// The colour that marks the top of the room under a numbered line.
pub(crate) const UNDER_COLOUR: Color = Color::rgb(1, 2, UNDER);

fn holds_marker(node: &MathBox) -> bool {
    match &node.content {
        BoxContent::Color(colour, _) if *colour == MARKER => true,
        BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => kids.iter().any(holds_marker),
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => holds_marker(inner),
        BoxContent::Frame { inner, .. } => holds_marker(inner),
        _ => false,
    }
}

fn under_mark() -> MathBox {
    MathBox {
        width: Dim::zero(),
        height: Dim::zero(),
        depth: Dim::zero(),
        italic: Dim::zero(),
        shift: Dim::zero(),
        content: BoxContent::Color(UNDER_COLOUR, Box::new(MathBox::empty())),
    }
}

fn room(depth: f32) -> MathBox {
    MathBox { depth: dim(depth), ..MathBox::empty() }
}

/// Where a marker was found: in a list that got room under its line, or with no list around it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Spread {
    None,
    Loose,
    Done,
}

fn spread_in(node: &mut MathBox, height: f32) -> Spread {
    let result = match &mut node.content {
        BoxContent::VList(kids) => {
            let mut found = false;
            let mut index = 0;
            while index < kids.len() {
                if kids.get(index).is_some_and(holds_marker) {
                    found = true;
                    kids.insert(index + 1, under_mark());
                    kids.insert(index + 2, room(height));
                    index += 3;
                } else {
                    index += 1;
                }
            }
            if found { Spread::Done } else { Spread::None }
        }
        BoxContent::HList(kids) | BoxContent::Overlap(kids) => {
            kids.iter_mut().map(|kid| spread_in(kid, height)).max().unwrap_or(Spread::None)
        }
        BoxContent::Color(colour, _) if *colour == MARKER => Spread::Loose,
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => spread_in(inner, height),
        _ => Spread::None,
    };
    if result == Spread::Done {
        refit(node);
    }
    result
}

/// `root` with room of `height` em under each line that holds a marker, and the tops of the rooms from its top.
pub(crate) fn spread(root: &MathBox, height: f32) -> (MathBox, Vec<f32>) {
    let mut node = root.clone();
    let mut tops = Vec::new();
    match spread_in(&mut node, height) {
        Spread::Done => positions(&node, em(&node.height), UNDER_COLOUR, &mut tops),
        Spread::Loose => {
            tops.push(em(&node.height) + em(&node.depth));
            node = MathBox::vpack(vec![node, under_mark(), room(height)]);
        }
        Spread::None => {}
    }
    (node, tops)
}
