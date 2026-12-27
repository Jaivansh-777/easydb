//! B+ trees over pages. A tree is named by its root page id, which never changes.
//!
//! Page layout after the 16-byte header: `n` two-byte cell offsets, then the cells in key order.
//! Leaf cell: key length u16, value length u32, overflow flag u8, key, value or first overflow page.
//! Internal cell: key length u16, child u32, key. The header link holds the leftmost child.

use crate::error::{Error, ErrorCode, Result};
use crate::pager::*;
use std::collections::HashSet;
use std::ops::{Bound, ControlFlow};

pub const MAX_KEY: usize = 1024;
const MAX_INLINE: usize = 1800;
const CAPACITY: usize = PAGE_SIZE - PAGE_HEADER;
const OVERFLOW_DATA: usize = PAGE_SIZE - PAGE_HEADER;
const MAX_HEIGHT: usize = 32;

#[derive(Clone, Debug)]
enum Payload {
    Inline(Vec<u8>),
    Overflow { len: u32, first: PageId },
}

/// A value found by a scan. Large values are only read when asked for.
pub enum ValueRef<'a> {
    Inline(&'a [u8]),
    Overflow { len: u32, first: PageId },
}

impl ValueRef<'_> {
    pub fn load(&self, p: &impl Pages) -> Result<Vec<u8>> {
        match *self {
            ValueRef::Inline(b) => Ok(b.to_vec()),
            ValueRef::Overflow { len, first } => {
                if u64::from(len) > u64::from(p.header().page_count) * OVERFLOW_DATA as u64 {
                    return Err(Error::corrupt("A large value has the wrong length"));
                }
                let mut out = Vec::with_capacity(len as usize);
                let mut next = first;
                while next != 0 && out.len() < len as usize {
                    let page = typed(p, next, T_OVERFLOW)?;
                    let n = get_u32(&page[..], 12) as usize;
                    if n == 0 || n > OVERFLOW_DATA {
                        return Err(Error::corrupt("A large value has a damaged page"));
                    }
                    out.extend_from_slice(&page[PAGE_HEADER..PAGE_HEADER + n]);
                    next = get_u32(&page[..], 8);
                }
                if out.len() != len as usize || next != 0 {
                    return Err(Error::corrupt("A large value has the wrong length"));
                }
                Ok(out)
            }
        }
    }
}

enum Node {
    Leaf(Vec<(Vec<u8>, Payload)>),
    Internal {
        first: PageId,
        cells: Vec<(Vec<u8>, PageId)>,
    },
}

fn typed(p: &impl Pages, id: PageId, kind: u8) -> Result<Page> {
    let page = p.page(id)?;
    if page[4] != kind {
        return Err(Error::corrupt(format!(
            "Page {id} has type {} but {kind} was expected",
            page[4]
        )));
    }
    Ok(page)
}

fn tree_page(p: &impl Pages, id: PageId) -> Result<Page> {
    let page = p.page(id)?;
    if page[4] != T_LEAF && page[4] != T_INTERNAL {
        return Err(Error::corrupt(format!("Page {id} is not part of a tree")));
    }
    Ok(page)
}

/// Checks that everything on a page stays inside it. A checksum only proves that a page did not
/// change since it was written, not that EasyDB wrote it, so every page is checked when it is
/// read from a file. The code below relies on this and does not check again.
pub fn validate(b: &PageBuf, id: PageId) -> Result<()> {
    let ok = match b[4] {
        T_FREE => true,
        T_OVERFLOW => (1..=OVERFLOW_DATA).contains(&(get_u32(b, 12) as usize)),
        kind @ (T_LEAF | T_INTERNAL) => {
            let head = if kind == T_LEAF { 7 } else { 6 };
            let cells = PAGE_HEADER + count(b) * 2;
            let size = |i: usize| -> Option<usize> {
                let at = cell_at(b, i);
                if at < cells || at + head > PAGE_SIZE {
                    return None;
                }
                let key = get_u16(b, at) as usize;
                let value = match (kind, b[at + head - 1]) {
                    (T_INTERNAL, _) => 0,
                    (_, 0) => get_u32(b, at + 2) as usize,
                    (_, 1) => 4,
                    _ => return None,
                };
                let len = head + key + value;
                (key <= MAX_KEY && value <= PAGE_SIZE && at + len <= PAGE_SIZE).then_some(len + 2)
            };
            // Cells that overlap could not be written back to one page.
            cells <= PAGE_SIZE
                && (0..count(b))
                    .try_fold(0, |sum, i| Some(sum + size(i)?))
                    .is_some_and(|sum| sum <= CAPACITY)
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(Error::corrupt(format!("Page {id} is damaged")).hint("Restore from your latest backup"))
    }
}

fn count(page: &PageBuf) -> usize {
    get_u16(page, 6) as usize
}
fn cell_at(page: &PageBuf, i: usize) -> usize {
    get_u16(page, PAGE_HEADER + i * 2) as usize
}
fn key_at(page: &PageBuf, i: usize) -> &[u8] {
    let at = cell_at(page, i);
    let klen = get_u16(page, at) as usize;
    let start = at + if page[4] == T_LEAF { 7 } else { 6 };
    &page[start..start + klen]
}
fn value_at(page: &PageBuf, i: usize) -> ValueRef<'_> {
    let at = cell_at(page, i);
    let len = get_u32(page, at + 2);
    let start = at + 7 + get_u16(page, at) as usize;
    if page[at + 6] == 0 {
        ValueRef::Inline(&page[start..start + len as usize])
    } else {
        ValueRef::Overflow {
            len,
            first: get_u32(page, start),
        }
    }
}
fn child_at(page: &PageBuf, i: usize) -> PageId {
    if i == 0 {
        get_u32(page, 8)
    } else {
        get_u32(page, cell_at(page, i - 1) + 2)
    }
}
/// Number of cells whose key is `< key`, or `<= key` when `inclusive`.
fn rank(page: &PageBuf, key: &[u8], inclusive: bool) -> usize {
    let (mut lo, mut hi) = (0, count(page));
    while lo < hi {
        let mid = (lo + hi) / 2;
        let k = key_at(page, mid);
        if k < key || (inclusive && k == key) {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    lo
}

fn leaf_cell_size(k: &[u8], v: &Payload) -> usize {
    9 + k.len()
        + match v {
            Payload::Inline(b) => b.len(),
            Payload::Overflow { .. } => 4,
        }
}

impl Node {
    fn read(p: &impl Pages, id: PageId) -> Result<Node> {
        let page = tree_page(p, id)?;
        let n = count(&page);
        Ok(if page[4] == T_LEAF {
            Node::Leaf(
                (0..n)
                    .map(|i| {
                        let v = match value_at(&page, i) {
                            ValueRef::Inline(b) => Payload::Inline(b.to_vec()),
                            ValueRef::Overflow { len, first } => Payload::Overflow { len, first },
                        };
                        (key_at(&page, i).to_vec(), v)
                    })
                    .collect(),
            )
        } else {
            Node::Internal {
                first: child_at(&page, 0),
                cells: (0..n)
                    .map(|i| (key_at(&page, i).to_vec(), child_at(&page, i + 1)))
                    .collect(),
            }
        })
    }

    fn size(&self) -> usize {
        match self {
            Node::Leaf(items) => items.iter().map(|(k, v)| leaf_cell_size(k, v)).sum(),
            Node::Internal { cells, .. } => cells.iter().map(|(k, _)| 8 + k.len()).sum(),
        }
    }

    fn write(&self, p: &mut impl PagesMut, id: PageId) {
        let mut b = [0; PAGE_SIZE];
        let n = match self {
            Node::Leaf(items) => items.len(),
            Node::Internal { cells, .. } => cells.len(),
        };
        put_u16(&mut b, 6, n as u16);
        let mut at = PAGE_HEADER + n * 2;
        let mut push = |b: &mut PageBuf, bytes: &[u8]| {
            b[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
            at
        };
        let mut start = PAGE_HEADER + n * 2;
        match self {
            Node::Leaf(items) => {
                b[4] = T_LEAF;
                for (i, (k, v)) in items.iter().enumerate() {
                    put_u16(&mut b, PAGE_HEADER + i * 2, start as u16);
                    push(&mut b, &(k.len() as u16).to_le_bytes());
                    let (len, flag, body) = match v {
                        Payload::Inline(v) => (v.len() as u32, 0, v.clone()),
                        Payload::Overflow { len, first } => (*len, 1, first.to_le_bytes().to_vec()),
                    };
                    push(&mut b, &len.to_le_bytes());
                    push(&mut b, &[flag]);
                    push(&mut b, k);
                    start = push(&mut b, &body);
                }
            }
            Node::Internal { first, cells } => {
                b[4] = T_INTERNAL;
                put_u32(&mut b, 8, *first);
                for (i, (k, child)) in cells.iter().enumerate() {
                    put_u16(&mut b, PAGE_HEADER + i * 2, start as u16);
                    push(&mut b, &(k.len() as u16).to_le_bytes());
                    push(&mut b, &child.to_le_bytes());
                    start = push(&mut b, k);
                }
            }
        }
        p.put(id, b);
    }
}

pub fn create(p: &mut impl PagesMut) -> Result<PageId> {
    let id = p.alloc()?;
    Node::Leaf(vec![]).write(p, id);
    Ok(id)
}

pub fn get(p: &impl Pages, root: PageId, key: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut id = root;
    for _ in 0..MAX_HEIGHT {
        let page = tree_page(p, id)?;
        if page[4] == T_INTERNAL {
            id = child_at(&page, rank(&page, key, true));
            continue;
        }
        let i = rank(&page, key, false);
        return if i < count(&page) && key_at(&page, i) == key {
            value_at(&page, i).load(p).map(Some)
        } else {
            Ok(None)
        };
    }
    Err(Error::corrupt("A tree is too deep"))
}

fn store_value(p: &mut impl PagesMut, value: &[u8]) -> Result<Payload> {
    if value.len() <= MAX_INLINE {
        return Ok(Payload::Inline(value.to_vec()));
    }
    let mut next = 0;
    for chunk in value.chunks(OVERFLOW_DATA).rev() {
        let id = p.alloc()?;
        let mut b = [0; PAGE_SIZE];
        b[4] = T_OVERFLOW;
        put_u32(&mut b, 8, next);
        put_u32(&mut b, 12, chunk.len() as u32);
        b[PAGE_HEADER..PAGE_HEADER + chunk.len()].copy_from_slice(chunk);
        p.put(id, b);
        next = id;
    }
    Ok(Payload::Overflow {
        len: value.len() as u32,
        first: next,
    })
}

fn free_value(p: &mut impl PagesMut, v: &Payload) -> Result<()> {
    if let Payload::Overflow { first, .. } = v {
        let mut id = *first;
        while id != 0 {
            let next = get_u32(&typed(p, id, T_OVERFLOW)?[..], 8);
            p.free(id)?;
            id = next;
        }
    }
    Ok(())
}

/// Index that best balances the two halves by size.
fn split_point(sizes: &[usize]) -> usize {
    let total: usize = sizes.iter().sum();
    let mut left = 0;
    let mut best = (usize::MAX, 1);
    for (i, s) in sizes.iter().enumerate().take(sizes.len() - 1) {
        left += s;
        best = best.min((left.abs_diff(total - left), i + 1));
    }
    best.1
}

/// Inserts or replaces.
pub fn put(p: &mut impl PagesMut, root: PageId, key: &[u8], value: &[u8]) -> Result<()> {
    if key.len() > MAX_KEY {
        return Err(Error::new(
            ErrorCode::TooLarge,
            format!("A key is {} bytes; the limit is {MAX_KEY}", key.len()),
        ));
    }
    let payload = store_value(p, value)?;
    if let Some((sep, right)) = put_rec(p, root, key, payload, 0)? {
        let left = p.alloc()?;
        let copy = *p.page(root)?;
        p.put(left, copy);
        Node::Internal {
            first: left,
            cells: vec![(sep, right)],
        }
        .write(p, root);
    }
    Ok(())
}

type Split = Option<(Vec<u8>, PageId)>;

fn put_rec(
    p: &mut impl PagesMut,
    id: PageId,
    key: &[u8],
    value: Payload,
    depth: usize,
) -> Result<Split> {
    if depth > MAX_HEIGHT {
        return Err(Error::corrupt("A tree is too deep"));
    }
    let page = tree_page(p, id)?;
    if page[4] == T_INTERNAL {
        let i = rank(&page, key, true);
        let Some((sep, right)) = put_rec(p, child_at(&page, i), key, value, depth + 1)? else {
            return Ok(None);
        };
        let mut node = Node::read(p, id)?;
        let Node::Internal { cells, .. } = &mut node else {
            unreachable!()
        };
        cells.insert(i, (sep, right));
        if node.size() <= CAPACITY {
            node.write(p, id);
            return Ok(None);
        }
        let Node::Internal { first, mut cells } = node else {
            unreachable!()
        };
        let mid = split_point(&cells.iter().map(|(k, _)| 8 + k.len()).collect::<Vec<_>>())
            .min(cells.len() - 2);
        let right_cells = cells.split_off(mid + 1);
        let (up, right_first) = cells.pop().unwrap();
        let right = p.alloc()?;
        Node::Internal { first, cells }.write(p, id);
        Node::Internal {
            first: right_first,
            cells: right_cells,
        }
        .write(p, right);
        return Ok(Some((up, right)));
    }

    let Node::Leaf(mut items) = Node::read(p, id)? else {
        unreachable!()
    };
    let i = rank(&page, key, false);
    if items.get(i).is_some_and(|(k, _)| k == key) {
        let old = std::mem::replace(&mut items[i].1, value);
        free_value(p, &old)?;
    } else {
        items.insert(i, (key.to_vec(), value));
    }
    let sizes: Vec<_> = items.iter().map(|(k, v)| leaf_cell_size(k, v)).collect();
    if sizes.iter().sum::<usize>() <= CAPACITY {
        Node::Leaf(items).write(p, id);
        return Ok(None);
    }
    // Growing at the right edge is the normal case for new ids, so keep the left page full.
    let at = if i == items.len() - 1 {
        i
    } else {
        split_point(&sizes)
    };
    let right_items = items.split_off(at);
    let sep = right_items[0].0.clone();
    let right = p.alloc()?;
    Node::Leaf(items).write(p, id);
    Node::Leaf(right_items).write(p, right);
    Ok(Some((sep, right)))
}

/// Returns whether the key existed.
pub fn remove(p: &mut impl PagesMut, root: PageId, key: &[u8]) -> Result<bool> {
    let found = remove_rec(p, root, key, 0)?;
    // An internal root with a single child is replaced by that child.
    while let Node::Internal { first, cells } = Node::read(p, root)? {
        if !cells.is_empty() {
            break;
        }
        let copy = *p.page(first)?;
        p.put(root, copy);
        p.free(first)?;
    }
    Ok(found)
}

fn remove_rec(p: &mut impl PagesMut, id: PageId, key: &[u8], depth: usize) -> Result<bool> {
    if depth > MAX_HEIGHT {
        return Err(Error::corrupt("A tree is too deep"));
    }
    let page = tree_page(p, id)?;
    if page[4] == T_LEAF {
        let i = rank(&page, key, false);
        if i >= count(&page) || key_at(&page, i) != key {
            return Ok(false);
        }
        let Node::Leaf(mut items) = Node::read(p, id)? else {
            unreachable!()
        };
        let (_, old) = items.remove(i);
        free_value(p, &old)?;
        Node::Leaf(items).write(p, id);
        return Ok(true);
    }
    let i = rank(&page, key, true);
    if !remove_rec(p, child_at(&page, i), key, depth + 1)? {
        return Ok(false);
    }
    if Node::read(p, child_at(&page, i))?.size() >= CAPACITY / 4 || count(&page) == 0 {
        return Ok(true);
    }
    // Merge a small child into a neighbour when both fit on one page.
    let l = if i == 0 { 0 } else { i - 1 };
    let (left_id, right_id) = (child_at(&page, l), child_at(&page, l + 1));
    let (left, right) = (Node::read(p, left_id)?, Node::read(p, right_id)?);
    let sep = key_at(&page, l).to_vec();
    let merged = match (left, right) {
        (Node::Leaf(mut a), Node::Leaf(b)) => {
            a.extend(b);
            Node::Leaf(a)
        }
        (
            Node::Internal {
                first,
                cells: mut a,
            },
            Node::Internal { first: f, cells: b },
        ) => {
            a.push((sep, f));
            a.extend(b);
            Node::Internal { first, cells: a }
        }
        _ => return Err(Error::corrupt("A tree has leaves at different depths")),
    };
    if merged.size() <= CAPACITY {
        merged.write(p, left_id);
        p.free(right_id)?;
        let Node::Internal { first, mut cells } = Node::read(p, id)? else {
            unreachable!()
        };
        cells.remove(l);
        Node::Internal { first, cells }.write(p, id);
    }
    Ok(true)
}

/// Called with each key and value. Breaking stops the scan.
pub type Visit<'a> = &'a mut dyn FnMut(&[u8], ValueRef<'_>) -> Result<ControlFlow<()>>;

/// Visits keys in order until `f` breaks. Returns true if it was stopped early.
pub fn scan<P: Pages>(
    p: &P,
    root: PageId,
    lo: Bound<&[u8]>,
    hi: Bound<&[u8]>,
    reverse: bool,
    f: Visit<'_>,
) -> Result<bool> {
    scan_rec(p, root, lo, hi, reverse, f, 0).map(|c| c.is_break())
}

fn scan_rec<P: Pages>(
    p: &P,
    id: PageId,
    lo: Bound<&[u8]>,
    hi: Bound<&[u8]>,
    reverse: bool,
    f: Visit<'_>,
    depth: usize,
) -> Result<ControlFlow<()>> {
    if depth > MAX_HEIGHT {
        return Err(Error::corrupt("A tree is too deep"));
    }
    let page = tree_page(p, id)?;
    let leaf = page[4] == T_LEAF;
    let (from, to) = if leaf {
        let from = match lo {
            Bound::Included(k) => rank(&page, k, false),
            Bound::Excluded(k) => rank(&page, k, true),
            Bound::Unbounded => 0,
        };
        let to = match hi {
            Bound::Included(k) => rank(&page, k, true),
            Bound::Excluded(k) => rank(&page, k, false),
            Bound::Unbounded => count(&page),
        };
        (from, to)
    } else {
        let from = match lo {
            Bound::Included(k) | Bound::Excluded(k) => rank(&page, k, true),
            Bound::Unbounded => 0,
        };
        let to = match hi {
            Bound::Included(k) | Bound::Excluded(k) => rank(&page, k, true) + 1,
            Bound::Unbounded => count(&page) + 1,
        };
        (from, to)
    };
    for step in from..to.max(from) {
        let i = if reverse {
            to - 1 - (step - from)
        } else {
            step
        };
        let flow = if leaf {
            f(key_at(&page, i), value_at(&page, i))?
        } else {
            scan_rec(p, child_at(&page, i), lo, hi, reverse, f, depth + 1)?
        };
        if flow.is_break() {
            return Ok(flow);
        }
    }
    Ok(ControlFlow::Continue(()))
}

/// Frees every page of the tree, including the root.
pub fn destroy(p: &mut impl PagesMut, root: PageId) -> Result<()> {
    match Node::read(p, root)? {
        Node::Leaf(items) => {
            for (_, v) in &items {
                free_value(p, v)?;
            }
        }
        Node::Internal { first, cells } => {
            destroy(p, first)?;
            for (_, c) in cells {
                destroy(p, c)?;
            }
        }
    }
    p.free(root)
}

/// Verifies structure and key order, and records every page used by the tree.
pub fn check(p: &impl Pages, root: PageId, seen: &mut HashSet<PageId>) -> Result<u64> {
    let mut leaf_depth = None;
    check_rec(p, root, None, None, 0, &mut leaf_depth, seen)
}

fn check_rec(
    p: &impl Pages,
    id: PageId,
    lo: Option<&[u8]>,
    hi: Option<&[u8]>,
    depth: usize,
    leaf_depth: &mut Option<usize>,
    seen: &mut HashSet<PageId>,
) -> Result<u64> {
    let claim = |seen: &mut HashSet<PageId>, id| {
        if seen.insert(id) {
            Ok(())
        } else {
            Err(Error::corrupt(format!("Page {id} is used twice")))
        }
    };
    claim(seen, id)?;
    if depth > MAX_HEIGHT {
        return Err(Error::corrupt("A tree is too deep"));
    }
    let in_order = |keys: &[&[u8]]| {
        keys.windows(2).all(|w| w[0] < w[1])
            && lo.is_none_or(|l| keys.first().is_none_or(|k| *k >= l))
            && hi.is_none_or(|h| keys.last().is_none_or(|k| *k < h))
    };
    let bad = || Error::corrupt(format!("Keys on page {id} are out of order"));
    match Node::read(p, id)? {
        Node::Leaf(items) => {
            if *leaf_depth.get_or_insert(depth) != depth {
                return Err(Error::corrupt("A tree has leaves at different depths"));
            }
            if !in_order(&items.iter().map(|(k, _)| &k[..]).collect::<Vec<_>>()) {
                return Err(bad());
            }
            for (_, v) in &items {
                if let Payload::Overflow { first, .. } = v {
                    let mut next = *first;
                    while next != 0 {
                        claim(seen, next)?;
                        next = get_u32(&typed(p, next, T_OVERFLOW)?[..], 8);
                    }
                }
            }
            Ok(items.len() as u64)
        }
        Node::Internal { first, cells } => {
            if !in_order(&cells.iter().map(|(k, _)| &k[..]).collect::<Vec<_>>()) {
                return Err(bad());
            }
            let mut total = 0;
            let children = std::iter::once(first).chain(cells.iter().map(|c| c.1));
            for (i, child) in children.enumerate() {
                let l = if i == 0 {
                    lo
                } else {
                    Some(&cells[i - 1].0[..])
                };
                let h = cells.get(i).map(|c| &c.0[..]).or(hi);
                total += check_rec(p, child, l, h, depth + 1, leaf_depth, seen)?;
            }
            Ok(total)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(40))]
        /// The tree must behave exactly like the standard library's BTreeMap and leak no page.
        #[test]
        fn matches_btreemap(
            ops in prop::collection::vec((0u8..10, 0u32..400, 0usize..3000, any::<bool>()), 1..500),
            pad in 0usize..700,
        ) {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(dir.path(), StoreOptions { cache_pages: 64, checkpoint_pages: 50, sync: false, hook: None }).unwrap();
            let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
            let mut tx = store.write().unwrap();
            let root = create(&mut tx).unwrap();
            for (op, k, len, commit) in ops {
                let mut key = k.to_be_bytes().to_vec();
                key.resize(4 + pad, b'x');
                if op < 6 {
                    let val = vec![op; if op == 0 { len * 10 } else { len }];
                    put(&mut tx, root, &key, &val).unwrap();
                    model.insert(key, val);
                } else {
                    prop_assert_eq!(remove(&mut tx, root, &key).unwrap(), model.remove(&key).is_some());
                }
                if commit {
                    tx.commit().unwrap();
                    tx = store.write().unwrap();
                }
            }
            for (k, v) in &model {
                let got = get(&tx, root, k).unwrap();
                prop_assert_eq!(got.as_ref(), Some(v));
            }
            let collect = |lo: Bound<&[u8]>, hi: Bound<&[u8]>, rev| {
                let mut out = vec![];
                scan(&tx, root, lo, hi, rev, &mut |k, _| { out.push(k.to_vec()); Ok(ControlFlow::Continue(())) }).unwrap();
                out
            };
            let mut keys: Vec<_> = model.keys().cloned().collect();
            prop_assert_eq!(&collect(Bound::Unbounded, Bound::Unbounded, false), &keys);
            let (a, b) = (100u32.to_be_bytes(), 300u32.to_be_bytes());
            let range: Vec<_> = keys.iter().filter(|k| k[..] > a[..] && k[..] < b[..]).cloned().collect();
            prop_assert_eq!(collect(Bound::Excluded(&a), Bound::Excluded(&b), false), range);
            keys.reverse();
            prop_assert_eq!(&collect(Bound::Unbounded, Bound::Unbounded, true), &keys);

            let mut seen = HashSet::from([0, CATALOG_ROOT]);
            prop_assert_eq!(check(&tx, root, &mut seen).unwrap(), model.len() as u64);
            let h = tx.header();
            prop_assert_eq!(seen.len() as u32 + h.free_count, h.page_count);
        }
    }
}
