//! Locates Discord's `is_trusted_domain` and `is_trusted_protocol` checks
//! called by the `masked-link-confirm` click handler.

use crate::{
   Found,
   index::Index,
};

/// The two `MaskedLinkStore` trust predicates:
/// `extern "C" fn(app: *const c_void, ptr: *const u8, len: usize) -> bool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AlwaysTrust {
   pub is_trusted_domain:   usize,
   pub is_trusted_protocol: usize,
}

fn callees(ix: &Index<'_>, func_addr: usize) -> Vec<usize> {
   ix.function(func_addr)
      .map(|f| f.calls())
      .unwrap_or_default()
}

pub fn always_trust(ix: &Index<'_>) -> Found<AlwaysTrust> {
   let mut candidates = Vec::new();
   for hit in ix.text(b"masked-link-back") {
      for (site, _) in ix.loads_of(hit..hit + 1) {
         let Some(func) = ix.function(site) else {
            continue;
         };
         // Skip the large dialog render function (`0x11f0cfb3`, ~5 KB); the
         // click handler (`0x11e9a941`) is compact (< 2 KB).
         if func.end.saturating_sub(func.start) >= 2000 {
            continue;
         }
         if !candidates.contains(&func.start) {
            candidates.push(func.start);
         }
      }
   }

   for handler in candidates {
      // Find the two ~98-byte trust_protocol / trust_domain helpers called by
      // `masked-link-confirm`. Each makes 3 calls:
      //   0: is_trusted_{protocol,domain}
      //   1: normalize_{protocol,domain}
      //   2: store_insert
      let mut trust_helpers: Vec<(usize, Vec<usize>)> = Vec::new();
      for callee in callees(ix, handler) {
         if trust_helpers.iter().any(|(c, _)| *c == callee) {
            continue;
         }
         let Some(cf) = ix.function(callee) else {
            continue;
         };
         let len = cf.end.saturating_sub(cf.start);
         if !(64..=160).contains(&len) {
            continue;
         }
         let inner = callees(ix, callee);
         if inner.len() == 3 {
            trust_helpers.push((callee, inner));
         }
      }

      if trust_helpers.len() >= 2 {
         // `is_trusted_protocol` also calls `normalize_protocol` (inner[1]),
         // distinguishing the protocol/domain pair cleanly from unrelated helpers.
         for (i, (_, proto_inner)) in trust_helpers.iter().enumerate() {
            let proto_pred = proto_inner[0];
            let proto_norm = proto_inner[1];
            if !callees(ix, proto_pred).contains(&proto_norm) {
               continue;
            }
            for (j, (_, dom_inner)) in trust_helpers.iter().enumerate() {
               if i == j {
                  continue;
               }
               return Ok(AlwaysTrust {
                  is_trusted_protocol: proto_pred,
                  is_trusted_domain:   dom_inner[0],
               });
            }
         }
      }
   }

   Err("masked-link trust predicates not found".into())
}
