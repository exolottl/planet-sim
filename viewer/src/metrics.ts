// Plain-words descriptions for the per-year metrics, so every chart says what it shows and in what unit.
// Names are the loader's flattened keys (docs/snapshot-format.md, metrics). Unknown metrics still chart,
// with their raw name and no unit.
import { fmtNum, fmtPct } from "./chart";
import type { Run } from "./types";

export interface MetricInfo {
  /** Menu label. */
  title: string;
  /** One line: what it counts. */
  note: string;
  /** Y-axis title. */
  unit: string;
  format?: (v: number) => string;
}

const DEATH_CAUSES: Record<string, string> = { starvation: "starvation", thirst: "thirst", old_age: "old age", other: "other causes" };

const FIXED: Record<string, MetricInfo> = {
  population: { title: "Population", note: "People alive at the end of each year.", unit: "people" },
  births: { title: "Births", note: "Babies born during each year.", unit: "births per year" },
  food_stock: { title: "Food stock", note: "Food held by all citizens and huts at year end.", unit: "food units" },
  huts: { title: "Huts", note: "Huts standing at year end.", unit: "huts" },
  settlements: { title: "Settlements", note: "Clusters of 5+ huts within 2 tiles, at year end.", unit: "settlements" },
  wealth_gini: { title: "Wealth inequality (Gini)", note: "0 = everyone holds the same, 1 = one person holds everything.", unit: "Gini, 0 to 1" },
  sharing_events: { title: "Food sharing", note: "Times a citizen gave food to another during the year.", unit: "shares per year" },
  thefts: { title: "Thefts", note: "Times a citizen took food without consent during the year.", unit: "thefts per year" },
  farms: { title: "Farm plots", note: "Farm tiles on the map at year end.", unit: "tiles" },
  forest_tiles: { title: "Forest", note: "Forest tiles on the map at year end. Cutting lowers it; regrowth raises it.", unit: "tiles" },
};

export function describeMetric(name: string, run: Run): MetricInfo {
  if (FIXED[name]) return FIXED[name];
  const [group, key] = name.split(".", 2);
  if (group === "deaths" && key !== undefined)
    return { title: `Deaths: ${DEATH_CAUSES[key] ?? key}`, note: `People who died of ${DEATH_CAUSES[key] ?? key} during each year.`, unit: "deaths per year" };
  if (group === "prevalence" && key !== undefined) {
    const n = run.archetypes.find((a) => a.id === key)?.name ?? key;
    return { title: `Share: ${n}`, note: `Share of living people labelled ${n}.`, unit: "share of people", format: fmtPct };
  }
  if (group === "mean" && key !== undefined) {
    const axis = run.axes.find((a) => a.id === key);
    if (axis)
      return { title: `Mean value: ${axis.name}`, note: `Average of everyone's ${axis.name} value: −1 is ${axis.neg}, +1 is ${axis.pos}.`, unit: `${axis.neg} − / + ${axis.pos}`, format: (v) => v.toFixed(2) };
  }
  return { title: name, note: "A per-year number from the run file.", unit: "" };
}

/** Group headings for "all of a group" chart choices. */
export function describeGroup(group: string, run: Run): MetricInfo {
  if (group === "deaths") return { title: "Deaths by cause", note: "People who died during each year, one line per cause.", unit: "deaths per year" };
  if (group === "prevalence") return { title: "Share by label (lines)", note: "Share of living people per label, one line each.", unit: "share of people", format: fmtPct };
  if (group === "mean")
    return { title: "Mean values, all axes", note: `Average value per axis, −1 to +1 (${run.axes.map((a) => `${a.name}: ${a.neg} to ${a.pos}`).join("; ")}).`, unit: "mean value, −1 to +1", format: (v) => v.toFixed(2) };
  return { title: `${group} (all)`, note: "Every series in this group.", unit: "", format: fmtNum };
}
