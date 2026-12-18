export enum OrderRange {
  HUB = 0,
  SYSTEM = 1,
  ONEJUMP = 2,
  TWOJUMP = 3,
  REGION = 4,
}

export interface Profile {
  charId: number;
  profileName: string;
  marginThreshold: number;
  minimumThreshold: number;
  accounting: number;
  brokerRelations: number;
  factionStanding: number;
  corpStanding: number;
  useBuyCustomBroker: boolean;
  buyCustomBroker: number;
  useSellCustomBroker: boolean;
  sellCustomBroker: number;
  buyRange: OrderRange;
  sellRange: OrderRange;
  /** Base NPC broker fee in percent, before skills and standings. */
  brokerFeeBase: number;
  /** Base sales tax in percent, before Accounting. */
  salesTaxBase: number;
  /** Flag the lowest sell as a dump when it is this fraction under the next (0.2 = 20%). */
  firesaleGap: number;
  /** Suggest moving a sell order when another market nets this many % more. */
  moveMinGain: number;
  /** Use EVE standings toward the trading station's owner (needs charId). */
  autoStandings: boolean;
}

export type AutoCopyMode = 'sell' | 'buy';

export interface MarketData {
  itemName: string;
  typeId: number;
  sellPrice: number;
  buyPrice: number;
  sellOrderCount: number;
  buyOrderCount: number;
  /** One tick under the lowest sell, -1 if no sell orders. */
  suggestedSell: number;
  /** One tick over the highest buy, -1 if no buy orders. */
  suggestedBuy: number;
  /** Station of the lowest in-range sell order, -1 if none. */
  sellLocationId: number;
  /** Second-lowest distinct in-range sell price, -1 if none. */
  secondSellPrice: number;
  sellTotalQuantity: number;
  buyTotalQuantity: number;
  sellTotalIskValue: number;
  buyTotalIskValue: number;
}

export interface BookSummary {
  locationId: number;
  locationName: string;
  bestSell: number;
  secondSell: number;
  bestBuy: number;
  sellCount: number;
  buyCount: number;
  sellVolume: number;
  buyVolume: number;
}

/** Jita prices and item volume, fetched from ESI after each export. */
export interface ReferencePrices {
  typeId: number;
  jita: BookSummary | null;
  volume: number | null;
  errors: string[];
}

export interface CalculatedData {
  revenue: number;
  costOfSales: number;
  profit: number;
  margin: number;
  markup: number;
  buyOrderCost: number;
  sellOrderCost: number;
}

export interface ShippingRoute {
  name: string;
  /** Station or structure IDs this route delivers to from Jita. */
  destinationIds: number[];
  destinationNames: string[];
  iskPerM3: number;
  /** Fraction of the Jita value, e.g. 0.01 = 1%. */
  collateralPct: number;
  /** Minimum fee per contract. */
  minFee: number;
  /** Used for stations that no route lists as a destination. */
  isDefault: boolean;
}

export interface ImportCalc {
  shipCostPerUnit: number;
  shipCostTotal: number;
  landedCost: number;
  revenue: number;
  profitPerUnit: number;
  profitTotal: number;
  margin: number;
  breakEvenSell: number;
}

export interface ExportCalc {
  hereNet: number;
  shipCostPerUnit: number;
  jitaList: number;
  jitaNet: number;
  diff: number;
  diffPct: number;
  instantNet: number;
  instantDiff: number;
  instantDiffPct: number;
  valid: boolean;
}

export interface FiresaleFlags {
  belowJitaBuy: boolean;
  belowImportCost: boolean;
  bigGap: boolean;
  gapPct: number;
  /** The lowest sell looks like a one-off, so the suggestion skips it. */
  skipLowest: boolean;
  /** Undercut of the next real order when skipLowest, else -1. */
  suggestedSellSkipping: number;
}

export type AlertKind =
  | 'orderTraded'
  | 'orderFilled'
  | 'orderExpired'
  | 'undercut'
  | 'contractNew'
  | 'contractAccepted'
  | 'contractFinished'
  | 'contractFailed'
  | 'test';

export interface Alert {
  kind: AlertKind;
  title: string;
  body: string;
  characterName: string;
  /** Unix seconds. */
  time: number;
}

export interface AlertSettings {
  toast: boolean;
  sound: boolean;
  discord: boolean;
  discordWebhook: string;
  sales: boolean;
  contracts: boolean;
  undercuts: boolean;
}

export type Standing = 'top' | 'tied' | 'beaten' | 'unknown';

/** One of your open orders compared with the live market. */
export interface WatchedOrder {
  orderId: number;
  characterName: string;
  typeId: number;
  typeName: string;
  locationId: number;
  locationName: string;
  isBuyOrder: boolean;
  price: number;
  volumeRemain: number;
  volumeTotal: number;
  /** Best price among other people's orders, -1 if none. */
  bestCompetitor: number;
  standing: Standing;
  /** Price to retake the top spot, -1 if on top or unknown. */
  suggested: number;
  error: string | null;
  /** Status before the last change, null if it never changed while watched. */
  previousStanding: Standing | null;
  /** Unix seconds of the last status change (or when first seen), 0 if unknown. */
  statusChangedAt: number;
  /** Best Jita 4-4 sell and buy from other people, -1 if none or unknown. */
  jitaSell: number;
  jitaBuy: number;
  /** Packaged volume in m3, -1 if unknown. */
  volume: number;
  /** Buy orders: against buying in Jita and shipping here. */
  vsJita: JitaCompare | null;
  /** Sell orders: keep it here, or move the stock to another market. */
  relocation: Relocation | null;
}

export interface MarketOption {
  locationId: number;
  locationName: string;
  listPrice: number;
  shipPerUnit: number;
  netPerUnit: number;
  gainPerUnit: number;
  gainPct: number;
  gainTotal: number;
}

export interface Relocation {
  keepPrice: number;
  /** What one unit nets if you keep the order (sales tax only). */
  keepNet: number;
  /** Every market that could be priced, best first. */
  options: MarketOption[];
  /** The best option, when it beats keeping by the profile's margin. */
  bestMove: MarketOption | null;
}

/** An order scored against the Jita option (shipping::compare_with_jita). */
export interface JitaCompare {
  orderId: number;
  /** + better than Jita, - worse, in percent. */
  pct: number;
  /** Shipping was included (a route serves the location). */
  shipped: boolean;
  valid: boolean;
}

export interface EveCharacter {
  characterId: number;
  name: string;
  scopes: string[];
}

/** Your standings toward the owner of a station. */
export interface LocationStandings {
  locationId: number;
  locationName: string;
  /** Structures set their own broker fee; standings don't apply. */
  isStructure: boolean;
  corpName: string;
  corpStanding: number;
  factionName: string;
  factionStanding: number;
}

/** What the price popup window shows; sent by the Overview on `pip-data`. */
export interface PipData {
  itemName: string;
  typeId: number;
  mode: AutoCopyMode;
  /** Suggested order price for `mode`, or -1. */
  price: number;
  jitaSell: number;
  jitaBuy: number;
}

export type RouteSource = 'destination' | 'default' | 'manual';

export interface RouteChoice {
  name: string;
  source: RouteSource;
}

/** Everything the Overview shows for the last export (analysis::analyze). */
export interface ExportAnalysis {
  market: MarketData;
  reference: ReferencePrices | null;
  /** Sell listing price, already skipping a flagged dump; -1 if none. */
  suggestedSell: number;
  suggestedBuy: number;
  firesale: FiresaleFlags;
  trade: CalculatedData | null;
  route: RouteChoice | null;
  import: ImportCalc | null;
  export: ExportCalc | null;
  standings: LocationStandings | null;
  standingsError: string | null;
}
