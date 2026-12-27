//! Color arithmetic for jk's surfaces, in `OKLab` so that equal steps look equal in every theme.

/// An RGB color as the terminal reports it.
pub type Rgb = (u8, u8, u8);

type Lab = [f32; 3];

fn linear(channel: u8) -> f32 {
    let value = f32::from(channel) / 255.0;
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn encoded(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let value = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055f32.mul_add(value.powf(1.0 / 2.4), -0.055)
    };
    (value * 255.0).round() as u8
}

fn dot(a: Lab, b: Lab) -> f32 {
    a[0].mul_add(b[0], a[1].mul_add(b[1], a[2] * b[2]))
}

fn lab((r, g, b): Rgb) -> Lab {
    let rgb = [linear(r), linear(g), linear(b)];
    let lms = [
        dot(rgb, [0.412_221_46, 0.536_332_55, 0.051_445_995]).cbrt(),
        dot(rgb, [0.211_903_5, 0.680_699_5, 0.107_396_96]).cbrt(),
        dot(rgb, [0.088_302_46, 0.281_718_85, 0.629_978_7]).cbrt(),
    ];
    [
        dot(lms, [0.210_454_26, 0.793_617_8, -0.004_072_047]),
        dot(lms, [1.977_998_5, -2.428_592_2, 0.450_593_7]),
        dot(lms, [0.025_904_037, 0.782_771_77, -0.808_675_77]),
    ]
}

fn rgb(color: Lab) -> Rgb {
    let lms = [
        dot(color, [1.0, 0.396_337_78, 0.215_803_76]).powi(3),
        dot(color, [1.0, -0.105_561_346, -0.063_854_17]).powi(3),
        dot(color, [1.0, -0.089_484_18, -1.291_485_5]).powi(3),
    ];
    (
        encoded(dot(lms, [4.076_741_7, -3.307_711_6, 0.230_969_94])),
        encoded(dot(lms, [-1.268_438, 2.609_757_4, -0.341_319_4])),
        encoded(dot(lms, [-0.004_196_086_3, -0.703_418_6, 1.707_614_7])),
    )
}

fn distance(a: Lab, b: Lab) -> f32 {
    let difference = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(difference, difference).sqrt()
}

/// Mixes `share` of `to` into `from`.
pub fn mix(from: Rgb, to: Rgb, share: f32) -> Rgb {
    let (from, to) = (lab(from), lab(to));
    rgb(std::array::from_fn(|i| {
        (to[i] - from[i]).mul_add(share, from[i])
    }))
}

/// Moves `from` toward `to` until the step between them is `step`, but never most of the way.
pub fn toward(from: Rgb, to: Rgb, step: f32) -> Rgb {
    let whole = distance(lab(from), lab(to));
    if whole <= f32::EPSILON {
        return from;
    }
    mix(from, to, (step / whole).min(0.6))
}

/// How dark a color looks, from 0 for black to 1 for white.
pub fn lightness(color: Rgb) -> f32 {
    lab(color)[0]
}

/// How far a color is from grey.
pub fn chroma(color: Rgb) -> f32 {
    let [_, a, b] = lab(color);
    a.hypot(b)
}

/// The WCAG contrast ratio.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let luminance =
        |(r, g, b): Rgb| dot([linear(r), linear(g), linear(b)], [0.2126, 0.7152, 0.0722]);
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// Moves text toward black or white, whichever is farther from `background`, until it is readable.
pub fn readable(text: Rgb, background: Rgb, ratio: f32) -> Rgb {
    let (white, black) = ((255, 255, 255), (0, 0, 0));
    let end = if contrast(white, background) > contrast(black, background) {
        white
    } else {
        black
    };
    (0..=10u8)
        .map(|tenth| mix(text, end, f32::from(tenth) / 10.0))
        .find(|color| contrast(*color, background) >= ratio)
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_round_trip() {
        for color in [(15, 20, 31), (253, 246, 227), (72, 127, 212), (0, 0, 0)] {
            assert_eq!(mix(color, (255, 0, 0), 0.0), color);
        }
    }

    #[test]
    fn a_tint_has_more_color_than_its_background() {
        let background = (15, 20, 31);
        let tint = toward(background, (72, 127, 212), 0.12);
        assert!(chroma(tint) > chroma(background) * 2.0);
    }

    #[test]
    fn faint_text_becomes_readable_on_dark_and_light() {
        for background in [(15, 20, 31), (253, 246, 227)] {
            let text = readable((120, 120, 120), background, 4.5);
            assert!(contrast(text, background) >= 4.5);
        }
    }
}
