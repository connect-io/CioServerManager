import { describe, expect, it } from "vitest";
import type { LogLine } from "../api/types";
import { filterLines } from "./LogConsole";

const line = (seq: number, serviceId: string, level: LogLine["level"], text: string): LogLine => ({ seq, ts: "", serviceId, source: "stdout", level, text });

describe("filtrage de la console de logs", () => {
  const lines = [line(1, "a", "info", "démarrage OK"), line(2, "b", "error", "EADDRINUSE"), line(3, "a", "warn", "Deprecated API"), line(4, "a", "debug", "détail")];

  it("filtre par service", () => {
    expect(filterLines(lines, { services: ["b"], minLevel: "", search: "" }).map((l) => l.seq)).toEqual([2]);
  });

  it("filtre par niveau minimal", () => {
    expect(filterLines(lines, { services: [], minLevel: "warn", search: "" }).map((l) => l.seq)).toEqual([2, 3]);
  });

  it("recherche texte insensible à la casse", () => {
    expect(filterLines(lines, { services: [], minLevel: "", search: "eaddr" }).map((l) => l.seq)).toEqual([2]);
  });
});
