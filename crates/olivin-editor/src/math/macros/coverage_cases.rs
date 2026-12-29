//! The families this branch added, met the way a note meets them.
//!
//! `measure_the_commands_of_mathjax` in `math.rs` gives every command of MathJax's list one of six argument
//! shapes (`{a}`, `{a}{b}`, `[a]{b}`, `{a}{b}{c}`, …) and writes to `target/mathjax-commands.tsv` the commands
//! that give an error with all of them: 1003 of the 1563 names of the list in the run that left that file.
//! That count measures the names the typesetter does not know, and it says nothing about the
//! families whose names it knows but whose arguments the shapes never fit: `\genfrac` takes six arguments, so
//! the check's shapes are refused whatever the family does, and `\splitfrac` reads the `[` of `[a]{b}` as its
//! second argument and draws a formula without an error.
//!
//! The cases below give each family that has arguments the arguments it really takes, inside the formula a note
//! would hold, and keep one name that is unknown on purpose as the control that the check can fail. They do not
//! repeat the sweeps of the modules themselves, which try every name of a family in `a \name b`.

use std::sync::Arc;

use crate::math::{Recipe, pass, typeset};

/// The TeX the typesetter reads for the first formula of a note that holds only `body` as display math.
fn resolved(body: &str) -> String {
    let note = format!("$$\n{body}\n$$");
    pass::run(&olivin_markdown::syntax(&note), &note)
        .first()
        .map(|formula| formula.source.to_string())
        .unwrap_or_default()
}

/// The width in em of that formula, or why it drew nothing.
fn renders(body: &str) -> Result<f32, String> {
    let source = resolved(body);
    if source.is_empty() {
        return Err(String::from("the note held no display formula"));
    }
    if source.starts_with(pass::ERROR) {
        return Err(source.get(1..).unwrap_or_default().to_owned());
    }
    match typeset(&Recipe { source: Arc::from(source), display: true }) {
        Ok(rendered) if rendered.width > 0. => Ok(rendered.width),
        Ok(_) => Err(String::from("nothing was drawn")),
        Err(reason) => Err(reason),
    }
}

#[test]
fn the_commands_of_more_than_two_arguments_render_with_their_own() {
    let mut errors = Vec::new();
    for (body, lowered) in [
        // The generator of fractions: the default rule, no rule, and a pair of delimiters around no rule.
        (r"\genfrac{}{}{}{}{n}{k}", r"\frac{n}{k}"),
        (r"\genfrac{}{}{0pt}{}{n}{k}", r"\textcolor[RGB]{1,2,16}{\frac{n}{k}}"),
        (r"\genfrac{(}{)}{0pt}{}{n}{k}", r"\left(\textcolor[RGB]{1,2,16}{\frac{n}{k}}\right)"),
        // The two rows the split fractions stack.
        (r"\splitfrac{a+b}{c+d}", r"\begin{matrix}a+b\\c+d\end{matrix}"),
        (r"\splitdfrac{\alpha}{\beta}", r"\begin{matrix}\alpha\\\beta\end{matrix}"),
        // The scripts a prescript writes before its base, and the one it leaves empty.
        (r"\prescript{14}{6}{\mathrm{C}}", r"{{}^{14}_{6}\mathrm{C}}"),
        (r"\prescript{}{2}{H}", r"{{}_{2}H}"),
    ] {
        let source = resolved(body);
        if !source.contains(lowered) {
            errors.push(format!("{body} gave {source:?}, which does not hold {lowered:?}"));
            continue;
        }
        if let Err(reason) = renders(body) {
            errors.push(format!("{body} failed with {reason}"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn the_families_of_the_branch_meet_in_one_formula() {
    let mut errors = Vec::new();
    for body in [
        // A colon relation, a limit of a projective system, a negated relation, a space, an integral.
        r"\sum_{i\in I} A_i \coloneqq \projlim_{n} X_n \nleqq \int_0^1 f \thinspace dx",
        // A double colon, the limit of an inductive system, a colon followed by an approximation.
        r"A \dblcolon B \varinjlim_{i} C_i \colonapprox \varlimsup_{n} x_n",
        // The double colon on the right, an operator with its index, a negated inclusion, a thin negative space.
        r"x \eqqcolon \injlim_{j} B_j \nsubseteqq y \negmedspace z",
    ] {
        if let Err(reason) = renders(body) {
            errors.push(format!("{body} failed with {reason}"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

#[test]
fn the_shape_the_historical_check_tried_says_nothing_about_arity() {
    // A colon relation takes no argument, so the check's own shape renders once the name is known.
    assert!(renders(r"\coloneqq{a}[b]{c} x").is_ok(), "a colon relation between letters");
    // A split fraction reads `[` as a whole argument, so the check's shape draws something and reports nothing.
    assert!(renders(r"\splitfrac{a}[b]{c} x").is_ok(), "a stack of `a` and `[`");
    // The generator needs six arguments, so the check's shape is refused: by the pass, not because of the name.
    let reason = renders(r"\genfrac{a}[b]{c} x").expect_err("six arguments are more than the check writes");
    assert!(reason.contains("genfrac"), "{reason}");
    assert!(!reason.contains("unknown command"), "the name is not what is missing: {reason}");
}

#[test]
fn a_name_the_math_font_cannot_draw_is_still_an_error() {
    // The control: `\textbaht` stays unknown because the math font holds no baht sign, so the pass leaves the
    // name to the typesetter, which refuses it. Every check above would fail the same way if it lost its mark.
    let source = resolved(r"\textbaht");
    assert!(!source.starts_with(pass::ERROR), "the pass knows the name: {source:?}");
    let reason = renders(r"\textbaht").expect_err("the math font holds no baht sign");
    assert!(reason.contains("textbaht"), "{reason}");
}
