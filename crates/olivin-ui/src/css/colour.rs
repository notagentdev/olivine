//! A colour of CSS Color 4: a name, every hex form, and every function of the
//! specification, converted to the `Hsla` gpui draws with. The conversions
//! follow the sample code of the specification,
//! <https://drafts.csswg.org/css-color-4/conversions.js>.

use gpui::{Hsla, Rgba};

/// A colour of CSS Color 4: a name, `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
/// `rgb()`, `rgba()`, `hsl()`, `hsla()`, `hwb()`, `lab()`, `lch()`, `oklab()`,
/// `oklch()` and `color()`, with alpha. `None` for anything else, and for
/// `currentcolor`, which the caller knows.
pub fn colour(value: &str) -> Option<Hsla> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        return hex_colour(hex);
    }
    if let Some((function, rest)) = value.split_once('(') {
        let body = rest.strip_suffix(')')?;
        return function_colour(function.trim(), body);
    }
    if value == "transparent" {
        return Some(Hsla::transparent_black());
    }
    let rgb = named(&value)?;
    Some(from_rgb(byte(rgb >> 16), byte(rgb >> 8), byte(rgb), 1.))
}

/// The mix of two colours in sRGB, `share` of `one` to the rest of `other`,
/// as `color-mix(in srgb, …)` defines it: premultiplied, so that a clear
/// colour neither adds light nor hides the one it is mixed with.
pub fn mix(one: Hsla, share: f32, other: Hsla) -> Hsla {
    let one = Rgba::from(one);
    let other = Rgba::from(other);
    let share = share.clamp(0., 1.);
    let alpha = one.a * share + other.a * (1. - share);
    if alpha <= 0. {
        return Hsla::transparent_black();
    }
    let channel = |first: f32, second: f32| (first * one.a * share + second * other.a * (1. - share)) / alpha;
    Rgba {
        r: channel(one.r, other.r).clamp(0., 1.),
        g: channel(one.g, other.g).clamp(0., 1.),
        b: channel(one.b, other.b).clamp(0., 1.),
        a: alpha.clamp(0., 1.),
    }
    .into()
}

fn byte(value: u32) -> f32 {
    (value & 0xff) as f32 / 255.
}

fn from_rgb(r: f32, g: f32, b: f32, a: f32) -> Hsla {
    Rgba { r: r.clamp(0., 1.), g: g.clamp(0., 1.), b: b.clamp(0., 1.), a: a.clamp(0., 1.) }.into()
}

fn hex_colour(hex: &str) -> Option<Hsla> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |at: usize| hex.get(at..at + 1).and_then(|digit| u32::from_str_radix(digit, 16).ok());
    let pair = |at: usize| hex.get(at..at + 2).and_then(|pair| u32::from_str_radix(pair, 16).ok());
    let [r, g, b, a] = match hex.len() {
        3 | 4 => [digit(0)? * 17, digit(1)? * 17, digit(2)? * 17, digit(3).map_or(255, |a| a * 17)],
        6 | 8 => [pair(0)?, pair(2)?, pair(4)?, pair(6).unwrap_or(255)],
        _ => return None,
    };
    Some(from_rgb(byte(r), byte(g), byte(b), byte(a)))
}

/// The arguments of a colour function: three channels and an alpha, parted by
/// commas or by spaces and a `/`.
fn arguments(body: &str) -> Option<(Vec<&str>, Option<&str>)> {
    let (channels, alpha) = match body.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha.trim())),
        None => (body, None),
    };
    let mut parts: Vec<&str> =
        channels.split([',', ' ', '\t', '\n']).map(str::trim).filter(|part| !part.is_empty()).collect();
    let mut alpha = alpha;
    // `rgba(0, 0, 0, 0.5)`: a fourth number is the alpha. `color()` has its space first, and four words are right.
    if alpha.is_none()
        && parts.len() == 4
        && !parts.first().is_some_and(|first| *first != "none" && first.chars().next().is_some_and(char::is_alphabetic))
    {
        alpha = parts.pop();
    }
    Some((parts, alpha))
}

/// A number, or a percentage of `whole`; `none` is zero.
fn number(value: &str, whole: f32) -> Option<f32> {
    if value == "none" {
        return Some(0.);
    }
    let found = match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok()? / 100. * whole,
        None => value.parse::<f32>().ok()?,
    };
    found.is_finite().then_some(found)
}

/// An angle in degrees: `deg`, `rad`, `grad`, `turn`, or a bare number.
fn angle(value: &str) -> Option<f32> {
    if value == "none" {
        return Some(0.);
    }
    let (number, unit): (&str, f32) = if let Some(found) = value.strip_suffix("deg") {
        (found, 1.)
    } else if let Some(found) = value.strip_suffix("grad") {
        (found, 0.9)
    } else if let Some(found) = value.strip_suffix("rad") {
        (found, 180. / std::f32::consts::PI)
    } else if let Some(found) = value.strip_suffix("turn") {
        (found, 360.)
    } else {
        (value, 1.)
    };
    let degrees = number.trim().parse::<f32>().ok()? * unit;
    degrees.is_finite().then_some(degrees)
}

fn alpha_of(alpha: Option<&str>) -> Option<f32> {
    alpha.map_or(Some(1.), |alpha| number(alpha, 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels(colour: Hsla) -> [f32; 4] {
        let rgba = Rgba::from(colour);
        [rgba.r, rgba.g, rgba.b, rgba.a]
    }

    #[test]
    fn a_colour_is_a_name_a_hex_or_a_function() {
        assert_eq!(colour("red"), colour("#ff0000"));
        assert_eq!(colour("#f00"), colour("rgb(255, 0, 0)"));
        assert!(colour("rebeccapurple").is_some());
        assert_eq!(colour("#1234").and_then(|c| Some(channels(c)[3])), Some(0x44 as f32 / 255.));
        assert!(colour("hsl(120 100% 25%)").is_some());
        assert!(colour("oklch(0.7 0.1 200)").is_some());
        assert_eq!(colour("not-a-colour"), None);
        assert_eq!(colour("currentcolor"), None);
    }

    #[test]
    fn two_colours_mix_by_their_share() {
        let black = colour("#000000").expect("black");
        let white = colour("#ffffff").expect("white");
        let half = channels(mix(black, 0.5, white));
        assert!((half[0] - 0.5).abs() < 0.01 && (half[3] - 1.).abs() < 0.01, "{half:?}");
        let quarter = channels(mix(white, 0.25, black));
        assert!((quarter[0] - 0.25).abs() < 0.01, "{quarter:?}");
        let clear = Hsla::transparent_black();
        let opaque = channels(mix(black, 0., clear));
        assert!(opaque[3] <= 0.01, "nothing of the one, all of the other: {opaque:?}");
    }
}

fn function_colour(function: &str, body: &str) -> Option<Hsla> {
    if function == "color" {
        return color_function(body);
    }
    let (parts, alpha) = arguments(body)?;
    let alpha = alpha_of(alpha)?;
    let [one, two, three] = parts.as_slice() else { return None };
    match function {
        "rgb" | "rgba" => {
            Some(from_rgb(number(one, 255.)? / 255., number(two, 255.)? / 255., number(three, 255.)? / 255., alpha))
        }
        "hsl" | "hsla" => {
            let hue = angle(one)?;
            let saturation = number(two.trim_end_matches('%'), 1.)? / 100.;
            let lightness = number(three.trim_end_matches('%'), 1.)? / 100.;
            let (r, g, b) = hsl_to_rgb(hue, saturation, lightness);
            Some(from_rgb(r, g, b, alpha))
        }
        "hwb" => {
            let hue = angle(one)?;
            let white = number(two.trim_end_matches('%'), 1.)? / 100.;
            let black = number(three.trim_end_matches('%'), 1.)? / 100.;
            if white + black >= 1. {
                let grey = white / (white + black);
                return Some(from_rgb(grey, grey, grey, alpha));
            }
            let (r, g, b) = hsl_to_rgb(hue, 1., 0.5);
            let scale = |channel: f32| channel * (1. - white - black) + white;
            Some(from_rgb(scale(r), scale(g), scale(b), alpha))
        }
        "lab" => {
            let lab = [number(one, 100.)?, number(two, 125.)?, number(three, 125.)?];
            Some(xyz_d50_colour(lab_to_xyz(lab), alpha))
        }
        "lch" => {
            let (l, c, h) = (number(one, 100.)?, number(two, 150.)?, angle(three)?);
            let radians = h.to_radians();
            Some(xyz_d50_colour(lab_to_xyz([l, c * radians.cos(), c * radians.sin()]), alpha))
        }
        "oklab" => {
            let lab = [number(one, 1.)?, number(two, 0.4)?, number(three, 0.4)?];
            Some(xyz_d65_colour(oklab_to_xyz(lab), alpha))
        }
        "oklch" => {
            let (l, c, h) = (number(one, 1.)?, number(two, 0.4)?, angle(three)?);
            let radians = h.to_radians();
            Some(xyz_d65_colour(oklab_to_xyz([l, c * radians.cos(), c * radians.sin()]), alpha))
        }
        _ => None,
    }
}

/// `color(space c1 c2 c3 / alpha)` of the predefined spaces.
fn color_function(body: &str) -> Option<Hsla> {
    let (parts, alpha) = arguments(body)?;
    let alpha = alpha_of(alpha)?;
    let [space, one, two, three] = parts.as_slice() else { return None };
    let channels = [number(one, 1.)?, number(two, 1.)?, number(three, 1.)?];
    let linear = |gam: fn(f32) -> f32| channels.map(gam);
    match *space {
        "srgb" => Some(from_rgb(channels[0], channels[1], channels[2], alpha)),
        "srgb-linear" => Some(xyz_d65_colour(multiply(&LIN_SRGB_TO_XYZ, channels), alpha)),
        "display-p3" => Some(xyz_d65_colour(multiply(&LIN_P3_TO_XYZ, linear(lin_srgb)), alpha)),
        "a98-rgb" => Some(xyz_d65_colour(multiply(&LIN_A98_TO_XYZ, linear(lin_a98)), alpha)),
        "prophoto-rgb" => Some(xyz_d50_colour(multiply(&LIN_PROPHOTO_TO_XYZ, linear(lin_prophoto)), alpha)),
        "rec2020" => Some(xyz_d65_colour(multiply(&LIN_2020_TO_XYZ, linear(lin_2020)), alpha)),
        "xyz" | "xyz-d65" => Some(xyz_d65_colour(channels, alpha)),
        "xyz-d50" => Some(xyz_d50_colour(channels, alpha)),
        _ => None,
    }
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> (f32, f32, f32) {
    let hue = hue.rem_euclid(360.);
    let saturation = saturation.clamp(0., 1.);
    let lightness = lightness.clamp(0., 1.);
    let channel = |n: f32| {
        let k = (n + hue / 30.).rem_euclid(12.);
        let a = saturation * lightness.min(1. - lightness);
        lightness - a * (k - 3.).min(9. - k).clamp(-1., 1.)
    };
    (channel(0.), channel(8.), channel(4.))
}

type Matrix = [[f64; 3]; 3];

const LIN_SRGB_TO_XYZ: Matrix = [
    [506752. / 1228815., 87881. / 245763., 12673. / 70218.],
    [87098. / 409605., 175762. / 245763., 12673. / 175545.],
    [7918. / 409605., 87881. / 737289., 1001167. / 1053270.],
];
const XYZ_TO_LIN_SRGB: Matrix = [
    [12831. / 3959., -329. / 214., -1974. / 3959.],
    [-851781. / 878810., 1648619. / 878810., 36519. / 878810.],
    [705. / 12673., -2585. / 12673., 705. / 667.],
];
const LIN_P3_TO_XYZ: Matrix = [
    [608311. / 1250200., 189793. / 714400., 198249. / 1000160.],
    [35783. / 156275., 247089. / 357200., 198249. / 2500400.],
    [0., 32229. / 714400., 5220557. / 5000800.],
];
const LIN_A98_TO_XYZ: Matrix = [
    [573536. / 994567., 263643. / 1420810., 187206. / 994567.],
    [591459. / 1989134., 6239551. / 9945670., 374412. / 4972835.],
    [53769. / 1989134., 351524. / 4972835., 4929758. / 4972835.],
];
const LIN_PROPHOTO_TO_XYZ: Matrix = [
    [0.797_766_644_900_642_3, 0.135_181_297_400_533_08, 0.031_347_734_128_392_2],
    [0.288_074_828_819_401_3, 0.711_835_234_241_873, 0.000_089_936_938_725_64],
    [0., 0., 0.825_104_602_510_460_2],
];
const LIN_2020_TO_XYZ: Matrix = [
    [63426534. / 99577255., 20160776. / 139408157., 47086771. / 278816314.],
    [26158966. / 99577255., 472592308. / 697040785., 8267143. / 139408157.],
    [0., 19567812. / 697040785., 295819943. / 278816314.],
];
const D50_TO_D65: Matrix = [
    [0.955_473_421_488_075, -0.023_098_454_948_764_71, 0.063_259_243_200_570_72],
    [-0.028_369_709_333_863_7, 1.009_995_398_081_304_1, 0.021_041_441_191_917_323],
    [0.012_314_014_864_481_998, -0.020_507_649_298_898_964, 1.330_365_926_242_124],
];
const OKLAB_TO_LMS: Matrix = [
    [1., 0.396_337_777_376_174_9, 0.215_803_757_309_913_6],
    [1., -0.105_561_345_815_658_6, -0.063_854_172_825_813_3],
    [1., -0.089_484_177_529_811_9, -1.291_485_548_019_409_2],
];
const LMS_TO_XYZ: Matrix = [
    [1.226_879_875_845_924_3, -0.557_814_994_460_217_1, 0.281_391_045_665_964_7],
    [-0.040_575_745_214_800_8, 1.112_286_803_280_317, -0.071_711_058_065_516_4],
    [-0.076_372_936_674_660_1, -0.421_493_332_402_243_2, 1.586_924_019_836_781_6],
];
const D50: [f64; 3] = [0.3457 / 0.3585, 1., (1. - 0.3457 - 0.3585) / 0.3585];

fn multiply(matrix: &Matrix, vector: [f32; 3]) -> [f32; 3] {
    let vector = vector.map(f64::from);
    matrix.map(|row| row.iter().zip(vector).map(|(a, b)| a * b).sum::<f64>() as f32)
}

fn signed(value: f32, curve: impl Fn(f32) -> f32) -> f32 {
    value.signum() * curve(value.abs())
}

fn lin_srgb(value: f32) -> f32 {
    signed(value, |abs| if abs <= 0.04045 { abs / 12.92 } else { ((abs + 0.055) / 1.055).powf(2.4) })
}

fn gam_srgb(value: f32) -> f32 {
    signed(value, |abs| if abs > 0.003_130_8 { 1.055 * abs.powf(1. / 2.4) - 0.055 } else { 12.92 * abs })
}

fn lin_a98(value: f32) -> f32 {
    signed(value, |abs| abs.powf(563. / 256.))
}

fn lin_prophoto(value: f32) -> f32 {
    signed(value, |abs| if abs <= 16. / 512. { abs / 16. } else { abs.powf(1.8) })
}

fn lin_2020(value: f32) -> f32 {
    signed(value, |abs| abs.powf(2.4))
}

fn lab_to_xyz(lab: [f32; 3]) -> [f32; 3] {
    let kappa = 24389. / 27.;
    let epsilon = 216. / 24389.;
    let [l, a, b] = lab.map(f64::from);
    let f1 = l / 116. + 16. / 116.;
    let f0 = f1 + a / 500.;
    let f2 = f1 - b / 200.;
    let xyz = [
        if f0.powi(3) > epsilon { f0.powi(3) } else { (l / 116. + a / 500.) * (116. / kappa) },
        if l > kappa * epsilon { ((l + 16.) / 116.).powi(3) } else { l / kappa },
        if f2.powi(3) > epsilon { f2.powi(3) } else { (l / 116. - b / 200.) * (116. / kappa) },
    ];
    [(xyz[0] * D50[0]) as f32, (xyz[1] * D50[1]) as f32, (xyz[2] * D50[2]) as f32]
}

fn oklab_to_xyz(lab: [f32; 3]) -> [f32; 3] {
    multiply(&LMS_TO_XYZ, multiply(&OKLAB_TO_LMS, lab).map(|channel| channel.powi(3)))
}

fn xyz_d50_colour(xyz: [f32; 3], alpha: f32) -> Hsla {
    xyz_d65_colour(multiply(&D50_TO_D65, xyz), alpha)
}

fn xyz_d65_colour(xyz: [f32; 3], alpha: f32) -> Hsla {
    let [r, g, b] = multiply(&XYZ_TO_LIN_SRGB, xyz).map(gam_srgb);
    from_rgb(r, g, b, alpha)
}

/// The colour of a name of CSS Color 4.
fn named(name: &str) -> Option<u32> {
    let index = NAMES.binary_search_by(|(known, _)| known.cmp(&name)).ok()?;
    NAMES.get(index).map(|(_, rgb)| *rgb)
}

/// Every named colour of CSS Color 4, in alphabetical order.
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];
