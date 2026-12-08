use super::syntax::arm_layouts;
use crate::marks::{Link, Marks};
use crate::source::Source;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Keep the optional signs of the same arm together across widths. At the
/// matching width a brace can be absent, so there is no link to carry for it.
pub(super) fn settle(old: &Source, new: &Source, marks: &mut Marks) {
    if !old.text.contains("=>") || !new.text.contains("=>") {
        return;
    }
    let old_arms = arm_layouts(old);
    if old_arms.is_empty() {
        return;
    }
    let new_arms: HashMap<_, _> = arm_layouts(new)
        .into_iter()
        .map(|arm| (arm.arrow.start, arm))
        .collect();
    let links: HashMap<_, _> = marks
        .links
        .iter()
        .map(|link| (link.old.start, link))
        .collect();
    let mut old_signs = HashSet::new();
    let mut new_signs = HashSet::new();
    let mut paired = vec![];
    for a in old_arms {
        let Some(link) = links.get(&a.arrow.start).filter(|link| link.old == a.arrow) else {
            continue;
        };
        let Some(b) = new_arms
            .get(&link.new.start)
            .filter(|b| b.arrow == link.new)
        else {
            continue;
        };
        if (a.signs[0].is_none() && b.signs[0].is_none())
            || old.text[a.header] != new.text[b.header.clone()]
        {
            continue;
        }
        for (a, b) in a.signs.into_iter().zip(&b.signs) {
            old_signs.extend(a.iter().map(|range| range.start));
            new_signs.extend(b.iter().map(|range| range.start));
            if let (Some(old), Some(new)) = (a, b) {
                paired.push(Link {
                    old,
                    new: new.clone(),
                });
            }
        }
    }
    let kept = |signs: &HashSet<usize>, range: &Range<usize>| {
        range.len() != 1 || !signs.contains(&range.start)
    };
    if old_signs.is_empty() && new_signs.is_empty() {
        return;
    }
    marks.old.retain(|m| kept(&old_signs, &m.range));
    marks.new.retain(|m| kept(&new_signs, &m.range));
    marks
        .links
        .retain(|link| kept(&old_signs, &link.old) && kept(&new_signs, &link.new));
    marks.links.extend(paired);
    marks
        .links
        .sort_by_key(|link| (link.old.start, link.new.start));
}
