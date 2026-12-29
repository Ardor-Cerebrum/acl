//! Conservative construction for two forms without direct kernel support.
//! Only replace a fully matched invocation. Never discard unfamiliar options.
use super::{Edits, Result, args, span};
use std::{f64::consts::TAU, fmt::Write};

use super::{Tokens, field, number};
fn list(input: Tokens<'_>, length: bool) -> Option<Vec<f64>> {
    if input.first()?.text != "[" {
        return None;
    }
    let (entries, end) = args(input).ok()?;
    if end + 1 != input.len() || entries.is_empty() {
        return None;
    }
    entries.iter().map(|v| number(v, length)).collect()
}

// Integrate linearly interpolated pitch over each interval of turns. Sample
// at knots and at most 1/24 turn apart. The resulting spline is approximate.
fn variable_helix(a: &[Tokens<'_>]) -> Option<String> {
    let radius = number(field(a, "d")?, true)? / 2.;
    let turns = list(field(a, "turns")?, false)?;
    let pitch = list(field(a, "pitch")?, true)?;
    if pitch.len() != turns.len() + 1
        || pitch.iter().all(|&p| p == pitch[0])
        || turns.iter().sum::<f64>() > 100.
        || turns.len() > 256
    {
        return None;
    }
    let sign = match (a.len(), field(a, "hand")) {
        (3, None) => 1.,
        (4, Some([t])) if t.text == "left" => -1.,
        (4, Some([t])) if t.text == "right" => 1.,
        _ => return None,
    };
    let mut path = format!("spline([[{radius},0,0]");
    let (mut t, mut z) = (0., 0.);
    for (span, pair) in turns.iter().zip(pitch.windows(2)) {
        let count = (span * 24.).ceil() as usize;
        for j in 1..=count {
            let u = j as f64 / count as f64;
            let (sin, cos) = (TAU * sign * (t + u * span)).sin_cos();
            let h = z + span * u * (pair[0] + u * (pair[1] - pair[0]) / 2.);
            write!(
                &mut path,
                ",[{:.10},{:.10},{:.10}]",
                radius * cos,
                radius * sin,
                h
            )
            .unwrap();
        }
        t += span;
        z += span * (pair[0] + pair[1]) / 2.;
    }
    path.push_str("])");
    Some(path)
}

// Restrict the operation to a centred cylinder extruded from XY. Both the
// source extrusion and its sketch still pass through normal compilation.
fn stock(before: Tokens<'_>, id: &str) -> Option<(f64, f64)> {
    let idx = before.windows(4).rposition(|w| {
        w[0].text == id && w[1].text == "=" && w[2].text == "extrude" && w[3].text == "("
    })?;
    let (fields, end) = args(&before[idx + 3..]).ok()?;
    if fields.len() != 2 || fields[0].len() != 1 || idx + 4 + end != before.len() {
        return None;
    }
    let height = number(fields[1], true)?;
    let sketch = fields[0][0].text;
    let idx = before[..idx].windows(9).rposition(|w| {
        w[0].text == "sketch"
            && w[1].text == sketch
            && w[2].text == "on"
            && w[3].text == "xy"
            && w[4].text == "{"
            && w[6].text == "="
            && w[7].text == "circle"
            && w[8].text == "("
    })?;
    let (circle, end) = args(&before[idx + 8..]).ok()?;
    if circle.len() != 1 || before.get(idx + 9 + end)?.text != "}" {
        return None;
    }
    let radius = if let Some(d) = field(&circle, "d") {
        number(d, true)? / 2.
    } else {
        number(field(&circle, "r")?, true)?
    };
    Some((radius, height))
}

// Simplified 60-degree thread. Use a flat root and a 1/8 pitch crest.
// The outer edge of the cutter extends past the stock to avoid tangencies.
fn thread(before: Tokens<'_>, fields: &[Tokens<'_>]) -> Option<String> {
    let [body, dot, face] = *fields.first()? else {
        return None;
    };
    let [owner, sep, cap] = field(fields, "from")? else {
        return None;
    };
    if fields.len() != 4
        || dot.text != "."
        || face.text != "sides"
        || owner.text != body.text
        || sep.text != "."
        || cap.text != "top"
        || before.len() < 2
        || before.last()?.text != "="
    {
        return None;
    }
    let name = before[before.len() - 2].text;
    let (radius, height) = stock(&before[..before.len() - 2], body.text)?;
    let pitch = number(field(fields, "pitch")?, true)?;
    let length = number(field(fields, "length")?, true)?;
    let turns = length / pitch;
    let depth = 17. * 3_f64.sqrt() / 48. * pitch;
    if length > height || depth >= radius || !(0.5..=100.).contains(&turns) {
        return None;
    }
    let z = height - length + pitch * 7. / 16.;
    let outer = radius + 0.05 * pitch;
    let inner = radius - depth;
    let a = pitch * (7. / 16. + 0.05 / 3_f64.sqrt());
    let b = pitch / 12.;
    let cutter = format!("acl_profile_{name}");
    if before.iter().any(|t| t.text == cutter) {
        return None;
    }
    Some(format!(
        "sketch {cutter} on xz {{ flank = polygon([[{outer:.10},{:.10}],[{inner:.10},{:.10}],[{inner:.10},{:.10}],[{outer:.10},{:.10}]]) }} {name} = cut({cutter}, along: helix(pitch: {pitch:.10}, turns: {turns:.12}, about: z))",
        z - a,
        z - b,
        z + b,
        z + a
    ))
}

pub(super) fn expand(
    tokens: Tokens<'_>,
    edits: &mut Edits,
    warnings: &mut Vec<String>,
) -> Result<()> {
    for (idx, w) in tokens.windows(2).enumerate() {
        if w[1].text != "(" {
            continue;
        }
        if w[0].text == "helix" {
            let (fields, end) = args(&tokens[idx + 1..])?;
            if let Some(path) = variable_helix(&fields) {
                edits.push((span(&tokens[idx..=idx + 1 + end]), path));
                warnings.push("Variable pitch uses linear interpolation per turn interval and a sampled spline. Verify the coil before fabrication.".into());
            }
        } else if w[0].text == "thread" {
            let (fields, end) = args(&tokens[idx + 1..])?;
            if let Some(cut) = thread(&tokens[..idx], &fields) {
                edits.push((span(&tokens[idx - 2..=idx + 1 + end]), cut));
                warnings.push("External thread uses a helical cut with a simplified flat-root 60 degree profile. No tolerance class or runout.".into());
            }
        }
    }
    Ok(())
}
