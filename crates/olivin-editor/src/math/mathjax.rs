//! Offline fallback for TeX extensions and fonts beyond the native layout engine.
//! Only the bundled program is evaluated. Formula text is a string argument.
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use rquickjs_core::{Context, Function, Object, Runtime};

use super::{Formula, ROOM, Recipe, pass};

const MAX_SOURCE: usize = 64 * 1024;
const MAX_PROGRAM: u64 = 12 * 1024 * 1024;
const MAX_MEMORY: usize = 96 * 1024 * 1024;
const PROGRAM: &[u8] = include_bytes!("mathjax/mathjax.js.gz");

struct Drawing {
    bounds: Vec<f32>,
    rows: Vec<f32>,
    under: Vec<f32>,
    body: String,
    expanded: String,
}

fn context() -> Option<Context> {
    let mut program = Vec::new();
    GzDecoder::new(PROGRAM).take(MAX_PROGRAM).read_to_end(&mut program).ok()?;
    let runtime = Runtime::new().ok()?;
    runtime.set_memory_limit(MAX_MEMORY);
    runtime.set_max_stack_size(512 * 1024);
    let context = Context::full(&runtime).ok()?;
    context.with(|ctx| ctx.eval::<(), _>(program)).ok()?;
    Some(context)
}

fn draw(recipe: &Recipe) -> Option<Drawing> {
    // All background batches share a single bounded heap. There are no host
    // callbacks, module loader, DOM, file handles or network APIs in the realm.
    static ENGINE: Mutex<Option<(Context, u16)>> = Mutex::new(None);
    let mut engine = ENGINE.lock().ok()?;
    if engine.is_none() {
        *engine = Some((context()?, 0));
    }
    let (context, uses) = engine.as_mut()?;
    *uses = uses.saturating_add(1);
    let deadline = Instant::now() + Duration::from_millis(750);
    context.runtime().set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let result = context.with(|ctx| -> rquickjs_core::Result<Drawing> {
        let render: Function<'_> = ctx.globals().get("render")?;
        let value: Object<'_> = render.call((recipe.source.as_ref(), recipe.display)).inspect_err(|error| {
            if error.is_exception() {
                let _ = ctx.catch();
            }
        })?;
        Ok(Drawing {
            bounds: value.get("box")?,
            body: value.get("body")?,
            rows: value.get("rows")?,
            under: value.get("under")?,
            expanded: value.get("expanded")?,
        })
    });
    context.runtime().set_interrupt_handler(None);
    if Instant::now() >= deadline {
        *engine = None;
        return None;
    }
    // A parse error can leave cyclic references between MathJax nodes. Keep
    // headroom for the next drawing even after many incomplete edits.
    if (*uses).is_multiple_of(32) {
        context.runtime().run_gc();
        if context.runtime().memory_usage().malloc_size > (MAX_MEMORY * 2 / 3) as i64 {
            *engine = None;
        }
    }
    result.ok()
}

/// Native text fields otherwise print unknown text commands literally.
pub(super) fn prefers(source: &str) -> bool {
    if !source.contains('\\') {
        return false;
    }
    [
        r"\txtbb",
        r"\txtbfbb",
        r"\textbb",
        r"\textbfbb",
        r"\itextbb",
        r"\jtextbb",
        r"\itextbfbb",
        r"\jtextbfbb",
        r"\begin{prooftree}",
    ]
    .iter()
    .any(|name| source.contains(name))
        || (source.contains(r"\text{")
            && [r"\.", r"\`", r"\'", r#"\""#, r"\^", r"\~", r"\emph{", r"\u{", r"\v{"]
                .iter()
                .any(|name| source.contains(name)))
}

pub(super) fn typeset(recipe: &Recipe) -> Option<Formula> {
    if recipe.source.starts_with(pass::ERROR) || recipe.source.len() > MAX_SOURCE || !recipe.source.contains('\\') {
        return None;
    }
    let drawing = stacker::maybe_grow(1024 * 1024, 4 * 1024 * 1024, || draw(recipe))?;
    let &[left, top, width, height] = drawing.bounds.as_slice() else { return None };
    if ![left, top, width, height].iter().all(|n| n.is_finite() && n.abs() < 1e8)
        || width < 0.
        || height < 0.
        || drawing.body.is_empty()
        || drawing.rows.len() != drawing.under.len()
        || !drawing.rows.iter().chain(&drawing.under).all(|n| n.is_finite())
    {
        return None;
    }
    // MathJax uses 1000 SVG units per em, with y = 0 on the baseline. The
    // native exporter expects points and an origin at the top left.
    let width = width / 1000.;
    let above = (-top / 1000.).max(0.);
    let below = ((height + top) / 1000.).max(0.);
    let make = |body: &str, spread: bool| {
        let gap = if spread { ROOM } else { 0. };
        let below = below + gap * drawing.rows.len() as f32;
        let height = above + below;
        let offset = |(i, value): (usize, &f32)| value / 1000. + gap * i as f32;
        let rows = drawing.rows.iter().enumerate().map(offset).collect();
        let under = if spread { drawing.under.iter().enumerate().map(offset).collect() } else { Vec::new() };
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}pt" height="{height}pt" viewBox="0 0 {width} {height}"><g fill="#000000"><g transform="translate(0 {above}) scale(0.001) translate({} 0)">{body}</g></g></svg>"##,
            -left
        );
        Formula { svg, width, above, below, rows, under, spread: None }
    };
    let mut formula = make(&drawing.body, false);
    if !drawing.rows.is_empty() {
        formula.spread = Some(Box::new(make(&drawing.expanded, true)));
    }
    Some(formula)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{typeset, usvg};

    fn render(tex: &str) -> Formula {
        let note = format!("$$\n{tex}\n$$");
        let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
        let source = resolved.first().expect("display").source.clone();
        let formula = typeset(&Recipe { source, display: true }).unwrap_or_else(|e| panic!("{tex}: {e}"));
        let tree = usvg::Tree::from_str(&formula.svg, &usvg::Options::default()).expect("valid SVG");
        assert!(
            formula.width > 0. && formula.above + formula.below > 0. && tree.root().bounding_box().width() > 0.,
            "{tex}"
        );
        assert!(!formula.svg.contains("data-latex"));
        formula
    }

    #[test]
    fn extended_fonts_produce_distinct_paths_in_math_and_text() {
        let regular = render(r"\bbalpha");
        assert_ne!(regular.svg, render(r"\bfbbalpha").svg);
        assert!(regular.svg.contains("<path"));
        assert_eq!(regular.svg, render(r"\txtbbalpha").svg);
        assert_eq!(regular.svg, render(r"\text{\txtbbalpha}").svg);
        render(r"\mathds{1}+\mathbbm{R}+\bfbbOmega");
    }

    #[test]
    fn extra_commands_render_in_notes_without_loading_external_content() {
        for tex in [r"\units{m}", r"\mhchemBondDTD", r"\uplus", r"\overbracket{abc}", r"\bbLparen x\bbRparen"] {
            render(tex);
        }
        for tex in [r"\notAnOlivineCommand", r"\require{texhtml}"] {
            assert!(super::typeset(&Recipe { source: tex.into(), display: true }).is_none(), "{tex}");
        }
    }

    #[test]
    fn an_extended_formula_preserves_row_tags_and_their_extra_room() {
        let formula = render(r"\begin{align}x&=\bbalpha\tag{1}\\y&=\bfbbGamma\tag{2}\end{align}");
        assert_eq!(formula.rows.len(), 2);
        let spread = formula.spread.expect("wrapped tags");
        assert_eq!(spread.under.len(), 2);
        assert!(spread.rows[0] < spread.under[0] && spread.rows[1] > spread.under[0] + ROOM);
        assert!((spread.below - formula.below - 2. * ROOM).abs() < 0.001);
    }

    #[test]
    fn macros_and_failures_do_not_escape_an_individual_formula() {
        let raw = |tex: &str| super::typeset(&Recipe { source: tex.into(), display: false });
        assert!(raw(r"\newcommand{\localOnly}{\bbalpha}\localOnly").is_some());
        assert!(raw(r"\localOnly").is_none());
        assert!(raw(&format!("\\bbalpha{}", "a".repeat(MAX_SOURCE))).is_none());
        assert!(raw(r"\bbalpha").is_some());
    }

    #[test]
    fn both_blackboard_alphabets_have_all_their_note_commands() {
        let mut count = 0;
        for line in include_str!("mathjax_commands.txt").lines() {
            let Some((name, family @ ("bboldx" | "text-bboldx"))) = line.split_once('\t') else { continue };
            let argument = if matches!(name, r"\mathbfbb" | r"\textbb" | r"\textbfbb") { "{R}" } else { "" };
            let mut source = format!("{name}{argument}");
            if family == "text-bboldx" {
                source = format!(r"\text{{{source}}}");
            }
            assert!(render(&source).svg.contains("<path"), "{name}");
            count += 1;
        }
        assert_eq!(count, 179);
    }

    #[test]
    fn proof_commands_render_with_their_premises_and_rule_styles() {
        let proof = |body: &str| render(&format!(r"\begin{{prooftree}}{body}\end{{prooftree}}")).svg;
        let mut count = 0;
        for line in include_str!("mathjax_commands.txt").lines() {
            let Some((name, "bussproofs")) = line.split_once('\t') else { continue };
            let arity = match name {
                r"\AXC" | r"\Axiom" | r"\AxiomC" => Some(0),
                r"\UIC" | r"\UnaryInf" | r"\UnaryInfC" => Some(1),
                r"\BIC" | r"\BinaryInf" | r"\BinaryInfC" => Some(2),
                r"\TIC" | r"\TrinaryInf" | r"\TrinaryInfC" => Some(3),
                r"\QuaternaryInf" | r"\QuaternaryInfC" => Some(4),
                r"\QuinaryInf" | r"\QuinaryInfC" => Some(5),
                _ => None,
            };
            let text = if let Some(n) = arity {
                let (premise, result) =
                    if name.ends_with('C') { (r"\AXC{A}", "{B}") } else { (r"\Axiom$A\fCenter B$", r"$B\fCenter C$") };
                format!("{}{name}{result}", premise.repeat(n))
            } else {
                let arg = if matches!(name, r"\LL" | r"\RL" | r"\LeftLabel" | r"\RightLabel") { "{r}" } else { "" };
                format!(r"\AXC{{A}}{name}{arg}\UIC{{B}}")
            };
            let svg = proof(&text);
            assert!(svg.contains("<path"), "{name}");
            if name.to_ascii_lowercase().contains("dashed") {
                assert!(svg.contains("stroke-dasharray"), "{name}");
            }
            count += 1;
        }
        assert_eq!(count, 33);
        assert_ne!(proof(r"\AXC{A}\rootAtTop\UIC{B}"), proof(r"\AXC{A}\rootAtBottom\UIC{B}"));
    }

    #[test]
    fn a_formula_can_only_request_bundled_packages_and_local_font_options() {
        let raw = |tex: &str| super::typeset(&Recipe { source: tex.into(), display: false });
        assert!(raw(r"\require{ams}\bbalpha").is_some());
        assert!(raw(r"\require{texhtml}x").is_none());
        assert!(raw(r"\setOptions{maxBuffer=20000000}\bbalpha").is_none());
        let regular = raw(r"\bbalpha").unwrap().svg;
        let bold = raw(r"\setOptions[bboldx]{bfbb=true}\bbalpha").unwrap().svg;
        assert_ne!(regular, bold);
        assert_eq!(regular, raw(r"\bbalpha").unwrap().svg);
    }

    #[test]
    fn alignment_commands_dimensions_and_text_accents_have_their_required_context() {
        for source in [
            r"\begin{align}\Aboxed{x&=y}\end{align}",
            r"\text{\.{a} \v{s} \emph{ok}}",
            r"\mhchemxrightarrow{abc}+\celsius+\perthousand",
            r"\mathbfsf{a}+\mathsfit{b}",
            r"\begin{array}{cc}a&b\\\hdashline c&d\end{array}",
            r"\left(\root 3\of{x}\middle|y\right)",
            r"a \hskip 1em b\mkern 3mu c",
            r"\unicode{945}+\U{03B2}",
        ] {
            render(source);
        }
    }

    #[test]
    fn incomplete_edits_do_not_exhaust_the_next_formula() {
        for _ in 0..512 {
            let _ = super::typeset(&Recipe { source: r"\root 3".into(), display: true });
        }
        let formula = render(r"\txtbbalpha+\symbf{z}+\uplus");
        assert!(formula.svg.contains("<path"));
    }
    #[test]
    fn declarations_spacing_and_alignment_use_legal_tex_arguments() {
        let cases = [
            r#"\text{\.{a} \'{e} \`{e} \‘{e} \’{a} \"{o} \^{o} \~{n} \u{c} \v{s} \emph{x}}"#,
            r#"{a\above 1pt b}"#,
            r#"{a\abovewithdelims()1pt b}"#,
            r#"{a\atopwithdelims()b}"#,
            r#"{a\overwithdelims()b}"#,
            r#"\begin{align}\Aboxed{x&=y}\end{align}"#,
            r#"\adjustlimits\lim_{a}\sup_{b}"#,
            r#"\begin{align}a&=b\\\ArrowBetweenLines c&=d\end{align}"#,
            r#"\begin{array}{c}\breakAlign{c}{t}x\end{array}"#,
            r#"\buildrel a\over ="#,
            r#"\begin{array}{cc}\rowcolor{red}a&b\\\cellcolor{blue}c&d\end{array}"#,
            r#"\begin{array}{cc}\columncolor{blue}x&y\end{array}"#,
            r#"\char"03B1+\U{03B2}+\unicode{945}"#,
            r#"\begin{matrix}a\cr b\end{matrix}"#,
            r#"\DeclareMathOperator{\myop}{myop}\myop(x)"#,
            r#"\DeclarePairedDelimiter{\myabs}{|}{|}\myabs{x}"#,
            r#"\DeclarePairedDelimiterX{\myabs}[1]{(}{)}{#1}\myabs{x}"#,
            r#"\DeclarePairedDelimiterXPP{\myabs}[1]{a}{(}{)}{b}{#1}\myabs{x}"#,
            r#"\DeclarePairedDelimitersXPP{\myabs}[1]{a}{(}{)}{b}{#1}\myabs{x}"#,
            r#"\def\myx{x}\myx"#,
            r#"\definecolor{purple}{RGB}{100,0,100}\textcolor{purple}{x}"#,
            r#"\begingroup\gdef\myx{x}\endgroup\myx"#,
            r#"\global\def\myx{x}\myx"#,
            r#"\genfrac{(}{)}{0pt}{2}{x}{y}"#,
            r#"\begin{array}{cc}\hfil x&y\hfill\\\hline a&b\\\hdashline\hfilll c&d\end{array}"#,
            r#"\hsize 10em x"#,
            r#"x\hskip 1em y\hspace{1em}z\kern 1pt w"#,
            r#"\left(x\middle|y\right)"#,
            r#"\sqrt[\leftroot{1}\uproot{1}3]{x}"#,
            r#"\let\myx=\alpha\myx"#,
            r#"\lower 1pt {x}+\raise 1pt {y}"#,
            r#"\MakeAboxedCommand\mybox\boxed\begin{align}\mybox{x&=y}\end{align}"#,
            r#"\mathtoolsset{centercolon=true}x:y"#,
            r#"\minCDarrowheight 1em \minCDarrowwidth 2em x"#,
            r#"x\mkern 2mu y\mskip 2mu z\mspace{2mu}w"#,
            r#"\mmlToken{mi}{x}"#,
            r#"\begin{align}\MoveEqLeft x+y\\a&=b\end{align}"#,
            r#"\moveleft 1em {x}+\moveright 1em {y}"#,
            r#"\begin{align}x&=y\\\MTFlushSpaceAbove a&=b\MTFlushSpaceBelow\end{align}"#,
            r#"\newcommand{\myx}{a}\renewcommand{\myx}{b}\myx"#,
            r#"\Newextarrow{\myarrow}{10,10}{0x2192}\myarrow{go}"#,
            r#"\parbox{3em}{hi}"#,
            r#"\require{ams}\setOptions[bboldx]{bfbb=true}\bbalpha"#,
            r#"\root 3\of{x}"#,
            r#"\rule{1em}{1pt}+\Rule{1em}{1pt}{0pt}+a\Space{1em}{0em}{0em}b"#,
            r#"\begin{multline}\shoveleft{a}\\\shoveright{b}\end{multline}"#,
            r#"\skew{2}{\hat}{x}"#,
            r#"\newtagform{mytag}{[}{]}\usetagform{mytag} x"#,
            r#"\verb|xy|"#,
            r#"\xmathstrut{0.1}x"#,
        ];
        let mut failures = Vec::new();
        for tex in cases {
            let note = format!("$$\n{tex}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let source = resolved.first().expect("display").source.clone();
            match typeset(&Recipe { source, display: true }) {
                Ok(formula) if formula.width > 0. && formula.svg.contains("<path") => {}
                Ok(_) => failures.push(format!("{tex}: no visible output")),
                Err(reason) => failures.push(format!("{tex}: {reason}")),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn actions_and_annotations_export_only_the_visible_formula() {
        for tex in [
            r"\href{https://example.test/}{x}",
            r"\style{color:red}{x}",
            r"\class{private}{x}",
            r"\cssId{private}{x}",
            r"\data{private=1}{x}",
            r"\mathtip{x}{hidden}",
            r"\texttip{x}{hidden}",
            r"\toggle{x}{hidden}\endtoggle",
        ] {
            let formula = render(tex);
            assert!(formula.svg.contains("<path"), "{tex}");
            for forbidden in ["<a ", "href=", "example.test", "style=", "private", "hidden", "onclick"] {
                assert!(!formula.svg.contains(forbidden), "{tex}: {forbidden}");
            }
        }
    }
}
