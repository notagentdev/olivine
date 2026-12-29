//! `\ce` and `\pu`: every example of the manual of mhchem (<https://mhchem.github.io/MathJax-mhchem/>) typesets, and the
//! TeX of the port is the TeX of mhchemParser 4.2.1, written with the commands of the typesetter.

use std::sync::Arc;

use super::boxes::{self, Arrow, op};
use super::{Recipe, chem, pass, typeset};

/// `(kind, input, expected)`: the examples of the manual in its order. `expected` is the output of mhchemParser 4.2.1
/// for the input, with `\smash[t]`, `\mathrel` and `\mathchoice` taken off and `\mkern`, `\mskip`, the long arrows of
/// equilibria, `\tripledash` and `~` written as the port writes them. `None` where mhchem draws with `\llap`, `\rlap`
/// or `\lower` (checked below by hand) or the line is TeX with `\ce` inside. [`port`] turns the arrows and the small
/// fractions into the operations of the port.
pub(super) const MANUAL: &[(&str, &str, Option<&str>)] = &[
    (
        "ce",
        r"CO2 + C -> 2 CO",
        Some(r"{\mathrm{CO}{\vphantom{A}}_{2} {}+{} \mathrm{C} {}\longrightarrow{} 2\,\mathrm{CO}}"),
    ),
    (
        "ce",
        r"Hg^2+ ->[I-] HgI2 ->[I-] [Hg^{II}I4]^2-",
        Some(
            r"{\mathrm{Hg}{\vphantom{A}}^{2+} {}\xrightarrow{\mathrm{I}{\vphantom{A}}^{-}}{} \mathrm{HgI}{\vphantom{A}}_{2} {}\xrightarrow{\mathrm{I}{\vphantom{A}}^{-}}{} [\mathrm{Hg}{\vphantom{A}}^{\mathrm{II}}\mathrm{I}{\vphantom{A}}_{4}]{\vphantom{A}}^{2-}}",
        ),
    ),
    ("tex", r"C_p[\ce{H2O(l)}] = \pu{75.3 J // mol K}", None),
    ("ce", r"H2O", Some(r"{\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"Sb2O3", Some(r"{\mathrm{Sb}{\vphantom{A}}_{2}\mathrm{O}{\vphantom{A}}_{3}}")),
    ("ce", r"H+", Some(r"{\mathrm{H}{\vphantom{A}}^{+}}")),
    ("ce", r"CrO4^2-", Some(r"{\mathrm{CrO}{\vphantom{A}}_{4}{\vphantom{A}}^{2-}}")),
    ("ce", r"[AgCl2]-", Some(r"{[\mathrm{AgCl}{\vphantom{A}}_{2}]{\vphantom{A}}^{-}}")),
    ("ce", r"Y^99+", Some(r"{\mathrm{Y}{\vphantom{A}}^{99+}}")),
    ("ce", r"Y^{99+}", Some(r"{\mathrm{Y}{\vphantom{A}}^{99+}}")),
    ("ce", r"2 H2O", Some(r"{2\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"2H2O", Some(r"{2\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"0.5 H2O", Some(r"{0.5\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"1/2 H2O", Some(r"{\frac{1}{2}\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"(1/2) H2O", Some(r"{(1/2)\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"$n$ H2O", Some(r"{n \,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}")),
    ("ce", r"^{227}_{90}Th+", None),
    ("ce", r"^227_90Th+", None),
    ("ce", r"^{0}_{-1}n^{-}", None),
    ("ce", r"^0_-1n-", None),
    ("ce", r"H{}^3HO", None),
    ("ce", r"H^3HO", None),
    ("ce", r"A -> B", Some(r"{\mathrm{A} {}\longrightarrow{} \mathrm{B}}")),
    ("ce", r"A <- B", Some(r"{\mathrm{A} {}\longleftarrow{} \mathrm{B}}")),
    ("ce", r"A <-> B", Some(r"{\mathrm{A} {}\longleftrightarrow{} \mathrm{B}}")),
    ("ce", r"A <--> B", Some(r"{\mathrm{A} {}\leftrightarrows{} \mathrm{B}}")),
    ("ce", r"A <=> B", Some(r"{\mathrm{A} {}\rightleftharpoons{} \mathrm{B}}")),
    ("ce", r"A <=>> B", Some(r"{\mathrm{A} {}\underset{\leftharpoondown}{\rightharpoonup}{} \mathrm{B}}")),
    ("ce", r"A <<=> B", Some(r"{\mathrm{A} {}\overset{\rightharpoonup}{\leftharpoondown}{} \mathrm{B}}")),
    ("ce", r"A ->[H2O] B", Some(r"{\mathrm{A} {}\xrightarrow{\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}{} \mathrm{B}}")),
    (
        "ce",
        r"A ->[{text above}][{text below}] B",
        Some(r"{\mathrm{A} {}\xrightarrow[{{\text{text below}}}]{{\text{text above}}}{} \mathrm{B}}"),
    ),
    ("ce", r"A ->[$x$][$x_i$] B", Some(r"{\mathrm{A} {}\xrightarrow[{x_i }]{x }{} \mathrm{B}}")),
    ("ce", r"(NH4)2S", Some(r"{(\mathrm{NH}{\vphantom{A}}_{4}){\vphantom{A}}_{2}\mathrm{S}}")),
    (
        "ce",
        r"[\{(X2)3\}2]^3+",
        Some(r"{[\{(\mathrm{X}{\vphantom{A}}_{2}){\vphantom{A}}_{3}\}{\vphantom{A}}_{2}]{\vphantom{A}}^{3+}}"),
    ),
    (
        "ce",
        r"CH4 + 2 $\left( \ce{O2 + 79/21 N2} \right)$",
        Some(
            r"{\mathrm{CH}{\vphantom{A}}_{4} {}+{} 2\,\left(  \mathrm{O}{\vphantom{A}}_{2} {}+{} \frac{79}{21}\,\mathrm{N}{\vphantom{A}}_{2} \right) }",
        ),
    ),
    ("ce", r"H2(aq)", Some(r"{\mathrm{H}{\vphantom{A}}_{2}\hspace{2mu}(\mathrm{aq})}")),
    (
        "ce",
        r"CO3^2-_{(aq)}",
        Some(r"{\mathrm{CO}{\vphantom{A}}_{3}{\vphantom{A}}^{2-}{\vphantom{A}}_{\hspace{1mu}(\mathrm{aq})}}"),
    ),
    ("ce", r"NaOH(aq,$\infty$)", Some(r"{\mathrm{NaOH}\hspace{2mu}(\mathrm{aq},\infty )}")),
    ("ce", r"ZnS($c$)", Some(r"{\mathrm{ZnS}\hspace{2mu}(c )}")),
    ("ce", r"ZnS(\ca$c$)", Some(r"{\mathrm{ZnS}\hspace{2mu}({\sim}c )}")),
    ("ce", r"NO_x", Some(r"{\mathrm{NO}{\vphantom{A}}_{x }}")),
    ("ce", r"Fe^n+", Some(r"{\mathrm{Fe}{\vphantom{A}}^{n +}}")),
    (
        "ce",
        r"x Na(NH4)HPO4 ->[\Delta] (NaPO3)_x + x NH3 ^ + x H2O",
        Some(
            r"{x\,\mathrm{Na}(\mathrm{NH}{\vphantom{A}}_{4})\mathrm{HPO}{\vphantom{A}}_{4} {}\xrightarrow{\mathrm{\Delta}}{} (\mathrm{NaPO}{\vphantom{A}}_{3}){\vphantom{A}}_{x } {}+{} x\,\mathrm{NH}{\vphantom{A}}_{3} \uparrow{}  {}+{} x\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}",
        ),
    ),
    ("ce", r"\mu-Cl", Some(r"{\mathrm{\mu}\text{-}\mathrm{Cl}}")),
    (
        "ce",
        r"[Pt(\eta^2-C2H4)Cl3]-",
        Some(
            r"{[\mathrm{Pt}(\mathrm{\eta}{\vphantom{A}}^{2}\text{-}\mathrm{C}{\vphantom{A}}_{2}\mathrm{H}{\vphantom{A}}_{4})\mathrm{Cl}{\vphantom{A}}_{3}]{\vphantom{A}}^{-}}",
        ),
    ),
    ("ce", r"\beta +", Some(r"{\mathrm{\beta }{\vphantom{A}}^{+}}")),
    ("ce", r"^40_18Ar + \gamma{} + \nu_e", None),
    ("ce", r"NaOH(aq,$\infty$)", Some(r"{\mathrm{NaOH}\hspace{2mu}(\mathrm{aq},\infty )}")),
    ("ce", r"Fe(CN)_{$\frac{6}{2}$}", Some(r"{\mathrm{Fe}(\mathrm{CN}){\vphantom{A}}_{\frac{6}{2} }}")),
    ("ce", r"X_{$i$}^{$x$}", Some(r"{\mathrm{X}{\vphantom{A}}_{i }{\vphantom{A}}^{x }}")),
    ("ce", r"X_$i$^$x$", Some(r"{\mathrm{X}{\vphantom{A}}_{i }{\vphantom{A}}^{x }}")),
    (
        "ce",
        r"$cis${-}[PtCl2(NH3)2]",
        Some(r"{cis {\text{-}}[\mathrm{PtCl}{\vphantom{A}}_{2}(\mathrm{NH}{\vphantom{A}}_{3}){\vphantom{A}}_{2}]}"),
    ),
    ("ce", r"CuS($hP12$)", Some(r"{\mathrm{CuS}(hP12 )}")),
    (
        "ce",
        r"{Gluconic Acid} + H2O2",
        Some(r"{{\text{Gluconic Acid}} {}+{} \mathrm{H}{\vphantom{A}}_{2}\mathrm{O}{\vphantom{A}}_{2}}"),
    ),
    ("ce", r"X_{{red}}", Some(r"{\mathrm{X}{\vphantom{A}}_{\text{red}}}")),
    (
        "ce",
        r"{(+)}_589{-}[Co(en)3]Cl3",
        Some(
            r"{{\text{(+)}}{\vphantom{A}}_{589}{\text{-}}[\mathrm{Co}(\mathrm{en}){\vphantom{A}}_{3}]\mathrm{Cl}{\vphantom{A}}_{3}}",
        ),
    ),
    ("ce", r"C6H5-CHO", Some(r"{\mathrm{C}{\vphantom{A}}_{6}\mathrm{H}{\vphantom{A}}_{5}{-}\mathrm{CHO}}")),
    ("ce", r"A-B=C#D", Some(r"{\mathrm{A}{-}\mathrm{B}{=}\mathrm{C}{\equiv}\mathrm{D}}")),
    ("ce", r"A\bond{-}B\bond{=}C\bond{#}D", Some(r"{\mathrm{A}{-}\mathrm{B}{=}\mathrm{C}{\equiv}\mathrm{D}}")),
    ("ce", r"A\bond{1}B\bond{2}C\bond{3}D", Some(r"{\mathrm{A}{-}\mathrm{B}{=}\mathrm{C}{\equiv}\mathrm{D}}")),
    ("ce", r"A\bond{~}B\bond{~-}C", None),
    ("ce", r"A\bond{~--}B\bond{~=}C\bond{-~-}D", None),
    (
        "ce",
        r"A\bond{...}B\bond{....}C",
        Some(r"{\mathrm{A}{{\cdot}{\cdot}{\cdot}}\mathrm{B}{{\cdot}{\cdot}{\cdot}{\cdot}}\mathrm{C}}"),
    ),
    ("ce", r"A\bond{->}B\bond{<-}C", Some(r"{\mathrm{A}{\rightarrow}\mathrm{B}{\leftarrow}\mathrm{C}}")),
    (
        "ce",
        r"KCr(SO4)2*12H2O",
        Some(
            r"{\mathrm{KCr}(\mathrm{SO}{\vphantom{A}}_{4}){\vphantom{A}}_{2}\,{\cdot}\,12\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}",
        ),
    ),
    (
        "ce",
        r"KCr(SO4)2.12H2O",
        Some(
            r"{\mathrm{KCr}(\mathrm{SO}{\vphantom{A}}_{4}){\vphantom{A}}_{2}\,{\cdot}\,12\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}",
        ),
    ),
    (
        "ce",
        r"KCr(SO4)2 * 12 H2O",
        Some(
            r"{\mathrm{KCr}(\mathrm{SO}{\vphantom{A}}_{4}){\vphantom{A}}_{2}\,{\cdot}\,12\,\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}",
        ),
    ),
    (
        "ce",
        r"Fe^{II}Fe^{III}2O4",
        Some(
            r"{\mathrm{Fe}{\vphantom{A}}^{\mathrm{II}}\mathrm{Fe}{\vphantom{A}}^{\mathrm{III}}{\vphantom{A}}_{2}\mathrm{O}{\vphantom{A}}_{4}}",
        ),
    ),
    ("ce", r"OCO^{.-}", Some(r"{\mathrm{OCO}{\vphantom{A}}^{\hspace{1mu}\bullet\hspace{1mu}-}}")),
    ("ce", r"NO^{(2.)-}", Some(r"{\mathrm{NO}{\vphantom{A}}^{(2\hspace{1mu}\bullet\hspace{1mu})-}}")),
    (
        "ce",
        r"Li^x_{Li,1-2x}Mg^._{Li,x}$V$'_{Li,x}Cl^x_{Cl}",
        Some(
            r"{\mathrm{Li}{\vphantom{A}}^{{\times}}_{\mathrm{Li}{,}\hspace{1mu}1-2x }\mathrm{Mg}{\vphantom{A}}^{\hspace{1mu}\bullet\hspace{1mu}}_{\mathrm{Li}{,}\hspace{1mu}x }V {\vphantom{A}}^{\prime }_{\mathrm{Li}{,}\hspace{1mu}x }\mathrm{Cl}{\vphantom{A}}^{{\times}}_{\mathrm{Cl}}}",
        ),
    ),
    ("ce", r"O''_{i,x}", Some(r"{\mathrm{O}{\vphantom{A}}^{\prime \prime }_{\mathrm{i}{,}\hspace{1mu}x }}")),
    (
        "ce",
        r"M^{..}_i",
        Some(
            r"{\mathrm{M}{\vphantom{A}}^{\hspace{1mu}\bullet\hspace{1mu}\hspace{1mu}\bullet\hspace{1mu}}_{\mathrm{i}}}",
        ),
    ),
    ("ce", r"$V$^{4'}_{Ti}", Some(r"{V {\vphantom{A}}^{4\prime }_{\mathrm{Ti}}}")),
    (
        "ce",
        r"V_{V,1}C_{C,0.8}$V$_{C,0.2}",
        Some(
            r"{\mathrm{V}{\vphantom{A}}_{\mathrm{V}{,}\hspace{1mu}1}\mathrm{C}{\vphantom{A}}_{\mathrm{C}{,}\hspace{1mu}0.8}V {\vphantom{A}}_{\mathrm{C}{,}\hspace{1mu}0.2}}",
        ),
    ),
    ("ce", r"A + B", Some(r"{\mathrm{A} {}+{} \mathrm{B}}")),
    ("ce", r"A - B", Some(r"{\mathrm{A} {}-{} \mathrm{B}}")),
    ("ce", r"A = B", Some(r"{\mathrm{A} {}={} \mathrm{B}}")),
    ("ce", r"A \pm B", Some(r"{\mathrm{A} {}\pm{} \mathrm{B}}")),
    (
        "ce",
        r"SO4^2- + Ba^2+ -> BaSO4 v",
        Some(
            r"{\mathrm{SO}{\vphantom{A}}_{4}{\vphantom{A}}^{2-} {}+{} \mathrm{Ba}{\vphantom{A}}^{2+} {}\longrightarrow{} \mathrm{BaSO}{\vphantom{A}}_{4} \downarrow{} }",
        ),
    ),
    (
        "ce",
        r"A v B (v) -> B ^ B (^)",
        Some(
            r"{\mathrm{A} \downarrow{} \ \mathrm{B} \downarrow{}  {}\longrightarrow{} \mathrm{B} \uparrow{} \ \mathrm{B} \uparrow{} }",
        ),
    ),
    ("ce", r"NO^*", Some(r"{\mathrm{NO}{\vphantom{A}}^{*}}")),
    ("ce", r"1s^2-N", Some(r"{1\mathrm{s}{\vphantom{A}}^{2}\text{-}\mathrm{N}}")),
    ("ce", r"n-Pr", Some(r"{n \text{-}\mathrm{Pr}}")),
    ("ce", r"iPr", Some(r"{\mathrm{iPr}}")),
    ("ce", r"\ca Fe", Some(r"{{\sim}\mathrm{Fe}}")),
    (
        "ce",
        r"A, B, C; F",
        Some(r"{\mathrm{A}{,}\hspace{6mu}\mathrm{B}{,}\hspace{6mu}\mathrm{C}{;}\hspace{6mu}\mathrm{F}}"),
    ),
    ("ce", r"{and others}", Some(r"{{\text{and others}}}")),
    (
        "ce",
        r"Zn^2+  <=>[+ 2OH-][+ 2H+]  $\underset{\text{amphoteres Hydroxid}}{\ce{Zn(OH)2 v}}$  <=>[+ 2OH-][+ 2H+]  $\underset{\text{Hydroxozikat}}{\ce{[Zn(OH)4]^2-}}$",
        None,
    ),
    ("ce", r"$K = \frac{[\ce{Hg^2+}][\ce{Hg}]}{[\ce{Hg2^2+}]}$", None),
    (
        "ce",
        r"$K = \ce{\frac{[Hg^2+][Hg]}{[Hg2^2+]}}$",
        Some(
            r"{K =  \frac{[\mathrm{Hg}{\vphantom{A}}^{2+}][\mathrm{Hg}]}{[\mathrm{Hg}{\vphantom{A}}_{2}{\vphantom{A}}^{2+}]}}",
        ),
    ),
    (
        "ce",
        r"Hg^2+ ->[I-]  $\underset{\mathrm{red}}{\ce{HgI2}}$  ->[I-]  $\underset{\mathrm{red}}{\ce{[Hg^{II}I4]^2-}}$",
        None,
    ),
    ("pu", r"123 kJ", Some(r"{123\ \mathrm{kJ}}")),
    ("pu", r"123 mm2", Some(r"{123\ \mathrm{mm^{2}}}")),
    ("pu", r"123 J s", Some(r"{123\ \mathrm{J}\hspace{3mu}\mathrm{s}}")),
    ("pu", r"123 J*s", Some(r"{123\ \mathrm{J}\hspace{1mu}{\cdot}\hspace{1mu}\mathrm{s}}")),
    ("pu", r"123 kJ/mol", Some(r"{123\ \mathrm{kJ}/\mathrm{mol}}")),
    ("pu", r"123 kJ//mol", Some(r"{123\ \frac{\mathrm{kJ}}{\mathrm{mol}}}")),
    ("pu", r"123 kJ mol-1", Some(r"{123\ \mathrm{kJ}\hspace{3mu}\mathrm{mol^{-1}}}")),
    ("pu", r"123 kJ*mol-1", Some(r"{123\ \mathrm{kJ}\hspace{1mu}{\cdot}\hspace{1mu}\mathrm{mol^{-1}}}")),
    ("pu", r"1.2e3 kJ", Some(r"{1.2\cdot 10^{3}\ \mathrm{kJ}}")),
    ("pu", r"1,2e3 kJ", Some(r"{1{,}2\cdot 10^{3}\ \mathrm{kJ}}")),
    ("pu", r"1.2E3 kJ", Some(r"{1.2\times 10^{3}\ \mathrm{kJ}}")),
    ("pu", r"1,2E3 kJ", Some(r"{1{,}2\times 10^{3}\ \mathrm{kJ}}")),
];

fn typesets(source: &str) -> Result<(), String> {
    let tex = chem::expand(source)?;
    typeset(&Recipe { source: Arc::from(tex.as_str()), display: false })
        .map(|_| ())
        .map_err(|error| format!("{tex}: {error}"))
}

#[test]
fn every_example_of_the_manual_typesets() {
    assert_eq!(MANUAL.len(), 104);
    let failed: Vec<String> = MANUAL
        .iter()
        .filter_map(|(kind, input, _)| {
            let source = match *kind {
                "ce" => format!("\\ce{{{input}}}"),
                "pu" => format!("\\pu{{{input}}}"),
                _ => (*input).to_owned(),
            };
            typesets(&source).err().map(|error| format!("{input}: {error}"))
        })
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The arrows and fractions of `expected` as the port draws them: long arrows that grow with their text, fractions
/// in text style.
fn port(expected: &str) -> String {
    let mut out = expected.to_owned();
    for small in [r"\frac{1}{2}", r"\frac{79}{21}", r"\frac{\mathrm{kJ}}{\mathrm{mol}}"] {
        out = out.replace(small, &op(boxes::TEXT_STYLE, &format!(r"\begin{{matrix}}{small}\end{{matrix}}")));
    }
    for (plain, kind) in [
        (r"\longrightarrow", Arrow::Right),
        (r"\longleftarrow", Arrow::Left),
        (r"\longleftrightarrow", Arrow::Both),
        (r"\leftrightarrows", Arrow::LeftRight),
        (r"\rightleftharpoons", Arrow::Equilibrium),
        (r"\underset{\leftharpoondown}{\rightharpoonup}", Arrow::RightLies),
        (r"\overset{\rightharpoonup}{\leftharpoondown}", Arrow::LeftLies),
    ] {
        out = out.replace(&format!("{{}}{plain}{{}}"), &format!("{{}}{}{{}}", boxes::arrow(kind, "", "")));
    }
    while let Some((head, rest)) = out.split_once(r"\xrightarrow") {
        let (under, rest) = match rest.strip_prefix('[') {
            Some(inside) => {
                let (under, len) = pass::group_after(inside).unwrap();
                (under.to_owned(), inside.get(len..).and_then(|rest| rest.strip_prefix(']')).unwrap())
            }
            None => (String::new(), rest),
        };
        let (over, len) = pass::group_after(rest).unwrap();
        let tail = rest.get(len..).unwrap();
        out = format!("{}{}{tail}", head, boxes::arrow(Arrow::Right, over, &under));
    }
    out
}

#[test]
fn the_port_writes_the_tex_of_mhchem() {
    let wrong: Vec<String> = MANUAL
        .iter()
        .filter_map(|(kind, input, expected)| {
            let expected = port((*expected)?);
            let got = if *kind == "pu" { chem::pu(input) } else { chem::ce(input) };
            (got.as_deref() != Ok(expected.as_str())).then(|| format!("{input}\n  got  {got:?}\n  want {expected}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn charges_arrows_with_text_isotopes_and_bonds() {
    let cases = [
        // Charges
        ("CrO4^2-", r"{\mathrm{CrO}{\vphantom{A}}_{4}{\vphantom{A}}^{2-}}"),
        ("[AgCl2]-", r"{[\mathrm{AgCl}{\vphantom{A}}_{2}]{\vphantom{A}}^{-}}"),
        ("Fe^n+", r"{\mathrm{Fe}{\vphantom{A}}^{n +}}"),
        // Arrows with text above and below
        ("A ->[H2O] B", r"{\mathrm{A} {}\xrightarrow{\mathrm{H}{\vphantom{A}}_{2}\mathrm{O}}{} \mathrm{B}}"),
        (
            "A ->[{text above}][{text below}] B",
            r"{\mathrm{A} {}\xrightarrow[{{\text{text below}}}]{{\text{text above}}}{} \mathrm{B}}",
        ),
        ("A <- B", r"{\mathrm{A} {}\longleftarrow{} \mathrm{B}}"),
        // Bonds
        ("A-B=C#D", r"{\mathrm{A}{-}\mathrm{B}{=}\mathrm{C}{\equiv}\mathrm{D}}"),
        ("A\\bond{...}B", r"{\mathrm{A}{{\cdot}{\cdot}{\cdot}}\mathrm{B}}"),
    ];
    let equilibrium = boxes::arrow(Arrow::Equilibrium, r"\mathrm{x}", r"\mathrm{y}");
    let llap = |text: &str| op(boxes::LLAP, text);
    let smash = |text: &str| op(boxes::SMASH_TOP, text);
    let isotope = |mass: &str, number: &str| {
        format!(
            r"{{\vphantom{{A}}}}^{{\hphantom{{{mass}}}}}_{{\hphantom{{{number}}}}}\hspace{{-1.5mu}}{{\vphantom{{A}}}}^{{{}{}}}_{{\vphantom{{2}}{}}}",
            smash(r"\vphantom{2}"),
            llap(mass),
            llap(&smash(number))
        )
    };
    let dash = op(boxes::DASH, "{-}");
    let lap = |amount: f32, text: &str| op(boxes::RLAP, &boxes::raise(amount, text));
    let drawn = [
        // Isotopes: mass and atomic number end at the same place, whatever they hold
        ("^{227}_{90}Th+", format!(r"{{{}\mathrm{{Th}}{{\vphantom{{A}}}}^{{+}}}}", isotope("227", "90"))),
        ("^0_-1n-", format!(r"{{{}\mathrm{{n}}{{\vphantom{{A}}}}^{{-}}}}", isotope("0", "-1"))),
        ("H^3HO", format!(r"{{\mathrm{{H}}\hspace{{2mu}}{}\mathrm{{HO}}}}", isotope("3", ""))),
        // Bonds of full size, as long as `-`
        (
            "A\\bond{~}B\\bond{~-}C",
            format!(
                r"{{\mathrm{{A}}{{{dash}}}\mathrm{{B}}{{{}{}}}\mathrm{{C}}}}",
                lap(-0.1, "{-}"),
                boxes::raise(0.1, &dash)
            ),
        ),
        (
            "A\\bond{~--}B\\bond{-~-}C",
            format!(
                r"{{\mathrm{{A}}{{{}{}{{-}}}}\mathrm{{B}}{{{}{}{dash}}}\mathrm{{C}}}}",
                lap(-0.2, "{-}"),
                lap(0.2, &dash),
                lap(-0.2, "{-}"),
                lap(0.2, "{-}")
            ),
        ),
        ("A <=>[x][y] B", format!(r"{{\mathrm{{A}} {{}}{equilibrium}{{}} \mathrm{{B}}}}")),
    ];
    let cases = cases.map(|(input, expected)| (input, port(expected)));
    for (input, expected) in cases.iter().chain(&drawn) {
        assert_eq!(chem::ce(input).as_deref(), Ok(expected.as_str()), "{input}");
        typesets(&format!("\\ce{{{input}}}")).unwrap();
    }
    assert!(chem::ce("A\\bond{?}B").is_err());
}

#[test]
fn unicode_reaction_arrows_keep_conditions_and_direction() {
    for (unicode, ascii) in [("←", "<-"), ("⟵", "<-"), ("↔", "<->"), ("⟷", "<->")] {
        for labels in ["", "[H2O]", "[H2O][heat]"] {
            let input = format!("A {unicode}{labels} B");
            let reference = format!("A {ascii}{labels} B");
            assert_eq!(chem::ce(&input).unwrap(), chem::ce(&reference).unwrap(), "{input}");
            typesets(&format!(r"\ce{{{input}}}")).unwrap();
        }
    }
}

#[test]
fn ce_inside_tex_inside_ce_is_turned_too() {
    let tex = chem::expand(r"\ce{Zn^2+ <=>[+ 2OH-] $\underset{\text{x}}{\ce{Zn(OH)2 v}}$}").unwrap();
    assert!(!tex.contains("\\ce"), "{tex}");
    assert!(tex.contains(r"\underset{\text{x}}{{\mathrm{Zn}(\mathrm{OH}){\vphantom{A}}_{2} \downarrow{} }}"), "{tex}");
    // Without braces the argument is one token, as in TeX.
    assert_eq!(chem::expand(r"\ce H2O + x").unwrap(), r"{\mathrm{H}}2O + x");
}

use latex_rust::{BoxContent, MathBox};

/// The box tree of a display formula after the operations of the port.
fn laid_out(source: &str) -> MathBox {
    let tex = chem::expand(source).unwrap();
    super::layout(&Recipe { source: Arc::from(tex.as_str()), display: true }).unwrap()
}

/// The widest piece of `node` drawn only with `ch` (a glyph, or an assembly of its pieces and kerns).
fn widest(node: &MathBox, ch: char) -> f32 {
    fn only(node: &MathBox, ch: char) -> bool {
        match &node.content {
            BoxContent::Glyph { ch: found, .. } => *found == ch,
            BoxContent::Kern(_) => true,
            BoxContent::HList(kids) => {
                kids.iter().any(|kid| matches!(kid.content, BoxContent::Glyph { .. }))
                    && kids.iter().all(|kid| only(kid, ch))
            }
            _ => false,
        }
    }
    if only(node, ch) {
        return boxes::em(&node.width);
    }
    match &node.content {
        BoxContent::HList(kids) | BoxContent::VList(kids) | BoxContent::Overlap(kids) => {
            kids.iter().fold(0., |width, kid| width.max(widest(kid, ch)))
        }
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => widest(inner, ch),
        _ => 0.,
    }
}

#[test]
fn an_arrow_is_at_least_as_wide_as_its_text() {
    // The arrow, by its pieces, reaches from the left end of its text to its right end.
    for (source, ch) in [
        (r"\ce{X ->[a long text over the arrow] Y}", '\u{2192}'),
        (r"\ce{X <-[a long text over the arrow] Y}", '\u{2190}'),
        (r"\ce{X <=>[a long text over the arrow] Y}", '\u{21C0}'),
        (r"\ce{X ->[][a long text under the arrow] Y}", '\u{2192}'),
    ] {
        let mut glyphs = Vec::new();
        advances(&laid_out(source), 0., &mut glyphs);
        let span = |keep: &dyn Fn(char) -> bool| {
            glyphs
                .iter()
                .filter(|(found, _, _)| keep(*found))
                .fold((f32::MAX, f32::MIN), |(left, right), (_, start, end)| (left.min(*start), right.max(*end)))
        };
        let arrow = span(&|found| found == ch);
        let words = span(&|found| found.is_ascii_lowercase());
        assert!(arrow.0 <= words.0 && arrow.1 >= words.1, "{source}: arrow {arrow:?}, text {words:?}");
    }
    // Without text it keeps the length of a long arrow.
    let short = widest(&laid_out(r"\ce{A -> B}"), '\u{2192}');
    assert!(short >= 1.6, "{short}");
}

#[test]
fn nested_compounds_in_sequential_arrow_labels_keep_geometry() {
    let source = r"\ce{^{12}_{6}X ->[[A2]^-][[B3]^+] (Y[Z2]) ->[[C4]^-][[D5]^+] Q}";
    let tex = chem::expand(source).unwrap();
    assert_eq!(tex.matches(&boxes::arrow(Arrow::Right, "", "")).count(), 0, "{tex}");
    for element in ["A", "B", "C", "D", "Q"] {
        assert!(tex.contains(&format!(r"\mathrm{{{element}}}")), "{tex}");
    }
    let layout = laid_out(source);
    assert!(boxes::em(&layout.width) > 0.);
    let mut glyphs = Vec::new();
    advances(&layout, 0., &mut glyphs);
    let arrows: Vec<_> = glyphs.iter().filter(|(ch, _, _)| *ch == '\u{2192}').collect();
    assert!(arrows.len() >= 2, "{glyphs:?}");
    let first = arrows.first().unwrap().1;
    let last = arrows.last().unwrap().1;
    assert!(last > first, "{glyphs:?}");
}

/// Each glyph of `node` with the left and right end of its advance.
fn advances(node: &MathBox, x: f32, out: &mut Vec<(char, f32, f32)>) {
    match &node.content {
        BoxContent::Glyph { ch, .. } => out.push((*ch, x, x + boxes::em(&node.width))),
        BoxContent::HList(kids) => {
            let mut at = x;
            for kid in kids {
                advances(kid, at, out);
                at += boxes::em(&kid.width);
            }
        }
        BoxContent::VList(kids) | BoxContent::Overlap(kids) => kids.iter().for_each(|kid| advances(kid, x, out)),
        BoxContent::Color(_, inner) | BoxContent::BackColor(_, inner) => advances(inner, x, out),
        _ => {}
    }
}

/// The lines of a bond: for each height, the left and right end of what is drawn there with minus signs and rules.
fn lines(node: &MathBox) -> Vec<(f32, f32)> {
    fn walk(node: &MathBox, x: f32, y: f32, out: &mut Vec<(f32, f32, f32)>) {
        let y = y + boxes::em(&node.shift);
        match &node.content {
            BoxContent::Glyph { ch: '\u{2212}', .. } => {
                let font = super::font().unwrap();
                let (left, bottom, right, top) = boxes::ink(node, font).unwrap();
                out.push((x + left, x + right, y + (bottom + top) / 2.));
            }
            BoxContent::Rule => {
                out.push((x, x + boxes::em(&node.width), y + (boxes::em(&node.height) - boxes::em(&node.depth)) / 2.))
            }
            BoxContent::HList(kids) => {
                let mut at = x;
                for kid in kids {
                    walk(kid, at, y, out);
                    at += boxes::em(&kid.width);
                }
            }
            BoxContent::Overlap(kids) => kids.iter().for_each(|kid| walk(kid, x, y, out)),
            BoxContent::Color(_, inner) => walk(inner, x, y, out),
            _ => {}
        }
    }
    let mut pieces = Vec::new();
    walk(node, 0., 0., &mut pieces);
    let mut lines: Vec<(f32, f32, f32)> = Vec::new();
    for (left, right, y) in pieces {
        match lines.iter_mut().find(|line| (line.2 - y).abs() < 0.02) {
            Some(line) => *line = (line.0.min(left), line.1.max(right), line.2),
            None => lines.push((left, right, y)),
        }
    }
    lines.into_iter().map(|(left, right, _)| (left, right)).collect()
}

#[test]
fn every_line_of_a_bond_is_as_long_as_the_line_of_a_single_bond() {
    // The manual writes the bonds with a tilde as `\bond{…}`: `\ce{A\bond{~}B\bond{~-}C}`.
    let single = lines(&laid_out(r"\ce{A\bond{-}B}"));
    assert_eq!(single.len(), 1);
    let length = single[0].1 - single[0].0;
    for (bond, count) in [("~", 1), ("~-", 2), ("~=", 3), ("~--", 3), ("-~-", 3)] {
        let found = lines(&laid_out(&format!(r"\ce{{A\bond{{{bond}}}B}}")));
        assert_eq!(found.len(), count, "{bond}: {found:?}");
        let left = found[0].0;
        for (start, end) in &found {
            assert!((end - start - length).abs() < 0.01, "{bond}: {found:?}, a single bond {length}");
            assert!((start - left).abs() < 0.01, "{bond}: the lines lie over each other {found:?}");
        }
    }
}

#[test]
fn a_fraction_in_ce_is_a_small_one() {
    let text = typeset(&Recipe { source: Arc::from(r"\frac{1}{2}"), display: false }).unwrap();
    let tex = chem::expand(r"\ce{1/2 H2O}").unwrap();
    let ce = typeset(&Recipe { source: Arc::from(tex.as_str()), display: true }).unwrap();
    assert!((ce.above - text.above).abs() < 0.01 && (ce.below - text.below).abs() < 0.01, "{} {}", ce.above, ce.below);
    let display = typeset(&Recipe { source: Arc::from(r"\frac{1}{2}"), display: true }).unwrap();
    assert!(ce.above + ce.below < display.above + display.below - 0.2);
}

#[test]
fn mass_and_atomic_number_end_on_the_same_right_edge() {
    // The right end of the ink of the numbers before the symbol, by their glyphs.
    for (source, top, bottom) in
        [(r"\ce{^{227}_{90}Th}", '7', '0'), (r"\ce{^{0}_{-1}n}", '0', '1'), (r"\ce{^{2}_{1}H}", '2', '1')]
    {
        let node = laid_out(source);
        let mut ends = Vec::new();
        fn walk(node: &MathBox, x: f32, out: &mut Vec<(char, f32)>) {
            match &node.content {
                BoxContent::Glyph { ch, .. } => out.push((*ch, x + boxes::em(&node.width))),
                BoxContent::HList(kids) => {
                    let mut at = x;
                    for kid in kids {
                        walk(kid, at, out);
                        at += boxes::em(&kid.width);
                    }
                }
                BoxContent::VList(kids) | BoxContent::Overlap(kids) => kids.iter().for_each(|kid| walk(kid, x, out)),
                BoxContent::Color(_, inner) => walk(inner, x, out),
                _ => {}
            }
        }
        walk(&node, 0., &mut ends);
        let digits: Vec<&(char, f32)> = ends.iter().filter(|(ch, _)| ch.is_ascii_digit()).collect();
        let top_end = digits.iter().filter(|(ch, _)| *ch == top).map(|(_, end)| *end).fold(f32::MIN, f32::max);
        let bottom_end = digits.iter().filter(|(ch, _)| *ch == bottom).map(|(_, end)| *end).fold(f32::MIN, f32::max);
        assert!((top_end - bottom_end).abs() < 0.01, "{source}: {ends:?}");
    }
}

#[test]
fn every_example_of_the_manual_is_measured_as_wide_as_it_is_drawn() {
    let mut failed = Vec::new();
    for (kind, input, _) in MANUAL.iter().filter(|(kind, _, _)| *kind != "tex") {
        let tex = chem::expand(&format!("\\{kind}{{{input}}}")).unwrap();
        let formula = typeset(&Recipe { source: Arc::from(tex.as_str()), display: true }).unwrap();
        let tree = resvg::usvg::Tree::from_str(&formula.svg, &resvg::usvg::Options::default()).unwrap();
        // usvg reads points as pixels of 96 per inch.
        let bounds = tree.root().abs_bounding_box();
        let ink = bounds.right() * 0.75;
        // What is measured beyond the ink is at most the space after a trailing operator.
        if formula.width > ink + 0.4 || ink > formula.width + 0.05 {
            failed.push(format!("{input}: width {}, ink to {ink}", formula.width));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
