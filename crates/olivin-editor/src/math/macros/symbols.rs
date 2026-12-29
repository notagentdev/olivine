//! Additional symbol names with glyphs in the bundled STIX Two Math font.
//!
//! The text companion characters are the characters their names describe, written as the
//! typesetter can read them. A name whose character the font has no glyph for stays as it is,
//! because an empty box would say less than the name.
//!
//! Thirteen text companion names have a character of their own in Unicode and still no glyph in
//! STIX Two Math, so they stay names: `textbaht`, `textcolonmonetary`, `textcompwordmark`,
//! `textcopyleft`, `textgravedbl`, `textguarani`, `textinterrobang`, `textinterrobangdown`,
//! `textlquill`, `textnaira`, `textpeso`, `textrquill` and `textwon`. They are listed with the
//! character each one would need in the test
//! `the_text_companion_names_without_a_glyph_stay_names`, and a second test reads the bundled
//! font to hold that list to it. `textcompwordmark` is the mark TeX prints as nothing at all (its
//! whole work is to stop a ligature): it is invisible by design and has no code point of its own,
//! so it stays a name too rather than becoming an empty replacement that deletes what the author
//! wrote.

/// TeX keeps upright Greek separate from ordinary math letters.
pub(super) fn replacement(name: &str) -> Option<&'static str> {
    Some(match name {
        "backprime" => "‵",
        "Bbbk" => "𝕜",
        "beth" => "ℶ",
        "bigstar" => "★",
        "blacklozenge" => "⧫",
        "blacksquare" => "■",
        "blacktriangle" => "▴",
        "blacktriangledown" => "▾",
        "Box" | "square" => "□",
        "checkmark" => "✓",
        "circledS" => "Ⓢ",
        "complement" => "∁",
        "daleth" => "ℸ",
        "diagdown" => "╲",
        "diagup" => "╱",
        "Diamond" => "◇",
        "digamma" => "ϝ",
        "eth" => "ð",
        "Finv" => "Ⅎ",
        "Game" => "⅁",
        "gimel" => "ℷ",
        "hslash" => "ℏ",
        "lozenge" => "◊",
        "maltese" => "✠",
        "measuredangle" => "∡",
        "mho" => "℧",
        "nexists" => "∄",
        "sphericalangle" => "∢",
        "triangledown" => "▿",
        "varkappa" => "ϰ",
        "varnothing" => "∅",
        "vartriangle" => "▵",
        "Doteq" => "≑",
        "doublecap" => "⋒",
        "doublecup" => "⋓",
        "gggtr" => "⋙",
        "gnapprox" => "⪊",
        "gneq" => "⪈",
        "gneqq" => "≩",
        "gnsim" => "⋧",
        "iiiint" => "⨌",
        "llcorner" => "⌞",
        "llless" => "⋘",
        "lnapprox" => "⪉",
        "lneq" => "⪇",
        "lneqq" => "≨",
        "lnsim" => "⋦",
        "lrcorner" => "⌟",
        "precnapprox" => "⪹",
        "precneqq" => "⪵",
        "precnsim" => "⋨",
        "smallsetminus" => "∖",
        "succnapprox" => "⪺",
        "succneqq" => "⪶",
        "succnsim" => "⋩",
        "supsetneq" => "⊋",
        "textacutedbl" => "˝",
        "textasciiacute" => "´",
        "textasciibreve" => "˘",
        "textasciicaron" => "ˇ",
        "textasciicircum" => r"\text{\textasciicircum}",
        "textasciidieresis" => "¨",
        "textasciimacron" => "¯",
        "textasciitilde" => r"\text{\textasciitilde}",
        "textasteriskcentered" | "textborn" => "∗",
        "textbackslash" => r"\text{\textbackslash}",
        "textbar" => "|",
        "textbardbl" => "‖",
        "textbigcircle" => "◯",
        "textblank" => "␢",
        "textbraceleft" => r"\text{\{}",
        "textbraceright" => r"\text{\}}",
        "textbrokenbar" => "¦",
        "textbullet" => "•",
        "textcelsius" => "℃",
        "textcent" | "textcentoldstyle" => "¢",
        "textcircledP" => "℗",
        "textcopyright" => "©",
        "textcurrency" => "¤",
        "textdagger" | "textdied" => "†",
        "textdaggerdbl" => "‡",
        "textdegree" => "°",
        "textdiscount" => "⁒",
        "textdiv" => "÷",
        "textdivorced" => "⚮",
        "textdollar" | "textdollaroldstyle" => r"\text{\$}",
        "textdong" => "₫",
        "textdownarrow" => "↓",
        "textellipsis" => "…",
        "textemdash" => "—",
        "textendash" => "–",
        "textestimated" => "℮",
        "texteuro" => "€",
        "textexclamdown" => "¡",
        "textflorin" => "ƒ",
        "textfractionsolidus" => "⁄",
        "textgreater" => ">",
        "textlangle" => "⟨",
        "textlbrackdbl" => "⟦",
        "textleftarrow" => "←",
        "textless" => "<",
        "textlira" => "₤",
        "textlnot" => "¬",
        "textmarried" => "⚭",
        "textmho" => "℧",
        "textminus" => "−",
        "textmu" => "µ",
        "textmusicalnote" => "♪",
        "textnumero" => "№",
        "textohm" => "Ω",
        "textonehalf" => "½",
        "textonequarter" => "¼",
        "textonesuperior" => "¹",
        "textopenbullet" => "◦",
        "textordfeminine" => "ª",
        "textordmasculine" => "º",
        "textparagraph" => "¶",
        "textperiodcentered" => "·",
        "textpertenthousand" => "‱",
        "textperthousand" => "‰",
        "textpm" => "±",
        "textquestiondown" => "¿",
        "textquotedblleft" => "“",
        "textquotedblright" => "”",
        "textquoteleft" => "‘",
        "textquoteright" => "’",
        "textrangle" => "⟩",
        "textrbrackdbl" => "⟧",
        "textrecipe" => "℞",
        "textreferencemark" => "※",
        "textregistered" | "circledR" => "®",
        "textrightarrow" => "→",
        "textsection" => "§",
        "textservicemark" => "℠",
        "textsterling" => "£",
        "textsurd" => "√",
        "textthreequarters" => "¾",
        "textthreesuperior" => "³",
        "texttildelow" => "˷",
        "texttimes" => "×",
        "texttrademark" => "™",
        "texttwosuperior" => "²",
        "textunderscore" => r"\text{\_}",
        "textuparrow" => "↑",
        "textvisiblespace" => "␣",
        "textyen" | "yen" => "¥",
        // An old-style figure is the digit itself; its shape belongs to the font.
        "textzerooldstyle" => "0",
        "textoneoldstyle" => "1",
        "texttwooldstyle" => "2",
        "textthreeoldstyle" => "3",
        "textfouroldstyle" => "4",
        "textfiveoldstyle" => "5",
        "textsixoldstyle" => "6",
        "textsevenoldstyle" => "7",
        "texteightoldstyle" => "8",
        "textnineoldstyle" => "9",
        "ulcorner" => "⌜",
        "upalpha" => r"\mathrm{α}",
        "upbeta" => r"\mathrm{β}",
        "upchi" => r"\mathrm{χ}",
        "updelta" => r"\mathrm{δ}",
        "Updelta" => r"\mathrm{Δ}",
        "upepsilon" => r"\mathrm{ϵ}",
        "upeta" => r"\mathrm{η}",
        "upgamma" => r"\mathrm{γ}",
        "Upgamma" => r"\mathrm{Γ}",
        "upiota" => r"\mathrm{ι}",
        "upkappa" => r"\mathrm{κ}",
        "uplambda" => r"\mathrm{λ}",
        "Uplambda" => r"\mathrm{Λ}",
        "upmu" => r"\mathrm{μ}",
        "upnu" => r"\mathrm{ν}",
        "upomega" => r"\mathrm{ω}",
        "Upomega" => r"\mathrm{Ω}",
        "upomicron" => r"\mathrm{ο}",
        "upphi" => r"\mathrm{ϕ}",
        "Upphi" => r"\mathrm{Φ}",
        "uppi" => r"\mathrm{π}",
        "Uppi" => r"\mathrm{Π}",
        "uppsi" => r"\mathrm{ψ}",
        "Uppsi" => r"\mathrm{Ψ}",
        "uprho" => r"\mathrm{ρ}",
        "upsigma" => r"\mathrm{σ}",
        "Upsigma" => r"\mathrm{Σ}",
        "uptau" => r"\mathrm{τ}",
        "uptheta" => r"\mathrm{θ}",
        "Uptheta" => r"\mathrm{Θ}",
        "upupsilon" => r"\mathrm{υ}",
        "Upupsilon" => r"\mathrm{Υ}",
        "upvarepsilon" => r"\mathrm{ε}",
        "upvarphi" => r"\mathrm{φ}",
        "upvarpi" => r"\mathrm{ϖ}",
        "upvarrho" => r"\mathrm{ϱ}",
        "upvarsigma" => r"\mathrm{ς}",
        "upvartheta" => r"\mathrm{ϑ}",
        "upxi" => r"\mathrm{ξ}",
        "Upxi" => r"\mathrm{Ξ}",
        "upzeta" => r"\mathrm{ζ}",
        "urcorner" => "⌝",
        "varDelta" => r"\mathit{Δ}",
        "varGamma" => r"\mathit{Γ}",
        "varLambda" => r"\mathit{Λ}",
        "varOmega" => r"\mathit{Ω}",
        "varPhi" => r"\mathit{Φ}",
        "varPi" => r"\mathit{Π}",
        "varpropto" => "∝",
        "varPsi" => r"\mathit{Ψ}",
        "varSigma" => r"\mathit{Σ}",
        "varTheta" => r"\mathit{Θ}",
        "varUpsilon" => r"\mathit{Υ}",
        "varXi" => r"\mathit{Ξ}",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Recipe, macros::Macros, pass, typeset};

    #[test]
    fn supplemental_symbols_produce_nonempty_glyphs_in_the_note() {
        let mut upright = 0;
        for line in include_str!("../mathjax_commands.txt").lines() {
            let Some((command, package)) = line.split_once('\t') else { continue };
            let Some(name) = command.strip_prefix('\\') else { continue };
            if package == "upgreek" {
                assert!(replacement(name).is_some(), "{name}");
                upright += 1;
            }
            if replacement(name).is_none() {
                continue;
            }
            let note = format!("$$\n{command}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let formula = typeset(&Recipe { source: resolved[0].source.clone(), display: true })
                .unwrap_or_else(|error| panic!("{command}: {error}"));
            assert!(formula.width > 0. && formula.above + formula.below > 0., "{command}");
            assert!(formula.svg.contains("path"), "{command}");
        }
        assert_eq!(upright, 41);
    }

    #[test]
    fn upright_greek_uses_the_roman_glyphs_not_italic_variants() {
        let font = latex_rust::MathFont::stix_two_math().expect("the bundled math font");
        for (command, character) in [("upalpha", 'α'), ("Upgamma", 'Γ'), ("upvarepsilon", 'ε')] {
            assert!(font.glyph(character).is_ok(), "{command}: missing {character}");
            let render = |source: &str| {
                let mut macros = Macros::default();
                let source = macros.expand(source).expect("macro expansion");
                typeset(&Recipe { source: source.into(), display: true }).expect("rendering").svg
            };
            let upright = render(&format!(r"\{command}"));
            assert_eq!(upright, render(&format!(r"\mathrm{{{character}}}")), "{command}");
            assert_ne!(upright, render(&format!(r"\mathit{{{character}}}")), "{command}");
        }
    }

    #[test]
    fn supplemental_symbols_respect_control_words_and_user_definitions() {
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\upalpha x\upalphaX\Upomega").unwrap(), r"\mathrm{α}x\upalphaX\mathrm{Ω}");
        assert_eq!(macros.expand(r"\text{20\textdegree C}").unwrap(), r"\text{20°C}");
        assert_eq!(macros.expand(r"\\upalpha").unwrap(), r"\\upalpha");
        assert_eq!(macros.expand(r"\renewcommand{\upalpha}{Q}\upalpha").unwrap(), "Q");
        assert_eq!(macros.expand(r"\upalpha").unwrap(), "Q");
    }

    /// The text companion characters of Unicode for the names that have no mapping. What the font
    /// cannot draw, the note author's name keeps.
    const WITHOUT_A_GLYPH: &[(&str, char)] = &[
        ("textbaht", '\u{e3f}'),             // Thai currency symbol baht
        ("textcolonmonetary", '\u{20a1}'),   // colon sign
        ("textcompwordmark", '\u{2060}'),    // word joiner: the invisible mark
        ("textcopyleft", '\u{1f12f}'),       // copyleft symbol
        ("textgravedbl", '\u{2f5}'),         // modifier letter middle double grave accent
        ("textguarani", '\u{20b2}'),         // guarani sign
        ("textinterrobang", '\u{203d}'),     // interrobang
        ("textinterrobangdown", '\u{2e18}'), // inverted interrobang
        ("textlquill", '\u{2045}'),          // left square bracket with quill
        ("textnaira", '\u{20a6}'),           // naira sign
        ("textpeso", '\u{20b1}'),            // peso sign
        ("textrquill", '\u{2046}'),          // right square bracket with quill
        ("textwon", '\u{20a9}'),             // won sign
    ];

    #[test]
    fn the_text_companion_names_without_a_glyph_stay_names() {
        let mut unmapped = Vec::new();
        for line in include_str!("../mathjax_commands.txt").lines() {
            let Some((command, package)) = line.split_once('\t') else { continue };
            if package != "textcomp" {
                continue;
            }
            let Some(name) = command.strip_prefix('\\') else { continue };
            if replacement(name).is_none() {
                unmapped.push(name);
            }
        }
        assert_eq!(unmapped, WITHOUT_A_GLYPH.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    }

    #[test]
    fn unsupported_text_companion_names_are_errors_not_substitute_glyphs() {
        for (name, _) in WITHOUT_A_GLYPH {
            let command = format!(r"\{name}");
            let source = Macros::default().expand(&command).unwrap();
            assert_eq!(source, command);
            let error = match typeset(&Recipe { source: source.into(), display: true }) {
                Ok(_) => panic!("{name} unexpectedly rendered"),
                Err(error) => error,
            };
            assert!(error.contains(name), "{name}: {error}");
        }
        let mut macros = Macros::default();
        assert_eq!(macros.expand(r"\renewcommand{\textbaht}{Q}\textbaht").unwrap(), "Q");
        assert_eq!(macros.expand(r"\textdegreeX \textdegree").unwrap(), r"\textdegreeX °");
    }

    #[test]
    fn those_characters_are_the_ones_the_math_font_cannot_draw() {
        let font = latex_rust::MathFont::stix_two_math().expect("the bundled math font");
        for (name, character) in WITHOUT_A_GLYPH {
            assert!(font.glyph(*character).is_err(), "\\{name}: the font draws {character:?} already");
        }
    }

    #[test]
    fn text_companion_punctuation_and_figures_render_in_math_and_text() {
        let mut errors = Vec::new();
        for name in [
            "textasciicircum",
            "textasciitilde",
            "textbackslash",
            "textbraceleft",
            "textbraceright",
            "textunderscore",
            "textdivorced",
            "textcentoldstyle",
            "textdollar",
            "textdollaroldstyle",
            "textzerooldstyle",
            "textoneoldstyle",
            "texttwooldstyle",
            "textthreeoldstyle",
            "textfouroldstyle",
            "textfiveoldstyle",
            "textsixoldstyle",
            "textsevenoldstyle",
            "texteightoldstyle",
            "textnineoldstyle",
        ] {
            for source in [format!(r"\{name}"), format!(r"\text{{\{name}}}")] {
                let expanded = Macros::default().expand(&source).unwrap();
                match typeset(&Recipe { source: expanded.into(), display: true }) {
                    Ok(formula) if formula.width > 0. && formula.svg.contains("path") => {}
                    Ok(_) => errors.push(format!("{source} has no visible glyph")),
                    Err(error) => errors.push(format!("{source} failed with {error}")),
                }
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn ams_symbols_reach_the_renderer_from_a_note() {
        let mut errors = Vec::new();
        for name in [
            "backprime",
            "Bbbk",
            "beth",
            "bigstar",
            "blacklozenge",
            "blacksquare",
            "blacktriangle",
            "blacktriangledown",
            "Box",
            "checkmark",
            "circledS",
            "complement",
            "daleth",
            "diagdown",
            "diagup",
            "Diamond",
            "digamma",
            "eth",
            "Finv",
            "Game",
            "gimel",
            "hslash",
            "lozenge",
            "maltese",
            "measuredangle",
            "mho",
            "nexists",
            "sphericalangle",
            "square",
            "triangledown",
            "varkappa",
            "varnothing",
            "vartriangle",
        ] {
            let note = format!("$$\n\\{name}\n$$");
            let resolved = pass::run(&olivin_markdown::syntax(&note), &note);
            let formula = resolved.first().expect("display math");
            assert!(formula.source.contains(replacement(name).unwrap()), "{name}");
            match typeset(&Recipe { source: formula.source.clone(), display: true }) {
                Ok(rendered) if rendered.width > 0. && rendered.svg.contains("path") => {}
                Ok(_) => errors.push(format!("{name} has no visible glyph")),
                Err(reason) => errors.push(format!("{name} failed with {reason}")),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}
