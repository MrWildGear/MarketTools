// Price, fee and profit math lives in the Rust backend (src-tauri/src/pricing.rs).
// This module only formats values for display and the clipboard.

export function formatISK(amount: number): string {
  if (amount < 0) {
    return '- ISK';
  }
  return `${amount.toLocaleString('en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })} ISK`;
}

export function formatQuantity(quantity: number): string {
  if (quantity < 0) {
    return '-';
  }
  return quantity.toLocaleString('en-US', {
    maximumFractionDigits: 0,
  });
}

export function formatPercent(value: number): string {
  if (Math.abs(value) >= 10000) {
    return value > 0 ? '∞%' : '-∞%';
  }
  return `${value.toLocaleString('en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}%`;
}

/**
 * Formats an order price for pasting into the EVE client: no thousands
 * separators and no trailing zeros. The price is already on a valid tick.
 */
export function formatOrderPrice(price: number): string {
  return price.toFixed(2).replace(/\.?0+$/, '');
}

/**
 * Same digits as formatOrderPrice, with thousands separators, for showing a
 * price on screen. Copy formatOrderPrice to the clipboard, not this.
 */
export function displayOrderPrice(price: number): string {
  return price.toLocaleString('en-US', { minimumFractionDigits: 0, maximumFractionDigits: 2 });
}

/** Percent with an explicit sign, e.g. "+4.20%" or "−3.10%". */
export function signedPct(v: number): string {
  return `${v < 0 ? '−' : '+'}${formatPercent(Math.abs(v))}`;
}
