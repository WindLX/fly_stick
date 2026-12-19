//! Translate HID capability records to a GameInput baseline. DataIndex is local
//! to a HID collection; only the TOML code identifies the runtime control.
use super::{controller::Frame, description::DeviceDescription};
use std::{collections::BTreeMap, io};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(super) use native::{initialize, product_name};

/// One descriptor entry may represent a contiguous range of buttons or values.
#[derive(Clone, Copy, Debug)]
struct Field {
    page: u16,
    first: u16,
    last: u16,
    index: u16,
    report: u8,
    collection: u16,
    value: Option<Value>,
}

#[derive(Clone, Copy, Debug)]
struct Value {
    min: i32,
    max: i32,
    bits: u16,
    has_null: bool,
}

impl Value {
    // HidP_GetData does not sign-extend: a 12-bit -1 arrives as 0xfff.
    fn decode(self, raw: u32) -> io::Result<i64> {
        if !(1..=32).contains(&self.bits) || self.min >= self.max {
            return Err(io::Error::other("invalid HID logical range or bit width"));
        }
        let shift = 32 - self.bits;
        Ok(if self.min < 0 {
            ((raw << shift) as i32 >> shift) as i64
        } else {
            raw as i64
        })
    }
}

/// A report lists every scalar value, but only buttons that are down. Request
/// each report once, even if both components of a hat or many axes refer to it.
fn populate(
    frame: &mut Frame,
    desc: &DeviceDescription,
    fields: &[Field],
    mut read: impl FnMut(u8) -> io::Result<BTreeMap<u16, u32>>,
) -> io::Result<()> {
    use std::collections::btree_map::Entry;
    let mut reports = BTreeMap::new();
    let mut switches = BTreeMap::new();
    for (kind, items) in [
        ("axis", &desc.axes),
        ("button", &desc.buttons),
        ("hat", &desc.hats),
    ] {
        for item in items {
            let Some((page, usage)) = item.hid_usage else {
                continue;
            };
            let err = |why: &str| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{kind} {} HID {page:#06x}:{usage:#06x}: {why}", item.code),
                )
            };
            let mut candidates = fields.iter().filter(|f| {
                f.page == page
                    && (f.first..=f.last).contains(&usage)
                    && f.value.is_some() == (kind != "button")
                    && item.hid_report_id.is_none_or(|id| id == f.report)
                    && item.hid_collection.is_none_or(|id| id == f.collection)
            });
            let f = candidates.next().ok_or_else(|| err("usage not found"))?;
            if candidates.next().is_some() {
                return Err(err(
                    "ambiguous usage; specify hid_report_id or hid_collection",
                ));
            }
            let key = f
                .index
                .checked_add(usage - f.first)
                .ok_or_else(|| err("invalid data index"))?;
            let report = match reports.entry(f.report) {
                Entry::Vacant(slot) => slot.insert(read(f.report)?),
                Entry::Occupied(slot) => slot.into_mut(),
            };
            let code = item.code as usize;
            let Some(v) = f.value else {
                frame.buttons[code] = u8::from(report.contains_key(&key));
                continue;
            };
            let raw = *report.get(&key).ok_or_else(|| {
                io::Error::other(format!("HID report {} missing data index {key}", f.report))
            })?;
            let n = v.decode(raw)? - i64::from(v.min);
            let span = i64::from(v.max) - i64::from(v.min);
            if kind == "axis" {
                if !(0..=span).contains(&n) {
                    return Err(err("axis outside logical range"));
                }
                frame.axes[code] = n as f32 / span as f32;
            } else {
                // Both components must describe the same physical POV. GameInput
                // encodes center as 0 and the eight clockwise positions as 1..8.
                let source = (f.report, key);
                if switches
                    .insert(code / 2, source)
                    .is_some_and(|prev| prev != source)
                {
                    return Err(err("hat components refer to different switches"));
                }
                let positions = span + 1;
                frame.hats[code / 2] = match positions {
                    4 | 8 if (0..positions).contains(&n) => (1 + n * (8 / positions)) as u32,
                    4 | 8 if v.has_null => 0,
                    _ => return Err(err("invalid hat position or range")),
                };
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
