use super::super::kernel::ContactBody;
use super::{Geometry, Result, Value, contact_error, json};

#[derive(Default)]
pub(super) struct Fits<'a> {
    pub threads: Vec<(&'a str, &'a str)>,
    pub presses: Vec<Press<'a>>,
}

pub(super) struct Press<'a> {
    pub name: &'a str,
    pub held: &'a str,
    pub holder: &'a str,
    pub by: f64,
}

fn owns(key: &str, name: &str) -> bool {
    key == name
        || name
            .strip_suffix(']')
            .and_then(|s| s.rsplit_once('['))
            .is_some_and(|(base, _)| base == key)
}

impl Press<'_> {
    fn bind<'a>(&'a self, a: &'a str, b: &'a str) -> Option<Press<'a>> {
        [(a, b), (b, a)].into_iter().find_map(|(held, holder)| {
            (owns(self.held, held) && owns(self.holder, holder)).then_some(Press {
                name: self.name,
                held,
                holder,
                by: self.by,
            })
        })
    }

    fn report(&self, status: &str, measured: Option<f64>, reason: &str) -> Value {
        json!({"name":self.name,"held":self.held,"holder":self.holder,"declared_mm":self.by,
               "measured_mm":measured,"status":status,"reason":reason})
    }

    fn assess(&self, pin: &ContactBody, socket: &ContactBody) -> Result<Option<Value>> {
        let Some(contact) = pin.press_contact(socket)? else {
            return Ok(None);
        };
        let (status, reason) = match contact.measured_mm {
            None if contact.regions > 1 => (
                "ambiguous",
                "multiple contact regions without a unique cylindrical seat",
            ),
            None => (
                "unsupported",
                "expected one coaxial cylindrical shaft and bore",
            ),
            Some(_) if !contact.confined => (
                "outside_seat",
                "overlap is not confined to the cylindrical seat",
            ),
            Some(mm) if mm > self.by + 1e-7 => (
                "excess",
                "diametral interference exceeds the declared value",
            ),
            Some(mm) if mm < self.by - 1e-7 => (
                "mismatch",
                "diametral interference is below the declared value",
            ),
            Some(_) => (
                "verified",
                "nominal diametral interference confined to the seat",
            ),
        };
        let mut report = self.report(status, contact.measured_mm, reason);
        report["regions"] = contact.regions.into();
        report["shared_mm3"] = contact.shared_mm3.into();
        Ok(Some(report))
    }
}

#[derive(Default)]
pub(super) struct Interferences {
    pub pairs: Vec<String>,
    pub engagements: Vec<Value>,
    pub presses: Vec<Value>,
}

impl Interferences {
    pub fn report(self, mut check: Value) -> Value {
        if !self.presses.is_empty() {
            check["press_fits"] = self.presses.into();
        }
        if self.pairs.is_empty() {
            check["thread_engagements"] = self.engagements.into();
        } else {
            check["pairs"] = self.pairs.into();
        }
        check
    }
}

impl Fits<'_> {
    fn expand(&self, name: &str) -> bool {
        self.presses.iter().any(|fit| {
            [fit.held, fit.holder].iter().any(|s| {
                s.strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('.'))
            })
        })
    }

    pub fn collisions<'a>(
        &self,
        placed: impl IntoIterator<Item = (&'a String, &'a Geometry)>,
    ) -> Result<Interferences> {
        let mut result = Interferences::default();
        let mut bodies = Vec::new();
        let mut pending = Vec::new();
        for (root, geometry) in placed {
            pending.push((root.clone(), geometry));
            while let Some((name, g)) = pending.pop() {
                if !g.groups().is_empty() && self.expand(&name) {
                    pending.extend(
                        g.groups()
                            .iter()
                            .rev()
                            .map(|(child, part)| (format!("{name}.{child}"), part)),
                    );
                } else {
                    bodies.push((root, name, g, g.contact_body()?));
                }
            }
        }
        for (i, (root, name, a, g)) in bodies.iter().enumerate() {
            'pair: for (other_root, other, b, h) in &bodies[i + 1..] {
                let mut fits = self.presses.iter().filter_map(|p| p.bind(name, other));
                let press = fits.next();
                if root == other_root && press.is_none() {
                    continue;
                }
                let pair = || format!("({name}, {other})");
                let (Some(g), Some(h)) = (g, h) else {
                    let report = press.map(|p| {
                        p.report(
                            "unsupported",
                            None,
                            "sampled surfaces cannot verify a press fit",
                        )
                    });
                    let overlap = a.sampled_overlap(b).map_err(|err| {
                        let mut err = contact_error(err, "no_collisions", name, other);
                        if let (Some(check), Some(fit)) = (err.check.as_deref_mut(), &report) {
                            check["press_fits"] = json!([fit]);
                        }
                        err
                    })?;
                    if overlap {
                        result.presses.extend(report);
                        result.pairs.push(pair());
                    }
                    continue;
                };
                if let Some(p) = press {
                    let ambiguous = fits.next().is_some()
                        || !a.groups().is_empty()
                        || !b.groups().is_empty()
                        || self.threads.iter().any(|&(x, y)| {
                            owns(x, name) && owns(y, other) || owns(y, name) && owns(x, other)
                        });
                    let report = if ambiguous {
                        if g.shared(h)? == 0. {
                            continue;
                        }
                        p.report(
                            "ambiguous",
                            None,
                            "name one fit between two individual parts",
                        )
                    } else {
                        let (pin, socket) = if p.held == name { (g, h) } else { (h, g) };
                        let assessment = p.assess(pin, socket).map_err(|err| {
                            let fit = p.report("unsupported", None, &err.message);
                            err.with_check(json!({
                                "kind":"no_collisions","status":"unsupported",
                                "pairs":[pair()],"press_fits":[fit]
                            }))
                        })?;
                        let Some(report) = assessment else {
                            continue;
                        };
                        report
                    };
                    if report["status"] != "verified" {
                        result.pairs.push(pair());
                    }
                    result.presses.push(report);
                    continue;
                }
                let shared = g.shared(h)?;
                if shared == 0. {
                    continue;
                }
                for (bolt, pilot, fastener, recipient) in [(name, other, g, h), (other, name, h, g)]
                {
                    if self
                        .threads
                        .iter()
                        .any(|&(a, b)| owns(a, bolt) && owns(b, pilot))
                        && fastener.thread_contact(recipient)?
                    {
                        result
                            .engagements
                            .push(json!({"fastener":bolt,"recipient":pilot,"shared_mm3":shared}));
                        continue 'pair;
                    }
                }
                result.pairs.push(pair());
            }
        }
        Ok(result)
    }
}
