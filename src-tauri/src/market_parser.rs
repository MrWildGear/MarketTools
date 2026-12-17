use crate::pricing;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketData {
    pub item_name: String,
    pub type_id: i32,
    pub sell_price: f64,
    pub buy_price: f64,
    pub sell_order_count: usize,
    pub buy_order_count: usize,
    /// Price that undercuts the lowest sell by one tick (-1 if none).
    pub suggested_sell: f64,
    /// Price that outbids the highest buy by one tick (-1 if none).
    pub suggested_buy: f64,
    /// Station of the lowest in-range sell order (-1 if none).
    pub sell_location_id: i64,
    /// Second-lowest distinct in-range sell price (-1 if none).
    pub second_sell_price: f64,
    pub sell_total_quantity: f64,
    pub buy_total_quantity: f64,
    pub sell_total_isk_value: f64,
    pub buy_total_isk_value: f64,
}

const HUB_IDS: [f64; 5] = [60003760.0, 60004588.0, 60008494.0, 60011866.0, 60005686.0];
const HUB_IDS_SET: [f64; 5] = HUB_IDS;

fn is_hub_order(order: &OrderRow) -> bool {
    order.jumps == 0 && HUB_IDS_SET.contains(&order.location_id)
}

/// "Hub" range means the trade hub when you are docked in one; anywhere else
/// it falls back to your current system.
fn resolve_hub_range(orders: &[OrderRow], range: OrderRange) -> OrderRange {
    match range {
        OrderRange::Hub if !orders.iter().any(is_hub_order) => OrderRange::System,
        other => other,
    }
}

pub enum OrderRange {
    Hub = 0,
    System = 1,
    OneJump = 2,
    TwoJump = 3,
    Region = 4,
}

impl From<u8> for OrderRange {
    fn from(value: u8) -> Self {
        match value {
            0 => OrderRange::Hub,
            1 => OrderRange::System,
            2 => OrderRange::OneJump,
            3 => OrderRange::TwoJump,
            _ => OrderRange::Region,
        }
    }
}

pub struct OrderRow {
    price: f64,
    quantity: f64,
    is_buy_order: bool,
    location_id: f64,
    jumps: i32,
    type_id: i32,
}

fn parse_csv_row(row: &csv::StringRecord) -> Option<OrderRow> {
    if row.len() < 14 {
        return None;
    }

    // Skip header row if present (check if first column looks like a header)
    if let Some(first_col) = row.get(0) {
        let trimmed = first_col.trim();
        if trimmed.eq_ignore_ascii_case("price") || 
           trimmed.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false) {
            return None;
        }
    }

    let price = row.get(0)?.parse::<f64>().ok()?;
    let quantity = row.get(1)?.parse::<f64>().ok().unwrap_or(0.0);
    let is_buy_order = row.get(7)?.eq_ignore_ascii_case("true");
    let location_id = row.get(10)?.parse::<f64>().ok()?;
    let jumps = row.get(13)?.parse::<i32>().ok()?;
    let type_id = row.get(2)?.parse::<i32>().ok()?;

    Some(OrderRow {
        price,
        quantity,
        is_buy_order,
        location_id,
        jumps,
        type_id,
    })
}

fn filter_orders_by_range(
    orders: &[OrderRow],
    range: OrderRange,
    is_buy: bool,
) -> Vec<&OrderRow> {
    orders
        .iter()
        .filter(|order| {
            if order.is_buy_order != is_buy {
                return false;
            }

            match range {
                OrderRange::Hub => is_hub_order(order),
                OrderRange::System => order.jumps == 0,
                OrderRange::OneJump => order.jumps < 2,
                OrderRange::TwoJump => order.jumps < 3,
                OrderRange::Region => true,
            }
        })
        .collect()
}

pub fn parse_market_log(csv_content: &str, buy_range: u8, sell_range: u8) -> Option<MarketData> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(csv_content.as_bytes());

    let mut orders = Vec::new();
    let mut type_id = -1;
    let mut item_name = String::new();
    let mut total_rows = 0;
    let mut parsed_rows = 0;

    for result in reader.records() {
        total_rows += 1;
        if let Ok(record) = result {
            if let Some(order) = parse_csv_row(&record) {
                if type_id == -1 {
                    type_id = order.type_id;
                }
                orders.push(order);
                parsed_rows += 1;
            }
        }
    }

    eprintln!("CSV parsing: {} total rows, {} parsed orders", total_rows, parsed_rows);

    if orders.is_empty() {
        eprintln!("No orders parsed from CSV");
        return None;
    }

    // Extract item name from file path (would need to be passed separately)
    // For now, we'll set a placeholder
    if item_name.is_empty() {
        item_name = format!("Type ID {}", type_id);
    }

    let buy_range_enum = resolve_hub_range(&orders, buy_range.into());
    let sell_range_enum = resolve_hub_range(&orders, sell_range.into());

    let sell_orders = filter_orders_by_range(&orders, sell_range_enum, false);
    let buy_orders = filter_orders_by_range(&orders, buy_range_enum, true);

    let best_sell_order = sell_orders.iter().min_by(|a, b| a.price.total_cmp(&b.price));
    let sell_price = best_sell_order.map(|o| o.price).unwrap_or(-1.0);
    let sell_location_id = best_sell_order.map(|o| o.location_id as i64).unwrap_or(-1);
    let second_sell_price = sell_orders
        .iter()
        .map(|o| o.price)
        .filter(|&p| p > sell_price)
        .min_by(|a, b| a.total_cmp(b))
        .unwrap_or(-1.0);

    let buy_price = buy_orders
        .iter()
        .map(|o| o.price)
        .max_by(|a, b| a.total_cmp(b))
        .unwrap_or(-1.0);

    let suggested_sell = if sell_price > 0.0 {
        pricing::undercut(sell_price).unwrap_or(-1.0)
    } else {
        -1.0
    };
    let suggested_buy = if buy_price >= 0.0 {
        pricing::overbid(buy_price).unwrap_or(-1.0)
    } else {
        -1.0
    };

    // Calculate total quantity and ISK value for sell orders
    let sell_total_quantity: f64 = sell_orders.iter().map(|o| o.quantity).sum();
    let sell_total_isk_value: f64 = sell_orders.iter().map(|o| o.price * o.quantity).sum();

    // Calculate total quantity and ISK value for buy orders
    let buy_total_quantity: f64 = buy_orders.iter().map(|o| o.quantity).sum();
    let buy_total_isk_value: f64 = buy_orders.iter().map(|o| o.price * o.quantity).sum();

    Some(MarketData {
        item_name,
        type_id,
        sell_price,
        buy_price,
        sell_order_count: sell_orders.len(),
        buy_order_count: buy_orders.len(),
        suggested_sell,
        suggested_buy,
        sell_location_id,
        second_sell_price,
        sell_total_quantity,
        buy_total_quantity,
        sell_total_isk_value,
        buy_total_isk_value,
    })
}

pub fn extract_item_name_from_filename(filename: &str) -> String {
    // Filename format: location-typeid-itemname.txt
    let parts: Vec<&str> = filename.split('-').collect();
    if parts.len() <= 2 {
        return "Unknown".to_string();
    }

    // Remove first (location) and last (typeid.txt) parts
    let name_parts = &parts[1..parts.len() - 1];
    let name = name_parts.join("-");

    if name.is_empty() {
        "Unknown".to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "price,volRemaining,typeID,range,orderID,volEntered,minVolume,bid,issueDate,duration,stationID,regionID,solarSystemID,jumps,\n";

    fn row(price: f64, bid: bool, station: i64, jumps: i32) -> String {
        format!("{price},1.0,29984,32767,1,1,1,{},2026-12-17 23:22:24.000,90,{station},10000009,30000772,{jumps},\n",
            if bid { "True" } else { "False" })
    }

    #[test]
    fn hub_range_uses_hub_when_present() {
        let csv = format!("{HEADER}{}{}{}",
            row(100.0, false, 60003760, 0),   // Jita 4-4
            row(90.0, false, 60003761, 0),    // other station in system
            row(80.0, true, 60003760, 0));
        let d = parse_market_log(&csv, 0, 0).unwrap();
        assert_eq!(d.sell_price, 100.0);
        assert_eq!(d.sell_order_count, 1);
    }

    #[test]
    fn hub_range_falls_back_to_system() {
        let csv = format!("{HEADER}{}{}{}",
            row(279300000.0, false, 1049588174021, 0),
            row(279400000.0, false, 1049588174021, 0),
            row(200000000.0, false, 1049588174021, 3)); // 3 jumps away
        let d = parse_market_log(&csv, 0, 0).unwrap();
        assert_eq!(d.sell_price, 279300000.0);
        assert_eq!(d.sell_order_count, 2);
        assert_eq!(d.second_sell_price, 279400000.0);
    }
}
