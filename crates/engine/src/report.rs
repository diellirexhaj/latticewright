//! The proof as one page that opens in any browser and prints on paper. Nothing in it comes from
//! the internet, and it says what it does not know.

use crate::export::thousands;
use crate::lattice::Inside;
use crate::part::Part;
use crate::picture::{Shot, base64, draw, heat, png};
use crate::session::{change, digits, fine, map_text, short, walls_text};
use crate::study::Run;
use crate::vec3::*;
use crate::walls::Walls;

/// Today as year, month and day, counted from the clock of the computer in world time.
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    // Counts in periods of 400 years that begin on a 1st of March, so that leap days come last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day = z.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let m = (5 * rest + 2) / 153;
    let d = rest - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    format!("{:04}-{month:02}-{d:02}", year + era * 400 + i64::from(month <= 2))
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Round steps for an axis from 0 to `top`.
fn steps(top: f64, count: f64) -> Vec<f64> {
    let raw = (top / count).max(1e-12);
    let p = 10f64.powf(raw.log10().floor());
    let step = p * [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().find(|s| s * p >= raw * 0.999).unwrap_or(10.0);
    (0..=(top / step * 1.0001) as usize).map(|i| i as f64 * step).collect()
}

struct Chart {
    body: String,
    x: [f64; 2],
    y: [f64; 2],
}

const W: f64 = 460.0;
const H: f64 = 250.0;

impl Chart {
    fn new(x: [f64; 2], y: [f64; 2], names: [&str; 2]) -> Self {
        let mut c = Self { body: String::new(), x, y };
        for v in steps(y[1], 5.0) {
            let p = c.at(x[0], v)[1];
            c.body +=
                &format!(r##"<path d="M50 {p:.1}H{:.0}" stroke="#ddd6cb"/><text x="44" y="{:.1}" text-anchor="end">{}</text>"##, W - 12.0, p + 3.5, short(v));
        }
        for v in steps(x[1], 6.0) {
            let p = c.at(v, y[0])[0];
            c.body += &format!(r#"<text x="{p:.1}" y="{:.0}" text-anchor="middle">{}</text>"#, H - 24.0, short(v));
        }
        c.body +=
            &format!(r#"<text x="{:.0}" y="{:.0}" text-anchor="middle">{}</text><text x="6" y="12">{}</text>"#, (W + 38.0) / 2.0, H - 7.0, names[0], names[1]);
        c
    }

    fn at(&self, x: f64, y: f64) -> [f64; 2] {
        let t = [(x - self.x[0]) / (self.x[1] - self.x[0]), (y - self.y[0]) / (self.y[1] - self.y[0])];
        [50.0 + t[0] * (W - 62.0), H - 40.0 - t[1] * (H - 62.0)]
    }

    fn line(&mut self, points: &[(f64, f64)], look: &str) {
        let d: Vec<String> = points.iter().map(|p| self.at(p.0, p.1)).map(|p| format!("{:.1} {:.1}", p[0], p[1])).collect();
        self.body += &format!(r#"<path d="M{}" fill="none" {look}/>"#, d.join("L"));
    }

    fn dot(&mut self, x: f64, y: f64, colour: &str) {
        let p = self.at(x, y);
        self.body += &format!(r#"<circle cx="{:.1}" cy="{:.1}" r="4" fill="{colour}"/>"#, p[0], p[1]);
    }

    fn word(&mut self, x: f64, y: f64, dx: f64, dy: f64, text: &str) {
        let p = self.at(x, y);
        self.body += &format!(r##"<text x="{:.1}" y="{:.1}" fill="#3b352c">{}</text>"##, p[0] + dx, p[1] + dy, safe(text));
    }

    fn end(self) -> String {
        format!(r#"<svg viewBox="0 0 {W} {H}">{}</svg>"#, self.body)
    }
}

fn rows(list: &[(String, String)]) -> String {
    let r: String = list.iter().map(|(a, b)| format!("<tr><th>{}</th><td>{}</td></tr>", safe(a), safe(b))).collect();
    format!("<table>{r}</table>")
}

const STYLE: &str = "
*{box-sizing:border-box}
body{margin:0;background:#f4f1ec;color:#26221b;font:15px/1.5 'Segoe UI',Inter,system-ui,sans-serif}
main{max-width:1040px;margin:0 auto;padding:36px 28px 60px}
h1{font-size:30px;line-height:1.15;margin:0 0 4px;letter-spacing:-.01em}
h2{font-size:18px;margin:34px 0 10px}
p{margin:0 0 10px;max-width:74ch}
.top{color:#6d6455}
.say{font-size:20px;line-height:1.4;margin:22px 0;padding:14px 18px;border-left:5px solid #c4781f;background:#fbf9f5;max-width:none}
.bad{border-color:#b3261e}
.two{display:grid;grid-template-columns:1fr 1fr;gap:20px}
img,svg{width:100%;display:block;border-radius:6px}
svg{background:#fbf9f5}
svg text{font:11px 'Segoe UI',Inter,sans-serif;fill:#6d6455}
figure{margin:0}
figcaption{font-size:13px;color:#6d6455;margin-top:6px}
table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
th,td{text-align:left;vertical-align:top;padding:5px 10px 5px 0;border-bottom:1px solid #ddd6cb;font-weight:400}
th{color:#6d6455;width:46%}
.wide th{width:auto}
.wide td,.wide thead th{text-align:right}
.wide th:first-child{text-align:left}
.scale{height:10px;border-radius:5px;margin-top:8px}
.ends{display:flex;justify-content:space-between;font-size:12px;color:#6d6455}
@media(max-width:760px){.two{grid-template-columns:1fr}main{padding:22px 16px}}
@media print{body{background:#fff}main{padding:0;max-width:none}figure,table,.say{break-inside:avoid}}
";

/// The whole page. `even` is the same part with even walls of the same weight.
pub fn page(part: &Part, run: &Run, even: Option<&Run>, print: Option<&Walls>) -> String {
    let p = &run.plan;
    let m = &p.material;
    let worst = run.worst();
    let (movement, stress, pull) = (run.movement(), run.stress(), run.pull());
    let mut out = String::new();
    let force: f64 = p.cases.get(worst).map_or(0.0, |c| len(c.pushes.iter().fold([0.0; 3], |a, x| add(a, x.force))));

    // The answer first.
    let mut bad = false;
    let say = match (run.safety(), movement) {
        (Some(s), Some(g)) => {
            bad = s.least() < 1.0;
            format!(
                "The part weighs {:.1} g instead of {:.1} g. Pushed with {} N it moves {:.2} ± {:.2} mm. {}",
                run.grams,
                run.solid_grams,
                short(force),
                g.value,
                g.range,
                if bad {
                    format!("It is too weak: the calculated stress is higher than the material carries, safety {:.2}.", s.least())
                } else {
                    format!(
                        "By this calculation it carries {:.1} times this load before it stays bent, and {:.1} times before its layers tear apart.",
                        s.bending, s.layers
                    )
                }
            )
        }
        (Some(s), None) => format!(
            "The part weighs {:.1} g instead of {:.1} g. One calculation on the real walls gives a safety of {:.1}. Without a second size of cubes nobody knows how far off that is.",
            run.grams,
            run.solid_grams,
            s.least()
        ),
        _ => {
            bad = true;
            format!(
                "The part weighs {:.1} g instead of {:.1} g. There is no proof: only averaged material was calculated, and that cannot say whether the walls hold.",
                run.grams, run.solid_grams
            )
        }
    };
    out += &format!(
        "<h1>{}</h1><p class=top>{}, {} · run {} · {}</p><p class='say{}'>{}</p>",
        safe(&part.name),
        run.title(),
        safe(&walls_text(&p.walls)),
        run.number,
        today(),
        if bad { " bad" } else { "" },
        safe(&say)
    );

    if let Some(l) = &run.lattice {
        let (w, h) = (1000, 760);
        let plain = base64(&png(w, h, &draw(l, &Shot { width: w, height: h, cut: None, stress: None })));
        let fields = run.fields.as_ref();
        let top = run.finest().map(|r| r.stresses.nearly_all).or(run.rough.as_ref().map(|r| r.nearly_all)).unwrap_or(1.0).max(1e-9);
        let cut = base64(&png(w, h, &draw(l, &Shot { width: w, height: h, cut: Some(1), stress: fields.map(|f| (&**f, top)) })));
        let scale: Vec<String> = (0..=10)
            .map(|i| i as f64 / 10.0)
            .map(|t| (t, heat(t.sqrt())))
            .map(|(t, c)| {
                format!("rgb({:.0},{:.0},{:.0}) {:.0}%", c[0].powf(1.0 / 1.9) * 255.0, c[1].powf(1.0 / 1.9) * 255.0, c[2].powf(1.0 / 1.9) * 255.0, t * 100.0)
            })
            .collect();
        out += &format!(
            "<div class=two><figure><img alt='The part' src='data:image/png;base64,{plain}'><figcaption>The finished part.</figcaption></figure>\
             <figure><img alt='The part cut open' src='data:image/png;base64,{cut}'><figcaption>Cut through the middle, coloured by stress{}.</figcaption>\
             <div class=scale style='background:linear-gradient(90deg,{})'></div><div class=ends><span>0</span><span>{top:.1} MPa</span></div></figure></div>",
            if run.real.is_empty() { " in averaged material" } else { " in the real walls" },
            scale.join(",")
        );
    }

    if !run.real.is_empty() {
        out += "<h2>The proof</h2><p>The walls were cut into small cubes of solid material and pushed as a whole. Nothing is averaged in this. The same was done with larger cubes, and the difference shows how far off the result still is.</p>";
        let mut t = "<table class=wide><thead><tr><th>Cubes</th><th>Number</th><th>Movement</th><th>Stress</th><th>Pull between layers</th><th>Load left over</th></tr></thead>".to_string();
        for r in &run.real {
            t += &format!(
                "<tr><th>{} mm</th><td>{}</td><td>{} mm</td><td>{:.1} MPa</td><td>{:.1} MPa</td><td>{:.0e}</td></tr>",
                short(r.h),
                thousands(r.cubes),
                fine(r.movement[worst]),
                r.stresses.nearly_all,
                r.pulls.nearly_all,
                r.left
            );
        }
        if let (Some(a), Some(b), Some(c)) = (movement, stress, pull) {
            t += &format!(
                "<tr><th>endlessly small</th><td>estimate</td><td>{:.6$} ± {:.6$} mm</td><td>{:.1} ± {:.1} MPa</td><td>{:.1} ± {:.1} MPa</td><td></td></tr>",
                a.value,
                a.range,
                b.value,
                b.range,
                c.value,
                c.range,
                digits(a.value)
            );
        }
        out += &t;
        out += "</table><p style='margin-top:10px'>Stress and pull are the values that 99.9 % of the material stays below. Load left over is the part of the force that the solver had not placed yet when it stopped.</p>";

        out += "<div class=two>";
        if let Some(g) = movement {
            let rough = run.rough.as_ref().map(|r| r.movement[worst]);
            let twin = even.map(|e| (e, e.worst()));
            let hs = run.real.iter().map(|r| r.h).fold(0.0, f64::max) * 1.12;
            let top = [g.value + g.range, rough.unwrap_or(0.0)]
                .into_iter()
                .chain(twin.iter().flat_map(|(e, c)| e.real.iter().map(|r| r.movement[*c])))
                .fold(0.0, f64::max)
                * 1.12;
            let mut c = Chart::new([0.0, hs], [0.0, top], ["size of the cubes in mm", "movement in mm"]);
            if let Some(r) = rough {
                c.line(&[(0.0, r), (hs, r)], "stroke='#8a8171' stroke-dasharray='5 4'");
                c.word(hs, r, -112.0, -6.0, "averaged material");
            }
            if let Some((e, w)) = twin {
                c.line(&e.real.iter().map(|r| (r.h, r.movement[w])).collect::<Vec<_>>(), "stroke='#8a8171' stroke-width='1.5'");
                e.real.iter().for_each(|r| c.dot(r.h, r.movement[w], "#8a8171"));
                if let Some(r) = e.finest() {
                    c.word(r.h, r.movement[w], 8.0, -7.0, "even walls");
                }
            }
            c.line(&[(0.0, (g.value - g.range).max(0.0)), (0.0, g.value + g.range)], "stroke='#c4781f' stroke-width='7' opacity='.35'");
            let mut l: Vec<(f64, f64)> = run.real.iter().map(|r| (r.h, r.movement[worst])).collect();
            l.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.line(&[&[(0.0, g.value)], &l[..1]].concat(), "stroke='#c4781f' stroke-width='1.5' stroke-dasharray='3 3'");
            c.line(&l, "stroke='#c4781f' stroke-width='2'");
            l.iter().for_each(|p| c.dot(p.0, p.1, "#c4781f"));
            c.dot(0.0, g.value, "#c4781f");
            out += &format!(
                "<figure>{}<figcaption>The smaller the cubes, the closer to the truth. The bar on the left is where it should end.</figcaption></figure>",
                c.end()
            );
        }
        if let Some(r) = run.finest() {
            let n = r.above.len() as f64;
            let mut c = Chart::new([0.0, r.above_top], [0.0, 100.0], ["stress in MPa", "% of the material above it"]);
            c.line(&r.above.iter().enumerate().map(|(i, v)| (i as f64 / n * r.above_top, 100.0 * v)).collect::<Vec<_>>(), "stroke='#c4781f' stroke-width='2'");
            if let Some(e) = even.and_then(|e| e.finest()) {
                c.line(
                    &e.above.iter().enumerate().map(|(i, v)| (i as f64 / n * e.above_top, 100.0 * v)).filter(|p| p.0 <= r.above_top).collect::<Vec<_>>(),
                    "stroke='#8a8171' stroke-width='1.5'",
                );
            }
            let pk = &r.stresses;
            out += &format!(
                "<figure>{}<figcaption>How much of the material carries how much{}. Half of it stays under {:.1} MPa. The highest value of a single cube is {:.1} MPa at x {:.1}, y {:.1}, z {:.1}, and says little: at sharp corners it grows without end as the cubes shrink.</figcaption></figure>",
                c.end(),
                if even.is_some() { ", grey for even walls" } else { "" },
                pk.half,
                pk.peak,
                pk.peak_at[0],
                pk.peak_at[1],
                pk.peak_at[2]
            );
        }
        out += "</div>";
        if let (Some(e), Some(a)) = (even, run.finest())
            && let Some(b) = e.real.iter().find(|r| r.h == a.h)
        {
            let c = e.worst();
            out += &format!(
                "<h2>Was it worth it?</h2><p>Even walls with the same weight move {} mm on the same cubes, these walls {} mm. That is {}. The stress is {:.1} MPa against {:.1} MPa.</p>",
                fine(b.movement[c]),
                fine(a.movement[worst]),
                change(a.movement[worst] / b.movement[c]),
                a.stresses.nearly_all,
                b.stresses.nearly_all
            );
        }
    }

    let name = |f: u16| part.faces.get(f as usize - 1).map_or(String::new(), |x| x.name.clone());
    let mut held: Vec<(String, String)> = p
        .holds
        .iter()
        .map(|h| {
            (
                format!("Held: face {}, {}", h.face, name(h.face)),
                ["x", "y", "z"].iter().zip(h.axes).filter(|a| a.1).map(|a| *a.0).collect::<Vec<_>>().join(", "),
            )
        })
        .collect();
    for c in &p.cases {
        held.extend(c.pushes.iter().map(|x| {
            (
                format!("Pushed: face {}, {}{}", x.face, name(x.face), if p.cases.len() > 1 { format!(", case {}", c.name) } else { String::new() }),
                format!("{} / {} / {} N along x / y / z", short(x.force[0]), short(x.force[1]), short(x.force[2])),
            )
        }));
    }
    let mut set = vec![("Skin".to_string(), format!("{} mm", short(p.skin)))];
    set.extend(p.keeps.iter().map(|k| (format!("Solid behind face {}, {}", k.face, name(k.face)), format!("{} mm", short(k.thickness)))));
    set.extend(p.open.iter().map(|f| (format!("Face {f}, {}", name(*f)), "open, without a skin".to_string())));
    if p.inside == Inside::Lattice {
        set.push(("Cell".into(), format!("{}, {} mm, {}", p.cell().map_or("", |c| c.name), short(p.size), map_text(&p.map))));
        set.push(("Walls".into(), format!("{:.2} to {:.2} mm, {:.2} mm on average", run.walls[0], run.walls[2], run.walls[1])));
    } else {
        set.push(("Inside".into(), run.title()));
    }
    let mat = vec![
        ("Material".to_string(), p.material_name.clone()),
        ("Stiffness".into(), format!("{} MPa", short(m.e))),
        ("Strength, stays bent above".into(), format!("{} MPa", short(m.strength))),
        ("Strength between layers".into(), format!("{} MPa, layers along {}", short(m.layers), ["x", "y", "z"][p.layers])),
        ("Density".into(), format!("{} g/cm³", short(m.density))),
    ];
    out += &format!("<div class=two><div><h2>Held and pushed</h2>{}<h2>Material</h2>{}</div><div><h2>Shape</h2>{}", rows(&held), rows(&mat), rows(&set));
    if let Some(w) = print {
        out += "<h2>Before printing</h2><table>";
        for (care, t) in w.verdict() {
            out += &format!("<tr><th style='width:5em'>{}</th><td>{}</td></tr>", if care { "Look at" } else { "Fine" }, safe(&t));
        }
        out += "</table>";
    }
    out += "</div></div><h2>What this does not say</h2><p>The walls fit the loads named above. Another load, or the same load at another place, needs its own calculation. The calculation is linear: movements are small, and the material springs back. It says nothing about loads that come back a million times, about thin walls that buckle, about impact, heat, or slow creep under a load that stays. The material is taken as the same in all directions except for the strength between the layers. A printer can leave gaps and weak lines that no calculation knows about. Nobody has printed this part and broken it to check the numbers. Do not use it where a failure can hurt somebody.</p>";
    format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>{} · Latticewright</title><style>{STYLE}</style><main>{out}<p class=top style='margin-top:26px'>Made with Latticewright {}.</p></main></html>\n",
        safe(&part.name),
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_steps_are_round() {
        assert_eq!(steps(1.0, 5.0).iter().map(|v| short(*v)).collect::<Vec<_>>(), ["0", "0.2", "0.4", "0.6", "0.8", "1"]);
        assert_eq!(steps(23.0, 5.0).len(), 5);
        assert_eq!(today().len(), 10);
        assert!(today().as_str() > "2026");
    }
}
