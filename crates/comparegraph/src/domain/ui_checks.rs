//! Structure checks read from a design copy (ui-design/1): the market-screen archetype, phone checks (tap targets, chrome
//! share, horizontal overflow), a colour-vision check (simulated deuteranopia and protanopia), and the "still loading"
//! detector. Pure, no I/O. Every check is `{ id, group, value, limit, pass, detail }`; a check that cannot be judged is
//! not emitted (never a pass by silence).
use super::ui_design::*;
use serde_json::{json, Value};

/// A tap target is at least this many css px on its short side (WCAG 2.5.5 / Apple HIG).
pub const TAP_MIN_PX: f64 = 44.0;
/// Fixed or sticky chrome (top and bottom bars) may take at most this share of a phone viewport's height.
pub const CHROME_MAX_SHARE: f64 = 0.25;
/// Horizontal overflow tolerated, css px (sub-pixel rounding).
pub const OVERFLOW_SLACK_PX: f64 = 1.0;
/// Two colours are told apart under simulation at this WCAG contrast ratio (the 3:1 of non-text contrast, WCAG 1.4.11) ...
pub const CVD_MIN_RATIO: f64 = 3.0;
/// ... or at this CIE76 colour distance.
pub const CVD_MIN_DELTA_E: f64 = 30.0;
pub const MARKET_ARCHETYPE: &str = "market-screen";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}
/// `rgb(1, 2, 3)`, `rgba(1, 2, 3, .5)`, `rgb(1 2 3 / 50%)`, `#rgb`, `#rrggbb`, `transparent`; anything else is None.
pub fn parse_color(s: &str) -> Option<Rgba> {
    let t = s.trim().to_ascii_lowercase();
    if t == "transparent" {
        return Some(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
    }
    if let Some(h) = t.strip_prefix('#') {
        let hex = |x: &str| u8::from_str_radix(x, 16).ok().map(f64::from);
        return match h.len() {
            3 => Some(Rgba {
                r: hex(&h[0..1].repeat(2))?,
                g: hex(&h[1..2].repeat(2))?,
                b: hex(&h[2..3].repeat(2))?,
                a: 1.0,
            }),
            6 => Some(Rgba { r: hex(&h[0..2])?, g: hex(&h[2..4])?, b: hex(&h[4..6])?, a: 1.0 }),
            _ => None,
        };
    }
    if let Some(l) = t.strip_prefix("lab(").and_then(|x| x.strip_suffix(')')) {
        return parse_lab(l);
    }
    let inner = t.strip_prefix("rgba(").or_else(|| t.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }
    let chan = |p: &str| -> Option<f64> {
        match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().ok().map(|x| x * 2.55),
            None => p.parse::<f64>().ok(),
        }
    };
    let a = match parts.get(3) {
        Some(p) => match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().ok()? / 100.0,
            None => p.parse::<f64>().ok()?,
        },
        None => 1.0,
    };
    Some(Rgba { r: chan(parts[0])?, g: chan(parts[1])?, b: chan(parts[2])?, a })
}
/// The inside of a CSS `lab(L a b / alpha)` (CIE Lab, D50) as sRGB: browsers print their computed colours this way.
fn parse_lab(inner: &str) -> Option<Rgba> {
    let parts: Vec<&str> = inner.split(|c: char| c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }
    let num = |p: &str, pct: f64| -> Option<f64> {
        match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().ok().map(|x| x * pct),
            None => p.parse::<f64>().ok(),
        }
    };
    let (l, a, b) = (num(parts[0], 1.0)?, num(parts[1], 1.25)?, num(parts[2], 1.25)?);
    let alpha = match parts.get(3) {
        Some(p) => num(p, 0.01)?,
        None => 1.0,
    };
    let (eps, kappa) = (216.0 / 24389.0, 24389.0 / 27.0);
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (a / 500.0 + fy, fy - b / 200.0);
    let cube = |f: f64| if f * f * f > eps { f * f * f } else { (116.0 * f - 16.0) / kappa };
    let yr = if l > kappa * eps { fy * fy * fy } else { l / kappa };
    let (x, y, z) = (cube(fx) * 0.96422, yr, cube(fz) * 0.82521);
    // Bradford D50 -> D65, then XYZ -> linear sRGB
    let (x65, y65, z65) = (
        0.9555766 * x - 0.0230393 * y + 0.0631636 * z,
        -0.0282895 * x + 1.0099416 * y + 0.0210077 * z,
        0.0122982 * x - 0.0204830 * y + 1.3299098 * z,
    );
    let lr = 3.2404542 * x65 - 1.5371385 * y65 - 0.4985314 * z65;
    let lg = -0.9692660 * x65 + 1.8760108 * y65 + 0.0415560 * z65;
    let lb = 0.0556434 * x65 - 0.2040259 * y65 + 1.0572252 * z65;
    Some(Rgba { r: delin(lr), g: delin(lg), b: delin(lb), a: alpha })
}
/// `#rrggbb` of a colour (alpha ignored).
pub fn hex_of(c: &Rgba) -> String {
    let q = |x: f64| x.round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", q(c.r), q(c.g), q(c.b))
}
fn lin(c: f64) -> f64 {
    let c = c / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
fn delin(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    255.0 * if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cvd {
    Protanopia,
    Deuteranopia,
}
impl Cvd {
    pub fn name(self) -> &'static str {
        match self {
            Cvd::Protanopia => "protanopia",
            Cvd::Deuteranopia => "deuteranopia",
        }
    }
}
/// Machado, Oliveira and Fernandes 2009, severity 1.0, on linear RGB.
fn cvd_matrix(k: Cvd) -> [[f64; 3]; 3] {
    match k {
        Cvd::Protanopia => [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
        Cvd::Deuteranopia => [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
    }
}
/// The colour as a person with that dichromacy sees it (0..255 sRGB).
pub fn simulate(c: &Rgba, k: Cvd) -> Rgba {
    let v = [lin(c.r), lin(c.g), lin(c.b)];
    let m = cvd_matrix(k);
    let o: Vec<f64> = m.iter().map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2]).collect();
    Rgba { r: delin(o[0]), g: delin(o[1]), b: delin(o[2]), a: c.a }
}
pub fn luminance(c: &Rgba) -> f64 {
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}
pub fn contrast_ratio(a: &Rgba, b: &Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}
fn lab(c: &Rgba) -> [f64; 3] {
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}
pub fn delta_e(a: &Rgba, b: &Rgba) -> f64 {
    let (x, y) = (lab(a), lab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}
fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn check(group: &str, id: &str, value: Value, limit: Value, pass: bool, detail: Vec<String>) -> Value {
    json!({ "id": id, "group": group, "value": value, "limit": limit, "pass": pass, "detail": detail })
}

const INTERACTIVE_TAGS: &[&str] = &["a", "button", "input", "select", "textarea", "summary"];
const INTERACTIVE_ROLES: &[&str] = &["button", "link", "tab", "menuitem", "switch", "checkbox", "radio", "option", "combobox"];
fn interactive(n: &DNode) -> bool {
    INTERACTIVE_TAGS.contains(&n.tag.as_str()) || n.role.as_deref().is_some_and(|r| INTERACTIVE_ROLES.contains(&r))
}
fn nm(n: &DNode) -> String {
    let l = label(n);
    match &n.name {
        Some(x) if !x.is_empty() => format!("{l} \"{x}\""),
        _ => l,
    }
}

/// Phone checks (a viewport of 767 css px or less): tap targets, chrome share of the viewport, horizontal overflow.
pub fn phone_checks(s: &DesignSnapshot, regions: &[SRegion]) -> Vec<Value> {
    if !s.is_phone() {
        return vec![];
    }
    let mut out = vec![];
    // 1. tap targets: the short side of every visible interactive box
    let targets: Vec<&DNode> = s.nodes.iter().filter(|n| n.p >= 0 && interactive(n)).collect();
    let failing: Vec<&&DNode> = targets.iter().filter(|n| n.r#box[2].min(n.r#box[3]) < TAP_MIN_PX).collect();
    out.push(check(
        "phone",
        "tapTargets",
        json!(failing.len()),
        json!(format!("0 of {} below {TAP_MIN_PX}px", targets.len())),
        failing.is_empty(),
        failing
            .iter()
            .take(10)
            .map(|n| format!("{} {}x{}", nm(n), r1(n.r#box[2]), r1(n.r#box[3])))
            .collect(),
    ));
    // 2. chrome: the bars and every other fixed or sticky strip, counted once
    let bars: Vec<&SRegion> = regions.iter().filter(|r| r.kind == "topbar" || r.kind == "bottombar").collect();
    let in_bar = |n: &DNode| bars.iter().any(|r| (n.r#box[1] >= r.y - 0.5) && (n.r#box[1] + n.r#box[3] <= r.y + r.h + 0.5));
    let mut chrome: f64 = bars.iter().map(|r| r.h).sum();
    let mut detail: Vec<String> = bars.iter().map(|r| format!("{} {}px", r.kind, r1(r.h))).collect();
    for n in s.nodes.iter().filter(|n| {
        n.p >= 0
            && matches!(n.pos.as_deref(), Some("fixed" | "sticky"))
            && n.r#box[2] >= s.width * 0.9
            && n.r#box[3] <= s.height * 0.4
            && !in_bar(n)
    }) {
        // a fixed strip that covers a bar already counted is the same pixels
        chrome += n.r#box[3];
        detail.push(format!("{} {}px", nm(n), r1(n.r#box[3])));
    }
    let share = (chrome / s.height).min(1.0) + 0.0; // + 0.0: an empty sum is -0.0
    out.push(check("phone", "chromeShare", json!(r2(share)), json!(format!("<={CHROME_MAX_SHARE}")), share <= CHROME_MAX_SHARE, detail));
    // 3. horizontal overflow: a box that sticks out of the viewport, unless it sits in its own horizontal scroller
    let mut worst = 0.0f64;
    let mut over: Vec<String> = vec![];
    for n in s.nodes.iter().filter(|n| n.p >= 0 && n.tag != "html" && n.tag != "body") {
        if s.has_scroll_x_ancestor(n.i) {
            continue;
        }
        let right = n.r#box[0] + n.r#box[2] - s.width;
        if right > OVERFLOW_SLACK_PX {
            worst = worst.max(right);
            if over.len() < 5 {
                over.push(format!("{} ends {}px past the right edge", nm(n), r1(right)));
            }
        }
    }
    out.push(check("phone", "horizontalOverflow", json!(r1(worst)), json!(format!("<={OVERFLOW_SLACK_PX}px")), worst <= OVERFLOW_SLACK_PX, over));
    out
}

const PAIRS: &[(&str, &str)] = &[
    ("yes", "no"),
    ("buy", "sell"),
    ("up", "down"),
    ("long", "short"),
    ("over", "under"),
    ("win", "lose"),
    ("bull", "bear"),
    ("gain", "loss"),
];
const ACTION_VERBS: &[&str] = &["buy", "bet", "sell", "trade"];
/// The word of a label that names its side: `Buy Yes` is `yes`, `Buy` alone is `buy`.
fn pair_word(n: &DNode) -> Option<String> {
    let name = n.name.as_deref()?;
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_ascii_lowercase()).collect();
    words.iter().find(|w| !ACTION_VERBS.contains(&w.as_str())).or_else(|| words.first()).cloned()
}
/// The children of every node, once; node `i` sits at index `i`.
fn kids_of(s: &DesignSnapshot) -> Vec<Vec<usize>> {
    let mut k = vec![vec![]; s.nodes.len()];
    for n in &s.nodes {
        if n.p >= 0 && (n.p as usize) < k.len() {
            k[n.p as usize].push(n.i);
        }
    }
    k
}
/// The words a node and everything under it say, in document order: a button whose label sits in child spans reads `Yes 37c`.
fn label_text(s: &DesignSnapshot, kids: &[Vec<usize>], i: usize) -> String {
    let mut out: Vec<&str> = vec![];
    let mut stack = vec![i];
    while let Some(x) = stack.pop() {
        if let Some(t) = s.nodes[x].name.as_deref().filter(|t| !t.is_empty()) {
            out.push(t);
        }
        stack.extend(kids[x].iter().rev());
    }
    out.join(" ")
}
fn control_of(s: &DesignSnapshot, i: usize) -> Option<usize> {
    let mut cur = i as i64;
    while cur >= 0 {
        let n = &s.nodes[cur as usize];
        if n.tag == "html" || n.tag == "body" {
            break;
        }
        if interactive(n) {
            return Some(n.i);
        }
        cur = n.p;
    }
    None
}
fn opaque(n: &DNode, key: &str) -> Option<Rgba> {
    n.s.get(key).and_then(|v| parse_color(v)).filter(|c| c.a > 0.05)
}
/// The colour a paired control is drawn in: its fill (the nearest opaque background on the label, the control or a box hugging
/// it, never the page behind it), else its border, else the colour of its label text.
fn swatch(s: &DesignSnapshot, label: usize, control: Option<usize>) -> Option<Rgba> {
    let ctl = control.unwrap_or(label);
    let cb = s.nodes[ctl].r#box;
    let mut cur = label as i64;
    let mut passed = control.is_none();
    while cur >= 0 {
        let n = &s.nodes[cur as usize];
        if n.tag == "html" || n.tag == "body" {
            break;
        }
        if passed && !(n.r#box[2] <= cb[2] * 1.6 + 1.0 && n.r#box[3] <= cb[3] * 1.6 + 1.0) {
            break;
        }
        if let Some(c) = opaque(n, "background-color") {
            return Some(c);
        }
        if n.i == ctl {
            passed = true;
        }
        cur = n.p;
    }
    opaque(&s.nodes[ctl], "border-color")
        .or_else(|| opaque(&s.nodes[label], "border-color"))
        .or_else(|| {
            // a translucent text colour is judged over what it is drawn on (the nearest opaque background above it, else white)
            let t = s.nodes[label].s.get("color").and_then(|v| parse_color(v))?;
            let mut bg = Rgba { r: 255.0, g: 255.0, b: 255.0, a: 1.0 };
            let mut cur = s.nodes[label].p;
            while cur >= 0 {
                if let Some(c) = opaque(&s.nodes[cur as usize], "background-color") {
                    bg = c;
                    break;
                }
                cur = s.nodes[cur as usize].p;
            }
            Some(Rgba { r: t.r * t.a + bg.r * (1.0 - t.a), g: t.g * t.a + bg.g * (1.0 - t.a), b: t.b * t.a + bg.b * (1.0 - t.a), a: 1.0 })
        })
}
/// Paired colours (yes/no, buy/sell, up/down ...) told apart under simulated protanopia and deuteranopia. The pair is read off
/// the controls (buttons, tabs, radios) when there are any; a plain label is only used when no control carries the word.
pub fn colour_vision_checks(s: &DesignSnapshot) -> Vec<Value> {
    let mut out = vec![];
    for (a, b) in PAIRS {
        let find = |w: &str| {
            let hits: Vec<&DNode> = s.nodes.iter().filter(|n| n.p >= 0 && pair_word(n).as_deref() == Some(w)).collect();
            hits.iter()
                .find(|n| control_of(s, n.i).is_some())
                .or_else(|| hits.first())
                .map(|n| (n.i, control_of(s, n.i)))
        };
        let (Some((ia, ca_ctl)), Some((ib, cb_ctl))) = (find(a), find(b)) else { continue };
        let (Some(ca), Some(cb)) = (swatch(s, ia, ca_ctl), swatch(s, ib, cb_ctl)) else { continue };
        let (na, nb) = (&s.nodes[ia], &s.nodes[ib]);
        for k in [Cvd::Deuteranopia, Cvd::Protanopia] {
            let (sa, sb) = (simulate(&ca, k), simulate(&cb, k));
            let (ratio, de) = (contrast_ratio(&sa, &sb), delta_e(&sa, &sb));
            let pass = ratio >= CVD_MIN_RATIO || de >= CVD_MIN_DELTA_E;
            out.push(check(
                "colour-vision",
                &format!("colourVision:{}:{a}/{b}", k.name()),
                json!({ "contrast": r2(ratio), "deltaE": r1(de) }),
                json!(format!("contrast>={CVD_MIN_RATIO} or deltaE>={CVD_MIN_DELTA_E}")),
                pass,
                vec![
                    format!("{a} {} seen as {}", hex_of(&ca), hex_of(&sa)),
                    format!("{b} {} seen as {}", hex_of(&cb), hex_of(&sb)),
                    format!("from {} and {}", nm(na), nm(nb)),
                ],
            ));
        }
    }
    out
}
/// `ui colour-vision FILE --pair SEL_A SEL_B`: two controls told apart as a person with normal sight, protanopia and deuteranopia sees them.
/// A selector is the `capture:` grammar (`@N`, `#id`, `.class`, `[data-testid=x]`, `text:Yes` ...). Each control's fill is the colour it is
/// really drawn in (the nearest opaque background at or around it, never the page behind it, as in the market-screen check) and its ink the
/// colour of its label; both are reported, with the fill-to-fill deltaE and contrast and each control's ink-on-fill contrast.
pub fn colour_vision_pair(s: &DesignSnapshot, a: &str, b: &str) -> std::result::Result<Value, String> {
    let nodes = serde_json::to_value(&s.nodes).map_err(|e| e.to_string())?;
    let nodes = nodes.as_array().cloned().unwrap_or_default();
    let kids = kids_of(s);
    let side = |sel: &str| -> std::result::Result<(Value, Rgba, Option<Rgba>), String> {
        let (node, via) = comparegraph_score::reviews::select_node_how(&nodes, sel).map_err(|c| {
            if c.is_empty() { format!("selector `{sel}` matches no element of the capture") } else { format!("selector `{sel}` matches several elements ({}); pick one with @N", c.join(", ")) }
        })?;
        let i = node["i"].as_u64().unwrap_or(0) as usize;
        let ctl = control_of(s, i);
        let fill = swatch(s, i, ctl).ok_or_else(|| format!("`{sel}` (@{i}) has no opaque fill, border or text colour to judge"))?;
        let text_node = std::iter::once(i).chain(s.descendants(i).map(|d| d.i)).find(|x| s.nodes[*x].name.is_some() && s.nodes[*x].s.contains_key("color")).unwrap_or(i);
        let ink = s.nodes[text_node].s.get("color").and_then(|v| parse_color(v)).map(|t| Rgba { r: t.r * t.a + fill.r * (1.0 - t.a), g: t.g * t.a + fill.g * (1.0 - t.a), b: t.b * t.a + fill.b * (1.0 - t.a), a: 1.0 });
        Ok((json!({ "selector": sel, "matched": via, "node": i, "tag": s.nodes[i].tag, "label": label_text(s, &kids, i), "control": ctl, "fill": hex_of(&fill), "ink": ink.as_ref().map(hex_of) }), fill, ink))
    };
    let ((ja, fa, ia), (jb, fb, ib)) = (side(a)?, side(b)?);
    let views: [(&str, Option<Cvd>); 3] = [("normal", None), ("protanopia", Some(Cvd::Protanopia)), ("deuteranopia", Some(Cvd::Deuteranopia))];
    let seen = |c: &Rgba, k: Option<Cvd>| k.map_or(*c, |k| simulate(c, k));
    let mut rows = vec![];
    for (name, k) in views {
        let (sa, sb) = (seen(&fa, k), seen(&fb, k));
        let (ratio, de) = (contrast_ratio(&sa, &sb), delta_e(&sa, &sb));
        let ink_on = |ink: &Option<Rgba>, fill: &Rgba| ink.map(|i| r2(contrast_ratio(&seen(&i, k), &seen(fill, k))));
        rows.push(json!({
            "vision": name, "deltaE": r1(de), "contrast": r2(ratio), "pass": ratio >= CVD_MIN_RATIO || de >= CVD_MIN_DELTA_E,
            "a": { "fill": hex_of(&sa), "inkContrast": ink_on(&ia, &fa) }, "b": { "fill": hex_of(&sb), "inkContrast": ink_on(&ib, &fb) },
        }));
    }
    Ok(json!({ "a": ja, "b": jb, "views": rows, "limit": format!("contrast>={CVD_MIN_RATIO} or deltaE>={CVD_MIN_DELTA_E}"), "note": "fill = the nearest opaque background at or around the control; ink = the label's text colour over that fill; simulation: Machado 2009, severity 1.0" }))
}
/// An outcome price button: an interactive box that reads `Yes 62¢`, `Buy No 38%`, `Over 2.5 1.90` ... (its words may sit in child spans).
fn is_outcome_button(s: &DesignSnapshot, kids: &[Vec<usize>], n: &DNode) -> bool {
    if !interactive(n) {
        return false;
    }
    let text = label_text(s, kids, n.i);
    if text.chars().count() > 40 || !text.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let w = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_ascii_lowercase()).find(|w| !ACTION_VERBS.contains(&w.as_str()));
    PAIRS.iter().any(|(a, b)| w.as_deref().is_some_and(|w| w == *a || w == *b))
}
fn outcome_buttons(s: &DesignSnapshot, kids: &[Vec<usize>]) -> usize {
    let hits: Vec<usize> = s.nodes.iter().filter(|n| n.p >= 0 && is_outcome_button(s, kids, n)).map(|n| n.i).collect();
    // a card that holds the buttons is not one itself
    hits.iter().filter(|h| !hits.iter().any(|o| o != *h && s.contains(**h, *o))).count()
}
fn matches_words(n: &DNode, words: &[&str]) -> bool {
    let hay = format!("{} {}", n.name.as_deref().unwrap_or(""), n.id.as_deref().unwrap_or("")).to_ascii_lowercase();
    words.iter().any(|w| hay.contains(w))
}
fn is_chart(s: &DesignSnapshot, n: &DNode) -> bool {
    let shape = matches!(n.tag.as_str(), "canvas" | "svg" | "figure") || n.role.as_deref() == Some("img");
    let named = matches_words(n, &["chart", "graph", "price history"]);
    let min_w = if s.is_phone() { s.width * 0.6 } else { s.width * 0.3 };
    (shape || named) && n.r#box[2] >= min_w && n.r#box[3] >= 100.0
}
fn is_named_ticket(s: &DesignSnapshot, n: &DNode) -> bool {
    matches_words(n, &["order", "ticket", "trade", "bet slip", "betslip", "place bet", "stake"])
        && n.tag != "button"
        && s.descendants(n.i).any(|d| d.tag == "input")
        && s.descendants(n.i).any(|d| d.tag == "button" || d.role.as_deref() == Some("button"))
}
const SUBMIT_WORDS: &[&str] = &["buy", "sell", "bet", "trade", "place", "submit", "confirm", "order", "predict", "stake", "invest"];
/// The order ticket: a region named like one, else the smallest box that is not a page-wide band and holds an amount input (a
/// field that is not a hidden 1px radio) next to a submit-like button (Buy, Trade, Place order ...).
pub fn ticket_node(s: &DesignSnapshot, regions: &[SRegion]) -> Option<usize> {
    if let Some(n) = s.nodes.iter().find(|n| n.p >= 0 && is_named_ticket(s, n)) {
        return Some(n.i);
    }
    let kids = kids_of(s);
    let area = s.width * s.height;
    for inp in s.nodes.iter().filter(|n| n.p >= 0 && n.tag == "input" && n.r#box[2] >= 8.0 && n.r#box[3] >= 15.0) {
        let mut cur = inp.p;
        for _ in 0..10 {
            if cur < 0 {
                break;
            }
            let a = &s.nodes[cur as usize];
            if a.tag == "html" || a.tag == "body" || a.r#box[2] * a.r#box[3] > area * 0.5 || (!s.is_phone() && a.r#box[2] > s.width * 0.6) {
                break;
            }
            let submit = s.descendants(a.i).any(|d| {
                d.i != inp.i && interactive(d) && d.tag != "input" && {
                    let t = label_text(s, &kids, d.i).to_ascii_lowercase();
                    t.chars().count() <= 40 && t.split(|c: char| !c.is_alphanumeric()).any(|w| SUBMIT_WORDS.contains(&w))
                }
            });
            if submit {
                return Some(a.i);
            }
            cur = a.p;
        }
    }
    if s.is_phone() {
        for r in regions.iter().filter(|r| matches!(r.kind.as_str(), "sheet" | "bottombar")) {
            if let Some(b) = s.nodes.iter().find(|n| {
                (n.tag == "button" || n.role.as_deref() == Some("button"))
                    && matches_words(n, &["buy", "bet", "trade"])
                    && n.r#box[1] >= r.y - 0.5
                    && n.r#box[1] + n.r#box[3] <= r.y + r.h + 0.5
            }) {
                return Some(b.i);
            }
        }
    }
    None
}
/// The signals of a market screen found in a snapshot: outcome price buttons, a chart, an order ticket, positions.
pub fn market_signals(s: &DesignSnapshot, regions: &[SRegion]) -> (usize, usize, bool, usize) {
    let kids = kids_of(s);
    let buttons = outcome_buttons(s, &kids);
    let charts = s.nodes.iter().filter(|n| n.p >= 0 && is_chart(s, n)).count();
    let ticket = ticket_node(s, regions).is_some();
    let positions = s
        .nodes
        .iter()
        .filter(|n| n.p >= 0 && matches_words(n, &["position", "your bets", "my bets", "portfolio", "open orders", "holdings"]))
        .count();
    (buttons, charts, ticket, positions)
}
/// How many content columns of the structure are really the order ticket (a column after main or before it that holds the
/// ticket): a market screen's ticket rides beside the question and is not a third reading column.
pub fn ticket_columns(s: &DesignSnapshot, st: &Structure) -> usize {
    let Some(t) = ticket_node(s, &st.regions) else { return 0 };
    let b = s.nodes[t].r#box;
    let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let hit = st.regions.iter().any(|r| {
        matches!(r.kind.as_str(), "list-pane" | "detail-pane") && cx >= r.x && cx <= r.x + r.w && cy >= r.y && cy <= r.y + r.h
    });
    usize::from(hit)
}
/// The market-screen archetype: a question page with outcome price buttons, a chart, an order ticket and positions.
pub fn market_checks(s: &DesignSnapshot, regions: &[SRegion]) -> Vec<Value> {
    let (buttons, charts, ticket, positions) = market_signals(s, regions);
    vec![
        check("market", "outcomePriceButtons", json!(buttons), json!(">=2"), buttons >= 2, vec!["interactive boxes named Yes/No (or Buy/Sell, Up/Down ...) with a price".into()]),
        check("market", "chart", json!(charts), json!(">=1"), charts >= 1, vec!["a canvas, svg or figure of at least 30% of the viewport width (60% on a phone) and 100px tall".into()]),
        check("market", "orderTicket", json!(ticket), json!(true), ticket, vec!["a region named order/ticket/trade/stake with an input and a button; on a phone a sticky buy bar or sheet also counts".into()]),
        check("market", "positions", json!(positions), json!(">=1"), positions >= 1, vec!["a region named positions, your bets, portfolio or open orders (absent when signed out: say so, do not hide it)".into()]),
    ]
}
/// `market-screen` when the capture shows price buttons and a chart; None otherwise.
pub fn infer_archetype(s: &DesignSnapshot, regions: &[SRegion]) -> Option<&'static str> {
    let (buttons, charts, ticket, _) = market_signals(s, regions);
    (buttons >= 2 && (charts >= 1 || ticket)).then_some(MARKET_ARCHETYPE)
}

/// The built-in `structure` limits of an archetype class, used when `ui/archetypes.json` has none for it.
pub fn default_structure_limits(archetype: &str, class: &str) -> Option<Value> {
    match (archetype, class) {
        (MARKET_ARCHETYPE, "phone") => Some(json!({ "navColumns": "=0", "contentColumns": "=1", "navPlacement": ["bottom", "top"], "masterDetail": false })),
        (MARKET_ARCHETYPE, _) => Some(json!({ "navColumns": "<=1", "contentColumns": "<=3", "navPlacement": ["left-rail", "left-sidebar", "top"] })),
        _ => None,
    }
}

const LOADING_WORDS: &[&str] = &["loading", "please wait", "fetching", "just a moment", "connecting"];
/// Why a capture looks like it was taken before the page had its data: a visible "Loading..." label, a progress role, or a
/// screen with almost no text. Empty when nothing suggests it.
pub fn loading_signals(s: &DesignSnapshot) -> Vec<String> {
    let mut out = vec![];
    if main_content_present(s) {
        return out; // a populated page with a progress bar (an XP bar) or a decorative skeleton is not loading
    }
    for n in s.nodes.iter().filter(|n| n.p >= 0) {
        let name = n.name.as_deref().unwrap_or("").trim().to_ascii_lowercase();
        let name = name.trim_end_matches(['.', '\u{2026}', ' ']);
        if LOADING_WORDS.iter().any(|w| name == *w || (name.starts_with(w) && name.len() <= w.len() + 14)) {
            out.push(format!("{} says \"{}\"", nm(n), n.name.as_deref().unwrap_or("")));
        } else if n.role.as_deref() == Some("progressbar") {
            out.push(format!("{} is a progress bar", nm(n)));
        }
        if out.len() >= 5 {
            break;
        }
    }
    let named = s.nodes.iter().filter(|n| n.p >= 0 && n.name.as_deref().is_some_and(|x| !x.is_empty())).count();
    if out.is_empty() && s.nodes.len() > 2 && named <= 2 {
        out.push(format!("only {named} element(s) carry text: the page may not have rendered its data"));
    }
    out
}
/// The main content is there: a dozen text-carrying elements, or half that many and a heading.
pub fn main_content_present(s: &DesignSnapshot) -> bool {
    let named = s.nodes.iter().filter(|n| n.p >= 0 && n.name.as_deref().is_some_and(|x| !x.is_empty())).count();
    let heading = s.nodes.iter().any(|n| {
        n.p >= 0 && n.name.as_deref().is_some_and(|x| !x.is_empty()) && (matches!(n.tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") || n.role.as_deref() == Some("heading"))
    });
    named >= 12 || (heading && named >= 6)
}
/// Whether a capture is a loading screen: its own signs, or the capture's flag when the main content is not there to say otherwise.
pub fn looks_loading(s: &DesignSnapshot) -> bool {
    !loading_signals(s).is_empty() || (s.loading && !main_content_present(s))
}
/// The explicit truncation warning of a capture, with counts; None when nothing was cut.
pub fn truncation_warning(s: &DesignSnapshot) -> Option<String> {
    let c = &s.completeness;
    c.truncated.then(|| {
        format!(
            "{} {}: truncated, {} of {} elements kept ({} dropped); raise --max-nodes in the capture",
            s.screen,
            s.viewport,
            c.nodes_kept,
            c.nodes_total,
            c.nodes_total.saturating_sub(c.nodes_kept)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(i: usize, p: i64, tag: &str, b: [f64; 4]) -> DNode {
        DNode { i, p, tag: tag.into(), r#box: b, ..Default::default() }
    }
    fn named(mut x: DNode, name: &str) -> DNode {
        x.name = Some(name.into());
        x
    }
    fn styled(mut x: DNode, k: &str, v: &str) -> DNode {
        x.s.insert(k.into(), v.into());
        x
    }
    fn snap(w: f64, h: f64, nodes: Vec<DNode>) -> DesignSnapshot {
        DesignSnapshot {
            schema: DESIGN_SCHEMA.into(),
            product: "p".into(),
            screen: "s".into(),
            viewport: format!("{w}x{h}"),
            width: w,
            height: h,
            seat: String::new(),
            archetype: None,
            image: None,
            completeness: Default::default(),
            warnings: vec![],
            loading: false,
            nodes,
        }
    }
    fn root(w: f64, h: f64) -> Vec<DNode> {
        vec![n(0, -1, "html", [0.0, 0.0, w, h]), n(1, 0, "body", [0.0, 0.0, w, h])]
    }

    #[test]
    fn colours_parse() {
        assert_eq!(parse_color("rgb(10, 20, 30)").map(|c| hex_of(&c)).as_deref(), Some("#0a141e"));
        assert_eq!(parse_color("rgba(0, 0, 0, 0.5)").unwrap().a, 0.5);
        assert_eq!(parse_color("rgb(0 0 0 / 50%)").unwrap().a, 0.5);
        assert_eq!(hex_of(&parse_color("#fff").unwrap()), "#ffffff");
        assert_eq!(parse_color("transparent").unwrap().a, 0.0);
        assert!(parse_color("color(display-p3 1 0 0)").is_none());
    }
    #[test]
    fn simulation_collapses_red_and_green_but_keeps_blue_and_orange() {
        // a pair of equal luminance that differs only in red/green stays apart for a typical eye, not for a dichromat
        let red = parse_color("#d63a2f").unwrap();
        let green = parse_color("#2fa34a").unwrap();
        let d = delta_e(&simulate(&red, Cvd::Deuteranopia), &simulate(&green, Cvd::Deuteranopia));
        assert!(d < CVD_MIN_DELTA_E, "red/green dE under deuteranopia {d}");
        let blue = parse_color("#1f5fbf").unwrap();
        let orange = parse_color("#f0a030").unwrap();
        let d2 = delta_e(&simulate(&blue, Cvd::Protanopia), &simulate(&orange, Cvd::Protanopia));
        assert!(d2 >= CVD_MIN_DELTA_E, "blue/orange dE under protanopia {d2}");
        // black and white keep their contrast
        let k = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let w = Rgba { r: 255.0, g: 255.0, b: 255.0, a: 1.0 };
        assert!(contrast_ratio(&simulate(&k, Cvd::Deuteranopia), &simulate(&w, Cvd::Deuteranopia)) > 15.0);
    }
    fn yes_no(yes: &str, no: &str) -> DesignSnapshot {
        let mut v = root(390.0, 844.0);
        v.push(styled(named(n(2, 1, "button", [10.0, 400.0, 170.0, 48.0]), "Yes 62c"), "background-color", yes));
        v.push(styled(named(n(3, 1, "button", [200.0, 400.0, 170.0, 48.0]), "No 38c"), "background-color", no));
        snap(390.0, 844.0, v)
    }
    #[test]
    fn red_green_yes_no_fails_the_colour_vision_check_and_blue_orange_passes() {
        let bad = colour_vision_checks(&yes_no("rgb(214, 58, 47)", "rgb(47, 163, 74)"));
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad.iter().all(|c| c["pass"] == false), "{bad:?}");
        assert_eq!(bad[0]["id"], "colourVision:deuteranopia:yes/no");
        assert_eq!(bad[1]["id"], "colourVision:protanopia:yes/no");
        let good = colour_vision_checks(&yes_no("rgb(31, 95, 191)", "rgb(240, 160, 48)"));
        assert!(good.iter().all(|c| c["pass"] == true), "{good:?}");
    }
    #[test]
    fn lab_colours_parse_to_srgb() {
        assert_eq!(hex_of(&parse_color("lab(100 0 0)").unwrap()), "#ffffff");
        assert_eq!(hex_of(&parse_color("lab(0 0 0)").unwrap()), "#000000");
        let red = parse_color("lab(54.29 80.80 69.89)").unwrap();
        assert!(red.r > 252.0 && red.g < 4.0 && red.b < 4.0, "{red:?}");
        assert_eq!(parse_color("lab(50 10 10 / 50%)").unwrap().a, 0.5);
        assert!(parse_color("lab(50 10)").is_none());
    }
    /// two description-list rows `Yes` / `No` in plain white-on-white text, then two filled buttons
    fn dt_then_buttons(yes: &str, no: &str) -> DesignSnapshot {
        let mut v = root(390.0, 844.0);
        v.push(styled(named(n(2, 1, "dt", [10.0, 10.0, 60.0, 20.0]), "Yes"), "color", "rgb(255, 255, 255)"));
        v.push(styled(named(n(3, 1, "dt", [10.0, 40.0, 60.0, 20.0]), "No"), "color", "rgb(255, 255, 255)"));
        let mut b1 = styled(n(4, 1, "button", [10.0, 400.0, 170.0, 48.0]), "background-color", yes);
        b1.name = None;
        let mut b2 = styled(n(6, 1, "button", [200.0, 400.0, 170.0, 48.0]), "background-color", no);
        b2.name = None;
        v.push(b1);
        v.push(styled(named(n(5, 4, "span", [20.0, 410.0, 60.0, 20.0]), "Buy Yes"), "color", "rgb(255, 255, 255)"));
        v.push(b2);
        v.push(styled(named(n(7, 6, "span", [210.0, 410.0, 60.0, 20.0]), "Buy No"), "color", "rgb(255, 255, 255)"));
        snap(390.0, 844.0, v)
    }
    #[test]
    fn the_pair_is_read_off_the_buttons_fills_not_a_white_dt_label() {
        let bad = colour_vision_checks(&dt_then_buttons("rgb(214, 58, 47)", "rgb(47, 163, 74)"));
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad.iter().all(|c| c["pass"] == false && c["value"]["deltaE"].as_f64().unwrap() > 0.0), "{bad:?}");
        assert!(bad[0]["detail"][0].as_str().unwrap().contains("#d63a2f"), "{bad:?}");
        let good = colour_vision_checks(&dt_then_buttons("rgb(31, 95, 191)", "rgb(240, 160, 48)"));
        assert!(good.iter().all(|c| c["pass"] == true), "{good:?}");
    }
    #[test]
    fn an_unfilled_button_pair_is_read_off_its_label_colours_and_a_border_beats_them() {
        let mut v = root(1280.0, 800.0);
        v.push(styled(n(2, 1, "button", [10.0, 10.0, 130.0, 32.0]), "background-color", "rgba(0, 0, 0, 0)"));
        v.push(styled(named(n(3, 2, "span", [20.0, 15.0, 30.0, 20.0]), "Yes"), "color", "rgb(214, 58, 47)"));
        v.push(n(4, 1, "button", [200.0, 10.0, 130.0, 32.0]));
        v.push(styled(named(n(5, 4, "span", [210.0, 15.0, 30.0, 20.0]), "No"), "color", "rgb(47, 163, 74)"));
        let c = colour_vision_checks(&snap(1280.0, 800.0, v.clone()));
        assert!(c.iter().all(|x| x["pass"] == false && x["value"]["deltaE"].as_f64().unwrap() > 0.0), "{c:?}");
        v[2] = styled(v[2].clone(), "border-color", "rgb(31, 95, 191)");
        v[4] = styled(v[4].clone(), "border-color", "rgb(240, 160, 48)");
        let c = colour_vision_checks(&snap(1280.0, 800.0, v));
        assert!(c.iter().all(|x| x["pass"] == true), "{c:?}");
    }
    #[test]
    fn button_labels_in_child_spans_are_outcome_price_buttons() {
        let mut v = root(1280.0, 800.0);
        for (k, (word, price)) in [("Buy Yes", "19\u{a2}"), ("Buy No", "84\u{a2}")].into_iter().enumerate() {
            let b = 2 + k * 3;
            v.push(n(b, 1, "button", [10.0 + 150.0 * k as f64, 600.0, 140.0, 40.0]));
            v.push(named(n(b + 1, b as i64, "span", [20.0 + 150.0 * k as f64, 610.0, 50.0, 20.0]), word));
            v.push(named(n(b + 2, b as i64, "span", [80.0 + 150.0 * k as f64, 610.0, 30.0, 20.0]), price));
        }
        // a row card that holds them, role=button, is not a third button
        let mut card = n(8, 1, "div", [0.0, 590.0, 600.0, 60.0]);
        card.role = Some("button".into());
        v.push(card);
        let s = snap(1280.0, 800.0, v);
        assert_eq!(market_signals(&s, &[]).0, 2);
    }
    #[test]
    fn an_unnamed_region_with_an_amount_input_and_a_trade_button_is_the_ticket() {
        let mut v = root(1280.0, 800.0);
        v.push(n(2, 1, "div", [889.0, 131.0, 352.0, 394.0]));
        v.push(n(3, 2, "span", [923.0, 330.0, 240.0, 23.0]));
        v.push(n(4, 3, "input", [968.0, 330.0, 100.0, 23.0]));
        v.push(n(5, 2, "button", [906.0, 460.0, 318.0, 40.0]));
        v.push(named(n(6, 5, "span", [1000.0, 470.0, 40.0, 20.0]), "Trade"));
        let s = snap(1280.0, 800.0, v);
        assert_eq!(ticket_node(&s, &[]), Some(2));
        // a search box in a full-width header with a Log in button is not a ticket, nor is a hidden 1px radio
        let mut w = root(1280.0, 800.0);
        w.push(n(2, 1, "header", [0.0, 0.0, 1280.0, 60.0]));
        w.push(n(3, 2, "input", [400.0, 10.0, 400.0, 38.0]));
        w.push(named(n(4, 2, "button", [1100.0, 10.0, 60.0, 38.0]), "Buy"));
        w.push(n(5, 1, "div", [900.0, 100.0, 300.0, 200.0]));
        w.push(n(6, 5, "input", [0.0, 0.0, 1.0, 1.0]));
        w.push(named(n(7, 5, "button", [900.0, 200.0, 100.0, 40.0]), "Buy"));
        assert_eq!(ticket_node(&snap(1280.0, 800.0, w), &[]), None);
    }
    #[test]
    fn the_ticket_column_is_not_a_content_column() {
        let mut v = root(1280.0, 800.0);
        v.push(n(2, 1, "div", [900.0, 100.0, 340.0, 400.0]));
        v.push(n(3, 2, "input", [920.0, 200.0, 200.0, 30.0]));
        v.push(named(n(4, 2, "button", [920.0, 300.0, 200.0, 40.0]), "Trade"));
        let s = snap(1280.0, 800.0, v);
        let region = |kind: &str, x: f64, w: f64| SRegion {
            kind: kind.into(), edge: "center".into(), x, y: 60.0, w, h: 740.0, share: w / 1280.0, scrolls: false,
            collapsible: false, node: "div".into(), how: "t".into(), has_nav: false,
        };
        let mk = |regions: Vec<SRegion>| Structure {
            schema: STRUCTURE_SCHEMA.into(), viewport: s.viewport.clone(), width: 1280.0, height: 800.0, nav_placement: "top".into(),
            nav_columns: 0, content_columns: regions.len(), master_detail: true, content_max_width: 800.0, details_open: "pane".into(), regions,
        };
        assert_eq!(ticket_columns(&s, &mk(vec![region("list-pane", 0.0, 200.0), region("main", 200.0, 700.0), region("detail-pane", 900.0, 340.0)])), 1);
        assert_eq!(ticket_columns(&s, &mk(vec![region("main", 0.0, 880.0)])), 0);
    }
    #[test]
    fn a_populated_page_with_a_progress_bar_is_not_loading_and_a_bare_one_is() {
        let mut v = root(1280.0, 800.0);
        v.push(named(n(2, 1, "h1", [0.0, 0.0, 300.0, 30.0]), "Today"));
        for k in 0..12 {
            v.push(named(n(3 + k, 1, "p", [0.0, 40.0 + 20.0 * k as f64, 300.0, 20.0]), &format!("Row {k}")));
        }
        let mut bar = n(30, 1, "div", [0.0, 700.0, 200.0, 8.0]);
        bar.role = Some("progressbar".into());
        v.push(bar.clone());
        let mut s = snap(1280.0, 800.0, v);
        assert!(loading_signals(&s).is_empty());
        s.loading = true; // the capture's own flag does not outvote the content
        assert!(!looks_loading(&s));
        let mut bare = root(1280.0, 800.0);
        bare.push(bar);
        let mut s2 = snap(1280.0, 800.0, bare);
        assert!(loading_signals(&s2)[0].contains("progress bar"));
        s2.loading = true;
        assert!(looks_loading(&s2));
    }
    #[test]
    fn a_dim_tab_and_a_bright_tab_of_one_ink_differ_by_how_much_ink_shows() {
        let mut v = root(1280.0, 800.0);
        v.push(n(2, 1, "button", [10.0, 10.0, 40.0, 20.0]));
        v.push(styled(named(n(3, 2, "span", [10.0, 10.0, 30.0, 18.0]), "Buy"), "color", "rgba(0, 0, 0, 0.9)"));
        v.push(n(4, 1, "button", [60.0, 10.0, 40.0, 20.0]));
        v.push(styled(named(n(5, 4, "span", [60.0, 10.0, 30.0, 18.0]), "Sell"), "color", "rgba(0, 0, 0, 0.3)"));
        let c = colour_vision_checks(&snap(1280.0, 800.0, v));
        assert!(c.iter().all(|x| x["value"]["deltaE"].as_f64().unwrap() > 30.0), "{c:?}");
    }
    #[test]
    fn no_pair_no_colour_check() {
        assert!(colour_vision_checks(&snap(390.0, 844.0, root(390.0, 844.0))).is_empty());
    }
    #[test]
    fn phone_tap_targets_chrome_and_overflow() {
        let mut v = root(390.0, 844.0);
        let mut top = n(2, 1, "header", [0.0, 0.0, 390.0, 120.0]);
        top.pos = Some("fixed".into());
        let mut bottom = n(3, 1, "nav", [0.0, 744.0, 390.0, 100.0]);
        bottom.pos = Some("fixed".into());
        bottom.role = Some("navigation".into());
        v.extend([top, bottom]);
        v.push(named(n(4, 1, "button", [10.0, 200.0, 30.0, 30.0]), "Tiny"));
        v.push(named(n(5, 1, "button", [10.0, 260.0, 200.0, 48.0]), "Fine"));
        v.push(n(6, 1, "div", [300.0, 300.0, 200.0, 40.0]));
        let s = snap(390.0, 844.0, v);
        let regions = derive_regions(&s);
        let c = phone_checks(&s, &regions);
        let get = |id: &str| c.iter().find(|x| x["id"] == id).unwrap_or_else(|| panic!("{id} in {c:?}"));
        assert_eq!(get("tapTargets")["value"], 1);
        assert_eq!(get("tapTargets")["pass"], false);
        assert_eq!(get("chromeShare")["pass"], false, "{:?}", get("chromeShare"));
        assert_eq!(get("horizontalOverflow")["value"], 110.0);
        assert_eq!(get("horizontalOverflow")["pass"], false);
    }
    #[test]
    fn a_horizontal_scroller_is_not_an_overflow_and_a_clean_phone_passes() {
        let mut v = root(390.0, 844.0);
        let mut rail = n(2, 1, "div", [0.0, 100.0, 390.0, 60.0]);
        rail.scroll_x = true;
        v.push(rail);
        v.push(n(3, 2, "div", [0.0, 100.0, 900.0, 60.0]));
        v.push(named(n(4, 1, "button", [10.0, 300.0, 200.0, 48.0]), "Go"));
        let s = snap(390.0, 844.0, v);
        let c = phone_checks(&s, &derive_regions(&s));
        assert!(c.iter().all(|x| x["pass"] == true), "{c:?}");
    }
    #[test]
    fn desktop_gets_no_phone_checks() {
        let s = snap(1440.0, 900.0, root(1440.0, 900.0));
        assert!(phone_checks(&s, &[]).is_empty());
    }
    fn market(w: f64, h: f64, full: bool) -> DesignSnapshot {
        let mut v = root(w, h);
        v.push(named(n(2, 1, "h1", [10.0, 10.0, 300.0, 30.0]), "Will it rain tomorrow?"));
        v.push(named(n(3, 1, "button", [10.0, 60.0, 150.0, 48.0]), "Yes 62c"));
        v.push(named(n(4, 1, "button", [170.0, 60.0, 150.0, 48.0]), "No 38c"));
        v.push(n(5, 1, "svg", [10.0, 120.0, w * 0.7, 260.0]));
        if full {
            let mut f = named(n(6, 1, "form", [w * 0.72, 120.0, w * 0.26, 300.0]), "Order ticket");
            f.id = Some("order".into());
            v.push(f);
            v.push(n(7, 6, "input", [w * 0.73, 160.0, 100.0, 40.0]));
            v.push(named(n(8, 6, "button", [w * 0.73, 220.0, 100.0, 40.0]), "Buy"));
            v.push(named(n(9, 1, "section", [10.0, 400.0, 400.0, 100.0]), "Your positions"));
        }
        snap(w, h, v)
    }
    #[test]
    fn a_market_screen_has_buttons_chart_ticket_and_positions() {
        let s = market(1440.0, 900.0, true);
        let c = market_checks(&s, &derive_regions(&s));
        assert_eq!(c.len(), 4);
        assert!(c.iter().all(|x| x["pass"] == true), "{c:?}");
        assert_eq!(infer_archetype(&s, &derive_regions(&s)), Some("market-screen"));
    }
    #[test]
    fn a_market_screen_missing_its_ticket_and_positions_fails_those_two() {
        let s = market(1440.0, 900.0, false);
        let c = market_checks(&s, &derive_regions(&s));
        let failed: Vec<&str> = c.iter().filter(|x| x["pass"] == false).map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(failed, ["orderTicket", "positions"]);
    }
    #[test]
    fn a_page_without_price_buttons_is_not_a_market_screen() {
        let s = snap(1440.0, 900.0, root(1440.0, 900.0));
        assert_eq!(infer_archetype(&s, &[]), None);
    }
    #[test]
    fn builtin_limits_exist_for_the_market_archetype_only() {
        assert!(default_structure_limits("market-screen", "phone").is_some());
        assert!(default_structure_limits("market-screen", "desktop").is_some());
        assert!(default_structure_limits("settings", "desktop").is_none());
    }
    #[test]
    fn loading_screens_are_detected() {
        let mut v = root(390.0, 844.0);
        v.push(named(n(2, 1, "div", [100.0, 300.0, 190.0, 40.0]), "Loading..."));
        let s = snap(390.0, 844.0, v);
        assert!(loading_signals(&s)[0].contains("Loading"));
        let mut v = root(390.0, 844.0);
        for k in 0..5 {
            v.push(named(n(2 + k, 1, "p", [10.0, 50.0 * k as f64, 300.0, 20.0]), &format!("Row {k}")));
        }
        assert!(loading_signals(&snap(390.0, 844.0, v)).is_empty());
    }
    #[test]
    fn a_nearly_empty_page_is_flagged_too() {
        let mut v = root(390.0, 844.0);
        v.push(n(2, 1, "div", [0.0, 0.0, 390.0, 100.0]));
        v.push(n(3, 1, "div", [0.0, 100.0, 390.0, 100.0]));
        assert!(loading_signals(&snap(390.0, 844.0, v))[0].contains("only 0"));
    }
    #[test]
    fn truncation_says_how_much() {
        let mut s = snap(390.0, 844.0, root(390.0, 844.0));
        assert!(truncation_warning(&s).is_none());
        s.completeness.truncated = true;
        s.completeness.nodes_total = 31000;
        s.completeness.nodes_kept = 20000;
        let w = truncation_warning(&s).unwrap();
        assert!(w.contains("20000 of 31000") && w.contains("11000 dropped"), "{w}");
    }
}
