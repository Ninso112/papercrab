//! Selecting several pages at once, the way file managers do: a click picks one page,
//! Ctrl+click adds or removes one, Shift+click takes everything up to the page clicked.

use std::collections::BTreeSet;

/// A click on the page at `index`. `ids` are the pages' ids in order, `anchor` is the page
/// the preview shows (and where a Shift+click starts), `marked` the pages picked together;
/// it is empty while only the anchor is selected.
pub fn click(
    marked: &mut BTreeSet<u64>,
    anchor: &mut Option<usize>,
    ids: &[u64],
    index: usize,
    ctrl: bool,
    shift: bool,
) {
    if index >= ids.len() {
        return;
    }
    if shift {
        let from = anchor.unwrap_or(index).min(ids.len() - 1);
        let (first, last) = (from.min(index), from.max(index));
        *marked = ids[first..=last].iter().copied().collect();
        anchor.get_or_insert(index);
    } else if ctrl {
        // The page selected so far joins the group with the first Ctrl+click.
        if marked.is_empty() {
            marked.extend(anchor.and_then(|a| ids.get(a)));
        }
        if !marked.remove(&ids[index]) {
            marked.insert(ids[index]);
        }
        *anchor = Some(index);
    } else {
        marked.clear();
        *anchor = Some(index);
    }
}

/// The pages an action applies to: the marked ones, or the anchor alone.
pub fn targets(marked: &BTreeSet<u64>, anchor: Option<usize>, ids: &[u64]) -> Vec<usize> {
    let picked: Vec<usize> = (0..ids.len())
        .filter(|&i| marked.contains(&ids[i]))
        .collect();
    if picked.is_empty() {
        anchor.filter(|&a| a < ids.len()).into_iter().collect()
    } else {
        picked
    }
}

/// Moves the items at `moving` (ascending indices) together to where the item at `to` is,
/// keeping their order: behind it when they come from before it, in front of it otherwise.
/// Returns the new order and where the first moved item landed. Dropping a group on one of
/// its own items changes nothing.
pub fn move_group<T>(items: Vec<T>, moving: &[usize], to: usize) -> (Vec<T>, usize) {
    if moving.is_empty() || moving.contains(&to) || to >= items.len() {
        return (items, moving.first().copied().unwrap_or(0));
    }
    let behind = moving[0] < to;
    let (mut group, mut rest) = (Vec::new(), Vec::new());
    let mut target = 0;
    for (index, item) in items.into_iter().enumerate() {
        if moving.contains(&index) {
            group.push(item);
        } else {
            if index == to {
                target = rest.len() + usize::from(behind);
            }
            rest.push(item);
        }
    }
    let tail = rest.split_off(target);
    rest.extend(group);
    rest.extend(tail);
    (rest, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: [u64; 5] = [10, 11, 12, 13, 14];

    fn marked_after(clicks: &[(usize, bool, bool)]) -> (Vec<u64>, Option<usize>) {
        let (mut marked, mut anchor) = (BTreeSet::new(), None);
        for &(index, ctrl, shift) in clicks {
            click(&mut marked, &mut anchor, &IDS, index, ctrl, shift);
        }
        (marked.into_iter().collect(), anchor)
    }

    #[test]
    fn clicks_select_like_a_file_manager() {
        // A plain click selects one page and drops the group.
        assert_eq!(marked_after(&[(2, false, false)]), (vec![], Some(2)));
        // Ctrl+click adds to the page selected before, and takes one out again.
        assert_eq!(
            marked_after(&[(1, false, false), (3, true, false)]),
            (vec![11, 13], Some(3))
        );
        assert_eq!(
            marked_after(&[(1, false, false), (3, true, false), (1, true, false)]),
            (vec![13], Some(1))
        );
        // Shift+click takes the range from the selected page, in either direction.
        assert_eq!(
            marked_after(&[(1, false, false), (3, false, true)]),
            (vec![11, 12, 13], Some(1))
        );
        assert_eq!(
            marked_after(&[(4, false, false), (2, false, true)]),
            (vec![12, 13, 14], Some(4))
        );
        // A plain click afterwards is a single page again.
        assert_eq!(
            marked_after(&[(1, false, false), (3, false, true), (0, false, false)]),
            (vec![], Some(0))
        );
    }

    #[test]
    fn actions_apply_to_the_group_or_the_one_page() {
        let group: BTreeSet<u64> = [13, 11].into_iter().collect();
        assert_eq!(targets(&group, Some(0), &IDS), vec![1, 3]);
        assert_eq!(targets(&BTreeSet::new(), Some(2), &IDS), vec![2]);
        assert!(targets(&BTreeSet::new(), None, &IDS).is_empty());
        assert!(targets(&BTreeSet::new(), Some(9), &IDS).is_empty());
    }

    #[test]
    fn a_group_moves_together_and_keeps_its_order() {
        let pages = || vec!['a', 'b', 'c', 'd', 'e'];
        // b and d onto e: behind it.
        assert_eq!(
            move_group(pages(), &[1, 3], 4),
            (vec!['a', 'c', 'e', 'b', 'd'], 3)
        );
        // c and e onto a: in front of it.
        assert_eq!(
            move_group(pages(), &[2, 4], 0),
            (vec!['c', 'e', 'a', 'b', 'd'], 0)
        );
        // One page moves like a group of one.
        assert_eq!(
            move_group(pages(), &[0], 2),
            (vec!['b', 'c', 'a', 'd', 'e'], 2)
        );
        assert_eq!(
            move_group(pages(), &[3], 1),
            (vec!['a', 'd', 'b', 'c', 'e'], 1)
        );
        // Onto one of its own, or nowhere: unchanged.
        assert_eq!(move_group(pages(), &[1, 3], 3).0, pages());
        assert_eq!(move_group(pages(), &[], 3).0, pages());
    }
}
