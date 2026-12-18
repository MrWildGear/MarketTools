//! Market order slots: how many orders a character may have open (from its
//! trade skills) and noticing when one frees up.

use serde::Serialize;
use std::collections::HashMap;

pub const TRADE: i64 = 3443;
pub const RETAIL: i64 = 3444;
pub const WHOLESALE: i64 = 16596;
pub const TYCOON: i64 = 18580;

/// Open orders allowed: 5, plus 4 per Trade, 8 per Retail, 16 per Wholesale
/// and 32 per Tycoon level.
pub fn max_orders(level: impl Fn(i64) -> u8) -> u32 {
    5 + 4 * level(TRADE) as u32
        + 8 * level(RETAIL) as u32
        + 16 * level(WHOLESALE) as u32
        + 32 * level(TYCOON) as u32
}

/// One character's slot use, for the My Orders tab.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderSlots {
    pub character_name: String,
    pub used: u32,
    pub max: u32,
}

/// Remembers each character's last order count to spot freed slots.
#[derive(Default)]
pub struct SlotTracker {
    last_used: HashMap<i64, u32>,
}

impl SlotTracker {
    /// Records `used` and returns how many slots opened since the last check.
    /// The first check of a character only records.
    pub fn update(&mut self, character_id: i64, used: u32) -> Option<u32> {
        let before = self.last_used.insert(character_id, used)?;
        (used < before).then(|| before - used)
    }
}

/// Alert title and body for freed slots.
pub fn slot_message(opened: u32, used: u32, max: u32) -> (String, String) {
    let title = if opened == 1 {
        "Order slot open".to_string()
    } else {
        format!("{opened} order slots open")
    };
    let free = max.saturating_sub(used);
    (
        title,
        format!("{free} of {max} slots free ({used} orders open)"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_from_skills() {
        assert_eq!(max_orders(|_| 0), 5);
        assert_eq!(max_orders(|_| 5), 5 + 20 + 40 + 80 + 160);
        assert_eq!(max_orders(|id| if id == TRADE { 4 } else { 0 }), 21);
    }

    #[test]
    fn alerts_only_when_the_count_drops() {
        let mut t = SlotTracker::default();
        assert_eq!(t.update(1, 10), None);
        assert_eq!(t.update(1, 12), None);
        assert_eq!(t.update(1, 9), Some(3));
        assert_eq!(t.update(1, 9), None);
        assert_eq!(t.update(2, 1), None);
    }

    #[test]
    fn message_counts_free_slots() {
        let (t, b) = slot_message(1, 76, 77);
        assert_eq!(t, "Order slot open");
        assert_eq!(b, "1 of 77 slots free (76 orders open)");
        assert_eq!(slot_message(2, 5, 9).0, "2 order slots open");
    }
}
