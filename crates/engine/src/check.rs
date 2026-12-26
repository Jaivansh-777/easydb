//! Full integrity check: page checksums, tree order, page ownership, and index agreement.

use crate::btree;
use crate::catalog;
use crate::encode::{from_bytes, index_key};
use crate::error::{Error, Result};
use crate::pager::*;
use crate::value::Value;
use std::collections::HashSet;
use std::ops::{Bound, ControlFlow};

#[derive(Debug, Clone, PartialEq)]
pub struct CheckReport {
    pub collections: usize,
    pub records: u64,
    pub index_entries: u64,
    pub pages: u32,
    pub free_pages: u32,
}

pub fn run(p: &impl Pages) -> Result<CheckReport> {
    let h = p.header();
    let mut seen = HashSet::from([0]);
    btree::check(p, CATALOG_ROOT, &mut seen)?;
    let collections = catalog::list(p)?;
    let mut report = CheckReport {
        collections: collections.len(),
        records: 0,
        index_entries: 0,
        pages: h.page_count,
        free_pages: h.free_count,
    };
    for c in &collections {
        let name = &c.info.name;
        let n = btree::check(p, c.root, &mut seen)?;
        if n != c.info.records {
            return Err(Error::corrupt(format!(
                "'{name}' says it has {} records but holds {n}",
                c.info.records
            )));
        }
        report.records += n;
        for (field, root) in &c.indexes {
            // Same number of entries, and every record has its entry: so they agree exactly.
            let entries = btree::check(p, *root, &mut seen)?;
            if entries != n {
                return Err(Error::corrupt(format!(
                    "The index on {name}.{field} has {entries} entries for {n} records"
                )));
            }
            report.index_entries += entries;
        }
        btree::scan(
            p,
            c.root,
            Bound::Unbounded,
            Bound::Unbounded,
            false,
            &mut |key, v| {
                let r = from_bytes(&v.load(p)?)?;
                if r.get("id").and_then(Value::as_str).map(str::as_bytes) != Some(key) {
                    return Err(Error::corrupt(format!(
                        "A record in '{name}' is stored under the wrong id"
                    )));
                }
                for (field, root) in &c.indexes {
                    let entry = index_key(r.get(field).unwrap_or(&Value::Null)).map(|mut k| {
                        k.extend(key);
                        k
                    });
                    if entry.is_none_or(|k| !matches!(btree::get(p, *root, &k), Ok(Some(_)))) {
                        return Err(Error::corrupt(format!(
                            "The index on {name}.{field} is missing a record"
                        )));
                    }
                }
                Ok(ControlFlow::Continue(()))
            },
        )?;
    }
    let (mut free, mut id) = (0, h.free_head);
    while id != 0 {
        let page = p.page(id)?;
        if page[4] != T_FREE || !seen.insert(id) {
            return Err(Error::corrupt(format!(
                "Page {id} is on the free list but is in use"
            )));
        }
        free += 1;
        id = get_u32(&page[..], 8);
    }
    if free != h.free_count || seen.len() != h.page_count as usize {
        return Err(Error::corrupt(format!(
            "{} of {} pages are not used by anything",
            h.page_count as usize - seen.len(),
            h.page_count
        )));
    }
    Ok(report)
}
